//! Stateful rate control and stateless JPEG packets. The wire format
//! (36-byte session id + JPEG) also works with the deployed relay.
use super::*;
use image::RgbImage;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::time::Instant;

const MAX_JPEG: usize = 1024 * 1024;
type Frame = (Arc<RgbImage>, u8);

pub(super) fn bounded(p: Profile, modern: bool) -> Profile {
    if !modern {
        return Profile {
            height: 900,
            quality: 74,
            fps: 12,
            auto: false,
        };
    }
    Profile {
        height: match p.height {
            540 | 720 | 900 | 1080 | 1440 | 2160 => p.height,
            _ => 1080,
        },
        fps: p.fps.clamp(5, 60),
        quality: p.quality.clamp(30, 95),
        auto: p.auto,
    }
}

pub(super) fn ceiling(height: u16, modern: bool) -> (u32, u32) {
    if modern {
        (u32::from(height) * 16 / 9, u32::from(height))
    } else {
        (1600, 1000)
    }
}

// React only to sustained producer / network pressure. Do not reconfigure
// a display stream on every transient spike or exceed the viewer's settings.
#[derive(Default)]
pub(super) struct Pressure {
    level: u8,
    stalls: u8,
    since: Option<Instant>,
}

impl Pressure {
    pub(super) fn tick(&mut self, p: Profile, blocked: bool, now: Instant) -> Profile {
        if !p.auto {
            return p;
        }
        let age = now.saturating_duration_since(*self.since.get_or_insert(now));
        if blocked {
            self.stalls = self.stalls.saturating_add(1);
        }
        if self.stalls >= 4 && age >= Duration::from_millis(800) {
            self.level = (self.level + 1).min(3);
            self.stalls = 0;
            self.since = Some(now);
        } else if age >= Duration::from_secs(5) {
            if self.stalls == 0 {
                self.level = self.level.saturating_sub(1);
            }
            self.stalls = 0;
            self.since = Some(now);
        }
        let (height, fps, delta) = match self.level {
            1 => (1080, 30, 8),
            2 => (900, 24, 15),
            3 => (720, 15, 22),
            _ => return p,
        };
        Profile {
            height: p.height.min(height),
            fps: p.fps.min(fps),
            quality: p.quality.saturating_sub(delta).max(30),
            ..p
        }
    }
}

