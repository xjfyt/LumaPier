//! The device can take hundreds of milliseconds to start. Keep serving
//! desktop updates until the native worker is ready, then submit at most
//! one frame at a time. Never move a COM object between worker threads.
use super::{Encoder, RgbImage, valid};
use crate::live::Profile;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Request = (Arc<RgbImage>, (u32, u32));

struct Worker {
    size: (u32, u32),
    settings: Profile,
    bps: u32,
    since: Instant,
    ready: Arc<AtomicBool>,
    tx: mpsc::SyncSender<Request>,
    rx: mpsc::Receiver<Vec<u8>>,
}
impl Worker {
    fn start(
        sid: &str,
        size: (u32, u32),
        settings: Profile,
        bps: u32,
        since: Instant,
    ) -> Option<Self> {
        let (tx, requests) = mpsc::sync_channel::<Request>(1);
        let (packets, rx) = mpsc::sync_channel(1);
        let ready = Arc::new(AtomicBool::new(false));
        let active = ready.clone();
        let id = sid.to_owned();
        std::thread::Builder::new()
            .name("desktop-avc".into())
            .spawn(move || {
                let Some(mut encoder) = Encoder::new(size, settings.fps, bps) else {
                    return;
                };
                active.store(true, Ordering::Release);
                while let Ok((image, source)) = requests.recv() {
                    let Some(packet) = encoder.encode(&image, source, &id) else {
                        break;
                    };
                    if packets.send(packet).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            size,
            settings,
            bps,
            since,
            ready,
            tx,
            rx,
        })
    }
}

#[derive(Default)]
pub(in crate::live) struct Motion {
    worker: Option<Worker>,
    last: Option<Instant>,
    streak: u8,
    unavailable: bool,
    retry_after: Option<Instant>,
}

fn target((w, h): (u32, u32), profile: Profile, budget: u32) -> u32 {
    // Quality 72 at 1080p60 targets ~8 Mbit/s. Give each frame more
    // bits at lower refresh rates. Keep room for key frames on a relay.
    let pixels = f64::from(w) * f64::from(h);
    let scale = (f64::from(profile.quality) / 72.).powi(2);
    let rate = pixels * (0.95 + f64::from(profile.fps) * 0.049) * scale;
    (rate as u32)
        .clamp(600_000, 40_000_000)
        .min(budget * 9 / 10)
}

impl Motion {
    fn failed(&mut self, now: Instant) {
        self.worker = None;
        // A transient device reset or heavily loaded system gets one
        // new IDR attempt. Never spin on unsupported hardware.
        if self.retry_after.is_some() {
            self.unavailable = true;
        } else {
            self.retry_after = Some(now + Duration::from_secs(2));
        }
    }
    pub(in crate::live) fn rest(&mut self) {
        self.last = None;
        self.streak = 0;
    }

    pub(in crate::live) fn observe(&mut self, jpeg: &[u8], now: Instant) {
        if jpeg.len() >= 12 * 1024 || jpeg.starts_with(b"LPS1") {
            self.streak = self.streak.saturating_add(1);
        } else {
            self.streak = 0;
        }
        self.last = Some(now);
    }

    pub(in crate::live) fn next(
        &mut self,
        sid: &str,
        rgb: &Arc<RgbImage>,
        source: Option<(u32, u32)>,
        p: Profile,
        budget: u32,
        now: Instant,
    ) -> Option<Vec<u8>> {
        let size = rgb.dimensions();
        if self.unavailable || self.retry_after.is_some_and(|at| now < at) || !valid(size.0, size.1)
        {
            return None;
        }
        let source = source?;
        let bps = target(size, p, budget);
        if self.worker.as_ref().is_some_and(|worker| {
            worker.size != size
                || worker.settings != p
                || (now.saturating_duration_since(worker.since) >= Duration::from_secs(5)
                    && (bps * 3 < worker.bps * 2 || bps * 2 > worker.bps * 3))
        }) {
            self.worker = None;
        }
        if self.last.is_none_or(|at| {
            now.saturating_duration_since(at)
                >= if p.mbps == 0 {
                    Duration::from_millis(500)
                } else {
                    Duration::from_secs(4)
                }
        }) {
            self.streak = 0;
        }
        if self.streak < 2 {
            return None;
        }
        if self.worker.is_none() {
            self.worker = Worker::start(sid, size, p, bps, now);
            self.unavailable = self.worker.is_none();
            return None;
        }
        let worker = self.worker.as_ref()?;
        if !worker.ready.load(Ordering::Acquire) {
            if matches!(worker.rx.try_recv(), Err(mpsc::TryRecvError::Disconnected))
                || now.saturating_duration_since(worker.since) > Duration::from_secs(4)
            {
                self.failed(now);
            }
            return None;
        }
        self.last = Some(now);
        // A failed or timed-out native encoder never blocks account or input
        // traffic and never resumes a prediction chain after losing a frame.
        let result = worker
            .tx
            .try_send((rgb.clone(), source))
            .ok()
            .and_then(|_| worker.rx.recv_timeout(Duration::from_millis(180)).ok());
        if result.is_none() {
            self.failed(now);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn device_failure_has_only_one_delayed_retry() {
        let mut state = Motion::default();
        let now = Instant::now();
        state.failed(now);
        assert!(!state.unavailable && state.retry_after == Some(now + Duration::from_secs(2)));
        state.failed(now + Duration::from_secs(3));
        assert!(state.unavailable);
    }

    #[test]
    fn motion_requires_repeated_large_changes_and_honors_budget() {
        let mut state = Motion::default();
        let now = Instant::now();
        let p = Profile {
            fps: 60,
            ..Default::default()
        };
        assert_eq!(target((1920, 1080), p, 2_000_000), 1_800_000);
        assert!((7_900_000..8_200_000).contains(&target((1920, 1080), p, 32_000_000)));
        let pixels = Arc::new(RgbImage::new(640, 480));
        for jpeg in [&b"LPS1"[..], b"LPR1", b"LPS1", b"LPS1"] {
            state.observe(jpeg, now);
        }
        assert_eq!(state.streak, 2);
        assert!(
            state
                .next(
                    "",
                    &pixels,
                    Some((640, 480)),
                    p,
                    2_000_000,
                    now + Duration::from_secs(1)
                )
                .is_none()
        );
        assert!(state.worker.is_none());
    }
}
