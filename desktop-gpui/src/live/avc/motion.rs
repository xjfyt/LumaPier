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

type Request = (Arc<RgbImage>, (u32, u32), bool);

struct Worker {
    size: (u32, u32),
    settings: Profile,
    bps: u32,
    since: Instant,
    defer_until: Option<Instant>,
    ready: Arc<AtomicBool>,
    startup: mpsc::Receiver<()>,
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
        let (begun, startup) = mpsc::sync_channel(1);
        let id = sid.to_owned();
        std::thread::Builder::new()
            .name("desktop-avc".into())
            .spawn(move || {
                let Some(mut encoder) = Encoder::new(size, settings.fps, bps) else {
                    return;
                };
                active.store(true, Ordering::Release);
                let _ = begun.send(());
                while let Ok((image, source, refresh)) = requests.recv() {
                    let mut packet = if refresh && !encoder.request_idr() {
                        None
                    } else {
                        encoder.encode(&image, source, &id)
                    };
                    // Drivers can silently ignore ForceKeyFrame. Never
                    // resume a broken prediction chain with a P picture.
                    if refresh && !packet.as_ref().is_some_and(|b| b[id.len() + 8] == 1) {
                        drop(encoder);
                        let Some(fresh) = Encoder::new(size, settings.fps, bps) else {
                            break;
                        };
                        encoder = fresh;
                        packet = encoder.encode(&image, source, &id);
                    }
                    let Some(packet) = packet else {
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
            defer_until: None,
            ready,
            startup,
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
    refresh: bool,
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

// Reserve time for the first encode and cap the wait even on a very
// slow link. A fixed cutoff can miss a cold GPU by a few milliseconds,
// forcing a full JPEG followed immediately by an expensive IDR.
fn startup_window(bytes: usize, budget: u32) -> Option<Duration> {
    let ms = (bytes as u64)
        .saturating_mul(8000)
        .checked_div(u64::from(budget))?;
    (ms >= 1000).then(|| Duration::from_millis((ms - 150).min(1100)))
}

fn coalesce_window(bytes: usize, budget: u32, debt: Duration) -> Duration {
    if budget == 0 || budget > 12_000_000 || bytes as u64 * 40 < u64::from(budget) {
        return Duration::ZERO;
    }
    debt.min(Duration::from_secs(1))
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
    // If one complete JPEG alone costs at least a second of link time,
    // start with a self-contained video picture. Do not send both keys.
    // Use the cached JPEG if the native worker fails or starts too slowly.
    pub(in crate::live) fn start_large(
        &mut self,
        sid: &str,
        size: (u32, u32),
        p: Profile,
        budget: u32,
        bytes: usize,
        now: Instant,
    ) -> bool {
        if self.worker.is_some()
            || self.unavailable
            || self.retry_after.is_some()
            || self.last.is_some()
            || !valid(size.0, size.1)
        {
            return false;
        }
        let Some(window) = startup_window(bytes, budget) else {
            return false;
        };
        self.streak = 2;
        self.last = Some(now);
        self.prepare(sid, size, p, budget, now);
        let Some(worker) = self.worker.as_ref() else {
            return false;
        };
        let ok = worker
            .startup
            .recv_timeout(window.saturating_sub(now.elapsed()))
            .is_ok();
        self.last = Some(Instant::now());
        ok
    }

    pub(in crate::live) fn request_idr(&mut self) {
        self.refresh = true;
    }
    pub(in crate::live) fn rest(&mut self) {
        self.last = None;
        self.streak = 0;
    }

    // Two large updates still distinguish scrolling from a solitary edit.
    // Once a previous burst has warmed the encoder, the second update can
    // use it immediately rather than putting another large JPEG on the wire.
    pub(in crate::live) fn observe(&mut self, jpeg: &[u8], now: Instant) -> bool {
        if jpeg.len() >= 12 * 1024 || jpeg.starts_with(b"LPS1") {
            self.streak = self.streak.saturating_add(1);
        } else {
            self.streak = 0;
        }
        self.last = Some(now);
        self.streak == 2
            && self
                .worker
                .as_ref()
                .is_some_and(|worker| worker.ready.load(Ordering::Acquire))
    }

    // Do not enqueue another expensive JPEG behind a large outstanding key.
    // While the link is busy, take the latest raw picture on each capture
    // tick. No sleep on the encoder thread and no extra queue of pictures.
    pub(in crate::live) fn coalescing(&self, now: Instant) -> bool {
        self.worker.as_ref().is_some_and(|w| {
            w.defer_until.is_some_and(|until| now < until) && !w.ready.load(Ordering::Acquire)
        })
    }

    pub(in crate::live) fn defer_large(
        &mut self,
        bytes: usize,
        budget: u32,
        debt: Duration,
        now: Instant,
    ) -> bool {
        let Some(worker) = self.worker.as_mut() else {
            return false;
        };
        let delay = coalesce_window(bytes, budget, debt);
        if self.streak < 2
            || delay.is_zero()
            || worker.defer_until.is_some()
            || worker.ready.load(Ordering::Acquire)
            || now >= worker.since + delay
        {
            return false;
        }
        worker.defer_until = Some(worker.since + delay);
        true
    }

    pub(in crate::live) fn prepare(
        &mut self,
        sid: &str,
        size: (u32, u32),
        p: Profile,
        budget: u32,
        now: Instant,
    ) {
        if self.worker.is_none()
            && !self.unavailable
            && self.streak >= 2
            && budget <= 12_000_000
            && self.retry_after.is_none_or(|at| now >= at)
            && valid(size.0, size.1)
        {
            self.worker = Worker::start(sid, size, p, target(size, p, budget), now);
            self.unavailable = self.worker.is_none();
        }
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
        // Captures received while warming still count as activity, even
        // when startup exceeds the 500 ms automatic motion idle limit.
        if self.coalescing(now) {
            self.last = Some(now);
        } else if self.last.is_none_or(|at| {
            now.saturating_duration_since(at)
                >= if p.mbps == 0 {
                    Duration::from_millis(500)
                } else {
                    Duration::from_secs(4)
                }
        }) {
            self.streak = 0;
        }
        if self.streak < 2 && !self.refresh {
            return None;
        }
        if self.worker.is_none() {
            self.worker = Worker::start(sid, size, p, bps, now);
            self.unavailable = self.worker.is_none();
            if !self.refresh {
                return None;
            }
        }
        let worker = self.worker.as_ref()?;
        if self.refresh && !worker.ready.load(Ordering::Acquire) {
            let _ = worker.startup.recv_timeout(Duration::from_millis(500));
        }
        if !worker.ready.load(Ordering::Acquire) {
            if matches!(worker.rx.try_recv(), Err(mpsc::TryRecvError::Disconnected))
                || now.saturating_duration_since(worker.since) > Duration::from_secs(4)
            {
                self.failed(now);
            }
            return None;
        }
        self.last = Some(now);
        let refresh = std::mem::take(&mut self.refresh);
        let timeout = if refresh {
            Duration::from_millis(900)
        } else {
            Duration::from_millis(1250)
                .saturating_sub(now.saturating_duration_since(worker.since))
                .clamp(Duration::from_millis(180), Duration::from_millis(900))
        };
        // A failed or timed-out native encoder never blocks account or input
        // traffic and never resumes a prediction chain after losing a frame.
        let result = worker
            .tx
            .try_send((rgb.clone(), source, refresh))
            .ok()
            .and_then(|_| worker.rx.recv_timeout(timeout).ok());
        if result.is_none() {
            self.failed(now);
        } else if now.saturating_duration_since(worker.since) >= Duration::from_secs(10) {
            // One short device reset must not disable recovery forever.
            self.retry_after = None;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_wait_scales_only_for_large_first_pictures() {
        assert_eq!(startup_window(623_214, 0), None);
        assert_eq!(startup_window(623_214, 32_000_000), None);
        assert_eq!(startup_window(499_999, 4_000_000), None);
        assert_eq!(
            startup_window(500_000, 4_000_000),
            Some(Duration::from_millis(850))
        );
        assert_eq!(
            startup_window(623_214, 4_000_000),
            Some(Duration::from_millis(1096))
        );
        assert_eq!(
            startup_window(623_214, 2_000_000),
            Some(Duration::from_millis(1100))
        );
    }
    #[test]
    fn cold_start_never_holds_a_free_link_or_a_small_patch() {
        let debt = Duration::from_millis(320);
        assert_eq!(coalesce_window(400_000, 32_000_000, debt), Duration::ZERO);
        assert_eq!(coalesce_window(12_000, 4_000_000, debt), Duration::ZERO);
        assert_eq!(
            coalesce_window(200_000, 4_000_000, Duration::ZERO),
            Duration::ZERO
        );
        assert_eq!(coalesce_window(200_000, 4_000_000, debt), debt);
        assert_eq!(
            coalesce_window(900_000, 2_000_000, Duration::from_secs(4)),
            Duration::from_secs(1)
        );
    }
    #[test]
    fn deferred_captures_keep_motion_active_and_stop_waiting_when_ready() {
        let now = Instant::now();
        let p = Profile::default();
        let (tx, _requests) = mpsc::sync_channel(1);
        let (_packets, rx) = mpsc::sync_channel(1);
        let ready = Arc::new(AtomicBool::new(false));
        let mut state = Motion {
            worker: Some(Worker {
                size: (640, 480),
                settings: p,
                bps: 3_600_000,
                since: now,
                ready: ready.clone(),
                defer_until: None,
                tx,
                rx,
                startup: mpsc::sync_channel(1).1,
            }),
            ..Default::default()
        };
        let debt = Duration::from_millis(700);
        assert!(!state.observe(b"LPS1", now));
        assert!(!state.defer_large(250_000, 4_000_000, debt, now));
        assert!(!state.observe(b"LPS1", now));
        assert!(state.defer_large(250_000, 4_000_000, debt, now));
        let during = now + Duration::from_millis(550);
        assert!(state.coalescing(during));
        let image = Arc::new(RgbImage::new(640, 480));
        assert!(
            state
                .next("", &image, Some((640, 480)), p, 4_000_000, during)
                .is_none()
        );
        assert_eq!(state.last, Some(during));
        assert_eq!(state.streak, 2);
        assert!(!state.coalescing(now + debt));
        assert!(!state.defer_large(250_000, 4_000_000, debt, during));
        ready.store(true, Ordering::Release);
        assert!(!state.coalescing(during));
        state.rest();
        assert!(!state.observe(b"LPS1", during));
        assert!(!state.observe(b"LPR1", during));
        assert!(!state.observe(b"LPS1", during));
        assert!(state.observe(&vec![0; 80_000], during));
    }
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
