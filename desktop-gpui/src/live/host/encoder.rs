//! Stateful rate control and stateless JPEG packets. The wire format
//! (36-byte session id + JPEG) also works with the deployed relay.
mod atlas;
mod regions;
mod scroll;
mod updates;
use super::*;
use image::RgbImage;
use jpeg_encoder::{ColorType, Encoder, EncodingError, JfifWrite, SamplingFactor};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const MAX_JPEG: usize = 1024 * 1024;
const DETAIL_QUALITY: u8 = 85;
// A preview remains read-only even if the route changes during encoding.
#[derive(Clone, Copy)]
pub(super) enum FrameKind {
    Live,
    Still,
    Preview,
}
type Frame = (Arc<RgbImage>, u8, Option<(u32, u32)>, Profile, FrameKind);

pub(super) fn bounded(p: Profile, modern: bool) -> Profile {
    if !modern {
        return Profile {
            height: 900,
            quality: 74,
            fps: 12,
            auto: false,
            mbps: 0,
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
        mbps: p.mbps.min(100),
    }
}

pub(super) fn ceiling(height: u16, modern: bool) -> (u32, u32) {
    if modern {
        (u32::from(height) * 16 / 9, u32::from(height))
    } else {
        (1600, 1000)
    }
}

// Spend the extra bits on text only when both quality and bandwidth are
// automatic. Re-evaluate from the viewer's original choice on every cutover.
pub(super) fn for_path(p: Profile, direct: bool) -> Profile {
    if direct
        && p.auto
        && p.mbps == 0
        && p.height <= 1080
        && p.quality == Profile::default().quality
    {
        Profile {
            quality: DETAIL_QUALITY,
            ..p
        }
    } else {
        p
    }
}

// A profile can arrive before the path change or linger after fallback.
// Limit each capture to the active route without raising a smaller request.
pub(super) fn for_mobile_display(p: Profile, direct: bool) -> Profile {
    let (height, fps, quality) = if direct {
        (1080, 15, 80)
    } else {
        (720, 20, 70)
    };
    Profile {
        height: p.height.min(height),
        fps: p.fps.min(fps),
        quality: p.quality.min(quality),
        auto: true,
        mbps: 0,
    }
}

// React only to sustained producer / network pressure. Do not reconfigure
// a display stream on every transient spike or exceed the viewer's settings.
#[derive(Default)]
pub(super) struct Pressure {
    level: u8,
    replaced: bool,
    stalls: u16,
    samples: u16,
    healthy: Duration,
    since: Option<Instant>,
}

impl Pressure {
    // A slow screen read can run past the next tick. The raw queue is
    // then still full from the frame we just handed to the encoder, even
    // when encoding takes only a few milliseconds. Count real evictions.
    pub(super) fn submit(&mut self, frames: &async_channel::Sender<Frame>, frame: Frame) -> bool {
        let Ok(evicted) = frames.force_send(frame) else {
            return false;
        };
        self.replaced = evicted.is_some();
        true
    }

    pub(super) fn tick(&mut self, p: Profile, blocked: bool, now: Instant) -> Profile {
        let blocked = std::mem::take(&mut self.replaced) || blocked;
        if !p.auto {
            return p;
        }
        let age = now.saturating_duration_since(*self.since.get_or_insert(now));
        self.samples = self.samples.saturating_add(1);
        self.stalls = self.stalls.saturating_add(u16::from(blocked));
        // A 60 Hz session naturally has twice as many chances to catch
        // the writer busy as a 30 Hz session. Evaluate a recent fraction,
        // not a running count of unrelated stalls over five seconds.
        if age >= Duration::from_millis(800) {
            let busy = u32::from(self.stalls);
            let count = u32::from(self.samples);
            if busy >= 4 && busy * 5 >= count {
                self.level = (self.level + 1).min(3);
                self.healthy = Duration::ZERO;
            } else if busy * 20 <= count {
                self.healthy = self.healthy.saturating_add(age);
                if self.healthy >= Duration::from_millis(2400) {
                    self.level = self.level.saturating_sub(1);
                    self.healthy = Duration::ZERO;
                }
            } else {
                self.healthy = Duration::ZERO;
            }
            self.samples = 0;
            self.stalls = 0;
            self.since = Some(now);
        }
        // Keep the negotiated resolution for all display profiles
        // during bursts of movement. Adjust only detail and cadence.
        let (fps, delta) = match self.level {
            1 => ((p.fps.saturating_mul(3) / 4).max(30), 8),
            2 => (24, 15),
            3 => (15, 22),
            _ => return p,
        };
        Profile {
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
    retry: &AtomicBool,
    flow: &Flow,
) -> Result<(), String> {
    let mut updates = updates::Sender::default();
    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
    let mut video = avc::Motion::default();
    while let Ok((rgb, quality, source, profile, kind)) = frames.recv_blocking() {
        let still = matches!(kind, FrameKind::Still);
        if input.is_closed() || out.is_closed() || frames.is_closed() {
            break;
        }
        if out.len() >= 2 {
            retry.store(true, Ordering::Release);
            continue;
        }
        let now = Instant::now();
        if flow
            .rate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .early(profile, now)
        {
            retry.store(true, Ordering::Release);
            continue;
        }
        #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
        let packet = {
            let enabled = flow.avc.load(Ordering::Acquire);
            let (budget, debt) = {
                let mut rate = flow.rate.lock().unwrap_or_else(|e| e.into_inner());
                let budget = rate.video_budget(profile, now);
                let debt = rate.outstanding(now);
                #[cfg(all(windows, any(test, feature = "office-observer")))]
                video.trial.sample(
                    flow.path.load(Ordering::Acquire) == RELAY,
                    rate.video_sample(profile, now),
                    budget,
                    debt,
                );
                (budget, debt)
            };
            let recover = enabled && flow.idr.swap(false, Ordering::AcqRel);
            if recover {
                video.request_idr();
            }
            if still && !recover {
                video.rest();
            }
            let video_packet = if enabled && (!still || recover) {
                video.next(sid, &rgb, source, profile, budget, now)
            } else {
                None
            };
            flow.motion.store(video_packet.is_some(), Ordering::Release);
            if let Some(bytes) = video_packet {
                bytes
            } else {
                if !enabled {
                    video = avc::Motion::default();
                }
                if enabled && !still && !recover && video.coalescing(now) {
                    retry.store(true, Ordering::Release);
                    continue;
                }
                let size = rgb.dimensions();
                let jpeg = updates.next(sid, rgb.clone(), quality, source, flow, now)?;
                let can_switch = enabled && !still && source.is_some();
                let prefer_video = can_switch
                    && ((!recover
                        && video.start_large(sid, size, profile, budget, jpeg.len(), now))
                        || video.observe(&jpeg[sid.len()..], now));
                let first_video = if prefer_video && !recover && flow.avc.load(Ordering::Acquire) {
                    // The second large edit can itself start a rate change.
                    // Check its own tick before preparing or sending the JPEG.
                    let attempt = Instant::now();
                    let packet = video.next(sid, &rgb, source, profile, budget, attempt);
                    if packet.is_none() && video.coalescing(attempt) {
                        retry.store(true, Ordering::Release);
                        continue;
                    }
                    packet
                } else {
                    None
                };
                if let Some(first) = first_video {
                    flow.motion.store(true, Ordering::Release);
                    first
                } else {
                    if can_switch {
                        video.prepare(sid, size, profile, budget, now);
                        if !recover && video.defer_large(jpeg.len(), budget, debt, now) {
                            retry.store(true, Ordering::Release);
                            continue;
                        }
                    }
                    jpeg
                }
            }
        };
        #[cfg(not(any(windows, all(target_os = "macos", feature = "macos-avc"))))]
        let packet = {
            let _ = (profile, still);
            updates.next(sid, rgb, quality, source, flow, now)?
        };
        let predictive = packet.get(36..40) == Some(b"LPH1");
        let bytes = packet.len();
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        if !predictive && bytes >= 48_000 {
            video.trial.jpeg(bytes, still);
        }
        // Only a full, numbered LPK1 JPEG has a frame_ack. Patches carry
        // a reference to an older key and must never wait for a new ACK.
        let key = if flow.regions && !predictive && bytes >= 48_000 {
            packet
                .get(sid.len()..)
                .and_then(crate::live::dimensions::base)
        } else {
            None
        };
        // An ACK wait can outlast the 500 ms motion timeout on every
        // picture, so a usable video encoder never sees two large edits.
        #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
        let key = key.filter(|_| {
            !flow.avc.load(Ordering::Acquire)
                || source.is_none()
                || !video.may_start(rgb.dimensions())
        });
        if input.is_closed() || out.is_closed() || frames.is_closed() {
            break;
        }
        // A dropped final frame after a profile switch must not leave
        // a stationary viewer stuck on the previous dimensions.
        let message = if matches!(kind, FrameKind::Preview) {
            Outbound::Preview(packet)
        } else {
            Outbound::Frame(packet)
        };
        match out.try_send(message) {
            Ok(()) => {
                let mut rate = flow.rate.lock().unwrap_or_else(|e| e.into_inner());
                if predictive {
                    // The previous access unit travels while this one encodes.
                    // Cold device setup is not transmission credit.
                    let sent = Instant::now();
                    rate.video_sent(bytes, now.max(sent - Duration::from_millis(35)));
                } else {
                    let sent = Instant::now();
                    rate.sent(bytes, sent);
                    if let Some(id) = key {
                        rate.key_sent(id, sent);
                    }
                    if updates.preserved_detail(still, profile.quality) {
                        rate.sharp_still(profile);
                    }
                }
            }
            Err(async_channel::TrySendError::Closed(_)) => break,
            Err(async_channel::TrySendError::Full(_)) => {
                if flow.motion.swap(false, Ordering::AcqRel) {
                    flow.avc.store(false, Ordering::Release);
                }
                retry.store(true, Ordering::Release);
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Budget {
    key: Option<u32>,
    previous: Option<((u32, u32), u8)>,
    penalty: u8,
    fallback: Option<(u16, Instant)>,
}

impl Budget {
    fn encode(
        &mut self,
        sid: &str,
        rgb: &RgbImage,
        quality: u8,
        source: Option<(u32, u32)>,
        detail: bool,
    ) -> Result<Vec<u8>, String> {
        let key = self.key.take();
        let limit = MAX_JPEG + sid.len();
        let large = !qhd_or_less(rgb);
        let encode = |packet: &mut Vec<u8>, image: &RgbImage, q, first: bool| {
            let detail = (detail && q == quality).then_some(limit);
            let bounds = large.then(|| {
                // The first failure will choose max(25, floor(q * target / len)).
                // Once this ratio is below 26 a longer packet cannot change Q.
                // Retries only need the fit decision.
                let until = if first {
                    q as usize * (MAX_JPEG * 98 / 100) / 26
                } else {
                    0
                };
                (limit, limit.max(until))
            });
            attempt(
                packet,
                image,
                q,
                source,
                key.filter(|_| image.dimensions() == rgb.dimensions()),
                detail,
                bounds,
            )
        };
        let shape = Some((rgb.dimensions(), quality));
        if self.previous != shape {
            self.penalty = 0;
            self.fallback = None;
            self.previous = shape;
        }
        // A previous noisy screen can need a much lower quality than the
        // text that replaces it. Retry the requested quality when it settles.
        if detail {
            self.penalty = 0;
        }
        let q = quality.saturating_sub(self.penalty).max(10);
        // Allow for the session header even when a payload fills the last KiB.
        let mut packet = Vec::with_capacity(64 * 1024 + if large { sid.len() } else { 0 });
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
            let length = encode(&mut packet, rgb, q, true)?;
            if length <= limit {
                if packet.len() < MAX_JPEG / 2 {
                    self.penalty = self.penalty.saturating_sub(3);
                }
                return Ok(packet);
            }
            // An exceptionally detailed image must not tear down the session.
            // Back off before the next encode rather than retrying the same high
            // quality every frame. This hard limit also applies in manual mode.
            // A quadratic reduction can turn a slightly oversized Q95 frame
            // into a blurrier picture than Q72. Start with a proportional
            // step and remember the actual quality that met the budget.
            let reduced = ((q as usize * (MAX_JPEG * 98 / 100) / length) as u8).max(25);
            let mut tried = q;
            for candidate in [reduced, 25, 10] {
                // Reserve very low JPEG quality for the rare case where
                // even Q25 won't fit at or below QHD. On larger screens
                // a smaller, more legible frame is preferable.
                if candidate >= tried || (candidate < 25 && !qhd_or_less(rgb)) {
                    continue;
                }
                packet.truncate(sid.len());
                let length = encode(&mut packet, rgb, candidate, false)?;
                self.penalty = quality.saturating_sub(candidate);
                if length <= limit {
                    return Ok(packet);
                }
                tried = candidate;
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
            let mut length = encode(&mut packet, &fallback, quality.min(42), false)?;
            if height == 1080 && length > limit {
                packet.truncate(sid.len());
                length = encode(&mut packet, &fallback, 20, false)?;
            }
            if length <= limit {
                if self.fallback.map(|(h, _)| h) != Some(height) {
                    self.fallback = Some((height, Instant::now()));
                }
                return Ok(packet);
            }
        }
        Err("画面超出传输上限，请降低画质".into())
    }
}

fn qhd_or_less(image: &RgbImage) -> bool {
    image.width() <= 2560 && image.height() <= 1440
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

// Keep at most one wire packet. A 4:4:4 trial stops on overflow.
// The first large 4:2:0 pass may need to count further to choose a lower quality.
struct Trial<'a> {
    packet: &'a mut Vec<u8>,
    limit: usize,
    count_after_limit: Option<(&'a mut usize, usize)>,
}

impl JfifWrite for Trial<'_> {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), EncodingError> {
        if self.packet.len() + bytes.len() <= self.limit {
            self.packet.extend_from_slice(bytes);
            return Ok(());
        }
        if let Some((extra, through)) = &mut self.count_after_limit {
            // Fill to the boundary once. Even a smaller write after this
            // one must count as excess rather than append to the packet.
            let keep = self.limit - self.packet.len();
            self.packet.extend_from_slice(&bytes[..keep]);
            **extra += bytes.len() - keep;
            if **extra <= *through {
                return Ok(());
            }
        }
        Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge).into())
    }
}

fn encode(
    packet: &mut Vec<u8>,
    rgb: &RgbImage,
    quality: u8,
    source: Option<(u32, u32)>,
    key: Option<u32>,
    detail_limit: Option<usize>,
) -> Result<(), String> {
    attempt(packet, rgb, quality, source, key, detail_limit, None).map(|_| ())
}

// On overflow the returned length may be a lower bound. The caller must
// check it before using the packet, which can contain only a prefix.
fn attempt(
    packet: &mut Vec<u8>,
    rgb: &RgbImage,
    quality: u8,
    source: Option<(u32, u32)>,
    key: Option<u32>,
    detail_limit: Option<usize>,
    bounds: Option<(usize, usize)>,
) -> Result<usize, String> {
    let error = |e| match e {
        EncodingError::InvalidAppSegment(_) | EncodingError::AppSegmentTooLarge(_) => {
            "无法写入画面尺寸".to_owned()
        }
        _ => "画面压缩失败".to_owned(),
    };
    if let Some(limit) = detail_limit
        && quality >= DETAIL_QUALITY
        && rgb.pixels().any(|p| p[0] != p[1] || p[1] != p[2])
    {
        let prefix = packet.len();
        match jpeg(
            Trial {
                packet,
                limit,
                count_after_limit: None,
            },
            rgb,
            quality,
            source,
            key,
            SamplingFactor::R_4_4_4,
        ) {
            Ok(()) => return Ok(packet.len()),
            Err(EncodingError::IoError(e)) if e.kind() == std::io::ErrorKind::FileTooLarge => {
                // Preserve the session and patch headers. Only replace the JPEG.
                packet.truncate(prefix);
            }
            Err(e) => return Err(error(e)),
        }
    }
    let sampling = SamplingFactor::R_4_2_0;
    if let Some((limit, stop)) = bounds {
        let mut extra = 0;
        let out = Trial {
            packet,
            limit,
            count_after_limit: Some((&mut extra, stop - limit)),
        };
        match jpeg(out, rgb, quality, source, key, sampling) {
            Ok(()) => {}
            Err(EncodingError::IoError(e)) if e.kind() == std::io::ErrorKind::FileTooLarge => {}
            Err(e) => return Err(error(e)),
        }
        Ok(packet.len() + extra)
    } else {
        jpeg(&mut *packet, rgb, quality, source, key, sampling).map_err(error)?;
        Ok(packet.len())
    }
}

fn jpeg(
    packet: impl JfifWrite,
    rgb: &RgbImage,
    quality: u8,
    source: Option<(u32, u32)>,
    key: Option<u32>,
    sampling: SamplingFactor,
) -> Result<(), EncodingError> {
    let mut encoder = Encoder::new(packet, quality);
    if let Some(data) = source.and_then(|size| match key {
        Some(id) => crate::live::dimensions::key_marker(size, id),
        None => crate::live::dimensions::marker(size),
    }) {
        encoder.add_app_segment(15, data)?;
    }
    encoder.set_sampling_factor(sampling);
    encoder.encode(
        rgb.as_raw(),
        rgb.width() as u16,
        rgb.height() as u16,
        ColorType::Rgb,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_hd_uses_more_detail_only_on_an_unpaced_lan() {
        let auto = Profile::default();
        assert_eq!(for_path(auto, true).quality, DETAIL_QUALITY);
        assert_eq!(for_path(auto, false), auto);
        for profile in [
            Profile {
                auto: false,
                ..auto
            },
            Profile { mbps: 4, ..auto },
            Profile {
                height: 2160,
                ..auto
            },
            Profile {
                quality: 50,
                ..auto
            },
            bounded(auto, false),
        ] {
            assert_eq!(for_path(profile, true), profile);
        }
    }

    #[test]
    fn mobile_display_switches_between_hd_and_relay_without_upscaling() {
        let hd = Profile {
            height: 1080,
            fps: 15,
            quality: 80,
            auto: true,
            mbps: 0,
        };
        let relay = for_mobile_display(hd, false);
        assert_eq!(ceiling(relay.height, true), (1280, 720));
        assert_eq!(relay.quality, 70);
        assert_eq!(for_mobile_display(hd, true), hd);
        assert_eq!(ceiling(hd.height, true), (1920, 1080));
        let high = Profile {
            height: 2160,
            fps: 60,
            quality: 95,
            ..hd
        };
        assert_eq!(for_mobile_display(high, true), hd);
        assert_eq!(
            for_mobile_display(high, false),
            Profile { fps: 20, ..relay }
        );
        let smaller = Profile {
            height: 540,
            quality: 55,
            fps: 10,
            ..hd
        };
        for direct in [true, false] {
            assert_eq!(for_mobile_display(smaller, direct), smaller);
        }
    }

    #[test]
    fn legacy_frame_envelope_and_user_caps() {
        let high = Profile {
            height: 2160,
            fps: 60,
            quality: 95,
            auto: true,
            mbps: 0,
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
                mbps: 0,
            },
            true,
        );
        assert_eq!(
            (malformed.height, malformed.fps, malformed.quality),
            (1080, 5, 30)
        );
    }

    #[test]
    fn late_capture_does_not_signal_pressure_unless_a_frame_was_replaced() {
        let (tx, rx) = async_channel::bounded(1);
        let mut pressure = Pressure::default();
        let p = Profile::default();
        let start = Instant::now();
        let frame = (
            Arc::new(RgbImage::new(2, 2)),
            p.quality,
            None,
            p,
            FrameKind::Live,
        );
        for i in 0..120 {
            let now = start + Duration::from_millis(i * 50);
            assert!(pressure.submit(&tx, frame.clone()));
            assert!(tx.is_full());
            let current = pressure.tick(p, false, now);
            if i < 60 {
                assert_eq!(current, p);
                // Consumed while the subsequent capture is in flight.
                rx.try_recv().unwrap();
            } else if i == 119 {
                assert!(current.fps < p.fps && current.quality < p.quality);
            }
        }
        drop(rx);
        assert!(!pressure.submit(&tx, frame));
    }

    #[test]
    fn pressure_degrades_gradually_and_recovers_without_changing_manual_mode() {
        let user = Profile {
            height: 1440,
            fps: 45,
            quality: 88,
            auto: true,
            mbps: 0,
        };
        let now = Instant::now();
        let mut pressure = Pressure::default();
        for _ in 0..4 {
            assert_eq!(pressure.tick(user, true, now), user);
        }
        let lower = pressure.tick(user, true, now + Duration::from_secs(1));
        assert!(
            lower.height == user.height && lower.quality < user.quality && lower.fps < user.fps
        );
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
    fn isolated_busy_ticks_do_not_halve_sixty_fps_or_prevent_recovery() {
        let p = Profile {
            fps: 60,
            ..Default::default()
        };
        let mut a = Pressure::default();
        let start = Instant::now();
        for i in 0..300 {
            assert_eq!(
                a.tick(p, i % 12 == 0, start + Duration::from_millis(17 * i)),
                p
            );
        }
        let mut last = p;
        for i in 300..360 {
            last = a.tick(p, true, start + Duration::from_millis(17 * i));
        }
        assert!(last.fps < p.fps);
        for i in 360..800 {
            last = a.tick(p, i % 40 == 0, start + Duration::from_millis(17 * i));
        }
        assert_eq!(last, p);
    }

    #[test]
    fn sustained_pressure_preserves_the_selected_dimensions() {
        for (width, height) in [(1920, 1080), (2560, 1440), (3840, 2160)] {
            let initial = Profile {
                height,
                quality: 72,
                fps: 30,
                auto: true,
                mbps: 0,
            };
            let start = Instant::now();
            let mut adaptive = Pressure::default();
            let mut effective = initial;
            for i in 0..60 {
                effective = adaptive.tick(initial, true, start + Duration::from_millis(i * 100));
                assert_eq!(ceiling(effective.height, true), (width, u32::from(height)));
            }
            assert!(effective.quality < initial.quality && effective.fps < initial.fps);
            assert_eq!(
                adaptive
                    .tick(
                        Profile {
                            height: 720,
                            ..initial
                        },
                        true,
                        start + Duration::from_secs(6)
                    )
                    .height,
                720
            );
        }
    }
    #[test]
    fn oversized_color_detail_keeps_the_same_quality_and_patch_header() {
        // Alternating colors with the same luma compress well at 4:2:0.
        let image = RgbImage::from_fn(160, 128, |x, y| {
            image::Rgb(if (x + y) % 2 == 0 {
                [255, 0, 0]
            } else {
                [0, 130, 0]
            })
        });
        let header = b"LPR1\0\0\0\x01\0\0\0\0\0\xa0\0\x80";
        let mut original = header.to_vec();
        encode(&mut original, &image, 95, None, None, None).unwrap();
        let mut packet = header.to_vec();
        encode(&mut packet, &image, 95, None, None, Some(original.len())).unwrap();
        assert!(packet == original);
    }

    #[test]
    fn trial_preserves_exact_fit_and_counts_through_the_reduction_boundary() {
        let image = RgbImage::from_fn(128, 96, |x, y| {
            image::Rgb([(x * y) as u8, (x * 17) as u8, (y * 31) as u8])
        });
        let sid = b"session";
        let mut full = sid.to_vec();
        encode(&mut full, &image, 95, None, None, None).unwrap();
        let n = full.len();
        for (keep, stop) in [(n, n), (n - 1, n), (n / 2, n), (n / 2, n * 3 / 4)] {
            let mut packet = sid.to_vec();
            let seen = attempt(
                &mut packet,
                &image,
                95,
                None,
                None,
                None,
                Some((keep, stop)),
            )
            .unwrap();
            assert!(packet.len() <= keep);
            assert_eq!(packet, &full[..packet.len()]);
            if stop >= n {
                assert_eq!(seen, n);
            } else {
                assert!(seen > stop && seen <= n);
            }
            assert_eq!(seen <= keep, packet == full);
        }
    }

    #[test]
    fn full_color_and_fallback_trials_accept_the_last_permitted_byte() {
        let x = RgbImage::from_fn(128, 96, |x, y| {
            image::Rgb([(x * y) as u8, (x * 17) as u8, (y * 31) as u8])
        });
        let mut four = vec![0; 36];
        let mut two = four.clone();
        jpeg(&mut four, &x, 95, None, None, SamplingFactor::R_4_4_4).unwrap();
        jpeg(&mut two, &x, 95, None, None, SamplingFactor::R_4_2_0).unwrap();
        assert!(four.len() > two.len());
        for limit in [two.len() - 1, two.len(), four.len() - 1, four.len()] {
            let mut packet = vec![0; 36];
            let length = attempt(
                &mut packet,
                &x,
                95,
                None,
                None,
                Some(limit),
                Some((limit, limit)),
            )
            .unwrap();
            if limit >= four.len() {
                assert_eq!(packet, four);
                assert_eq!(length, four.len());
            } else if limit >= two.len() {
                assert_eq!(packet, two);
                assert_eq!(length, two.len());
            } else {
                assert!(length > limit && packet.len() <= limit);
            }
        }
    }

    #[test]
    fn noisy_hd_and_qhd_keep_all_pixels_within_the_wire_budget() {
        for (width, height, quality) in [
            (1920, 1080, 80),
            (1080, 1920, 80),
            (1920, 1080, 95),
            (2560, 1440, 95),
        ] {
            let sid = "00000000-0000-0000-0000-000000000001";
            let mut image = RgbImage::new(width, height);
            let mut state = 1u32;
            for byte in image.as_flat_samples_mut().samples.iter_mut() {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                *byte = (state >> 24) as u8;
            }
            let mut budget = Budget::default();
            let packet = budget
                .encode(sid, &image, quality, Some((width, height)), true)
                .unwrap();
            assert!(budget.penalty > 0, "fixture must exercise the retry path");
            assert!(packet.len() <= sid.len() + MAX_JPEG);
            assert_eq!(&packet[..sid.len()], sid.as_bytes());
            let decoded = image::load_from_memory(&packet[sid.len()..]).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (width, height));
            assert_eq!(
                crate::live::dimensions::read(&packet[sid.len()..]),
                Some((width, height))
            );
        }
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
    fn full_output_requests_a_refresh_instead_of_losing_the_final_frame() {
        let (_input, rx) = async_channel::bounded(1);
        let (out, packets) = async_channel::bounded(1);
        let (tx, frames) = async_channel::bounded(1);
        let retry = AtomicBool::new(false);
        assert!(out.try_send(Outbound::Frame(vec![1])).is_ok());
        tx.try_send((
            Arc::new(RgbImage::new(80, 60)),
            74,
            None,
            Profile::default(),
            FrameKind::Live,
        ))
        .unwrap();
        std::thread::scope(|scope| {
            let encoder =
                scope.spawn(|| run("unroutable", frames, out, rx, &retry, &Flow::default()));
            let start = Instant::now();
            while !retry.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(1));
            }
            tx.close();
            encoder.join().unwrap().unwrap();
        });
        assert!(retry.load(Ordering::Acquire));
        assert!(matches!(packets.try_recv(), Ok(Outbound::Frame(bytes)) if bytes == [1]));
    }

    #[test]
    fn canceled_encoder_discards_even_the_last_frame() {
        let (input, rx) = async_channel::bounded(1);
        let (out, packets) = async_channel::bounded(1);
        let (tx, frames) = async_channel::bounded(1);
        tx.try_send((
            Arc::new(RgbImage::new(80, 60)),
            74,
            None,
            Profile::default(),
            FrameKind::Live,
        ))
        .unwrap();
        input.close();
        run(
            "unroutable",
            frames,
            out,
            rx,
            &AtomicBool::new(false),
            &Flow::default(),
        )
        .unwrap();
        assert!(packets.is_empty());
    }

    #[test]
    fn encoded_packet_is_compatible_and_keeps_aspect_ratio() {
        let sid = "00000000-0000-0000-0000-000000000001";
        let image = RgbImage::new(129, 87);
        let packet = Budget::default()
            .encode(sid, &image, 74, None, false)
            .unwrap();
        assert_eq!(&packet[..36], sid.as_bytes());
        let decoded = image::load_from_memory(&packet[36..]).unwrap();
        assert_eq!((decoded.width(), decoded.height()), image.dimensions());
    }
}