pub(super) fn run(
    sid: &str,
    frames: async_channel::Receiver<Frame>,
    out: async_channel::Sender<Outbound>,
    input: async_channel::Receiver<Input>,
) -> Result<(), String> {
    let mut budget = Budget::default();
    while let Ok((rgb, quality)) = frames.recv_blocking() {
        if input.is_closed() || out.is_closed() || frames.is_closed() {
            break;
        }
        let packet = budget.encode(sid, &rgb, quality)?;
        if input.is_closed() || out.is_closed() || frames.is_closed() {
            break;
        }
        // Sending a stale image after a backlog only increases latency.
        if out.len() < 2
            && matches!(
                out.try_send(Outbound::Frame(packet)),
                Err(async_channel::TrySendError::Closed(_))
            )
        {
            break;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Budget {
    previous: Option<((u32, u32), u8)>,
    penalty: u8,
    fallback: Option<(u16, Instant)>,
}

impl Budget {
    fn encode(&mut self, sid: &str, rgb: &RgbImage, quality: u8) -> Result<Vec<u8>, String> {
        let shape = Some((rgb.dimensions(), quality));
        if self.previous != shape {
            self.penalty = 0;
            self.fallback = None;
            self.previous = shape;
        }
        let q = quality.saturating_sub(self.penalty).max(25);
        let mut packet = Vec::with_capacity(64 * 1024);
        packet.extend_from_slice(sid.as_bytes());
        // If even the lowest JPEG quality exceeded the wire limit, avoid
        // encoding and discarding the same oversized 4K frame on every tick.
        let mut max_height = 1440;
        if let Some((height, since)) = self.fallback
            && since.elapsed() < Duration::from_secs(2)
        {
            max_height = height;
        } else {
            self.fallback = None;
            encode(&mut packet, rgb, q)?;
            if packet.len() <= MAX_JPEG + sid.len() {
                if packet.len() < MAX_JPEG / 2 {
                    self.penalty = self.penalty.saturating_sub(3);
                }
                return Ok(packet);
            }
            // An exceptionally detailed image must not tear down the session.
            // Back off before the next encode rather than retrying the same high
            // quality every frame. This hard limit also applies in manual mode.
            let ratio = (MAX_JPEG as f64 * 0.90) / (packet.len() as f64);
            let reduced = ((q as f64 * ratio * ratio) as u8).max(25);
            self.penalty = quality.saturating_sub(reduced);
            if reduced < q {
                packet.truncate(sid.len());
                encode(&mut packet, rgb, reduced)?;
                if packet.len() <= MAX_JPEG + sid.len() {
                    return Ok(packet);
                }
            }
        }
        for height in [1440, 1080, 720, 540] {
            if height > max_height {
                continue;
            }
            let (w, h) = fit_fallback(rgb.dimensions(), height);
            if (w, h) == rgb.dimensions() {
                continue;
            }
            let fallback = scale_down(rgb, w, h);
            packet.truncate(sid.len());
            encode(&mut packet, &fallback, quality.min(42))?;
            if packet.len() <= MAX_JPEG + sid.len() {
                if self.fallback.map(|(h, _)| h) != Some(height) {
                    self.fallback = Some((height, Instant::now()));
                }
                return Ok(packet);
            }
        }
        Err("画面超出传输上限，请降低画质".into())
    }
}

// The hard byte cap is a last resort. Sample pixel centers without
// allocating a full-size floating-point intermediate.
fn scale_down(rgb: &RgbImage, width: u32, height: u32) -> RgbImage {
    let sample = |n: u32, source: u32, target: u32| ((n * 2 + 1) * source) / (target * 2);
    let columns: Vec<_> = (0..width).map(|x| sample(x, rgb.width(), width)).collect();
    RgbImage::from_fn(width, height, |x, y| {
        *rgb.get_pixel(columns[x as usize], sample(y, rgb.height(), height))
    })
}

fn fit_fallback((width, height): (u32, u32), max_height: u16) -> (u32, u32) {
    let (max_w, max_h) = ceiling(max_height, true);
    let factor = (f64::from(max_w) / f64::from(width))
        .min(f64::from(max_h) / f64::from(height))
        .min(1.);
    let fit = |n| ((f64::from(n) * factor).round() as u32).max(1);
    (fit(width), fit(height))
}

fn encode(packet: &mut Vec<u8>, rgb: &RgbImage, quality: u8) -> Result<(), String> {
    let mut encoder = Encoder::new(packet, quality);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width() as u16,
            rgb.height() as u16,
            ColorType::Rgb,
        )
        .map_err(|_| "画面压缩失败".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_frame_envelope_and_user_caps() {
        let high = Profile {
            height: 2160,
            fps: 60,
            quality: 95,
            auto: true,
        };
        let legacy = bounded(high, false);
        assert_eq!(legacy.fps, 12);
        assert_eq!(ceiling(legacy.height, false), (1600, 1000));
        assert_eq!(ceiling(high.height, true), (3840, 2160));
        let malformed = bounded(
            Profile {
                height: u16::MAX,
                fps: 0,
                quality: 0,
                auto: false,
            },
            true,
        );
        assert_eq!(
            (malformed.height, malformed.fps, malformed.quality),
            (1080, 5, 30)
        );
    }

    #[test]
    fn pressure_degrades_gradually_and_recovers_without_changing_manual_mode() {
        let user = Profile {
            height: 1440,
            fps: 45,
            quality: 88,
            auto: true,
        };
        let now = Instant::now();
        let mut pressure = Pressure::default();
        for _ in 0..4 {
            assert_eq!(pressure.tick(user, true, now), user);
        }
        let lower = pressure.tick(user, true, now + Duration::from_secs(1));
        assert!(lower.height < user.height && lower.quality < user.quality && lower.fps < user.fps);
        let manual = Profile {
            auto: false,
            ..user
        };
        assert_eq!(
            pressure.tick(manual, true, now + Duration::from_secs(2)),
            manual
        );
        assert_eq!(
            pressure.tick(user, false, now + Duration::from_secs(7)),
            user
        );
    }

    #[test]
    fn hard_budget_never_stretches_portrait_or_four_by_three_screens() {
        assert_eq!(fit_fallback((1440, 1920), 720), (540, 720));
        assert_eq!(fit_fallback((1600, 1200), 720), (960, 720));
        assert_eq!(fit_fallback((320, 240), 720), (320, 240));
        assert_eq!(fit_fallback((3840, 540), 540), (960, 135));
        let gradient = RgbImage::from_fn(8, 4, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let sampled = scale_down(&gradient, 4, 2);
        assert_eq!(sampled.get_pixel(0, 0), gradient.get_pixel(1, 1));
        assert_eq!(sampled.get_pixel(3, 1), gradient.get_pixel(7, 3));
    }

    #[test]
    fn canceled_encoder_discards_even_the_last_frame() {
        let (input, rx) = async_channel::bounded(1);
        let (out, packets) = async_channel::bounded(1);
        let (tx, frames) = async_channel::bounded(1);
        tx.try_send((Arc::new(RgbImage::new(80, 60)), 74)).unwrap();
        input.close();
        run("unroutable", frames, out, rx).unwrap();
        assert!(packets.is_empty());
    }

    #[test]
    fn encoded_packet_is_compatible_and_keeps_aspect_ratio() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let image = RgbImage::new(129, 87);
        let packet = Budget::default().encode(sid, &image, 74).unwrap();
        assert_eq!(&packet[..36], sid.as_bytes());
        let decoded = image::load_from_memory(&packet[36..]).unwrap();
        assert_eq!((decoded.width(), decoded.height()), image.dimensions());
    }
}
