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

enum Request {
    Frame(Arc<RgbImage>, (u32, u32), bool),
    #[cfg(windows)]
    Bitrate(u32, mpsc::SyncSender<bool>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Inputs {
    Fresh,
    Reuse,
}

// Give a replacement encoder time to produce its first IDR. A single
// desktop JPEG on a 1 Mbps link can otherwise block it for two seconds.
const RETUNE_GRACE: Duration = Duration::from_millis(450);
// A speculative rate increase continues sending on the current encoder.
// Give the new device longer to warm without blocking a single frame.
#[cfg(windows)]
const BACKGROUND_GRACE: Duration = Duration::from_millis(900);

fn rate_change(old: u32, new: u32, age: Duration) -> bool {
    // Cut quickly when delivery falls behind. Recover less frequently to
    // avoid repeated device setup on hardware with a fixed bitrate.
    (age >= Duration::from_secs(2) && new * 4 < old * 3)
        || (age >= Duration::from_secs(5) && new * 3 > old * 4)
}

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
    #[cfg(windows)]
    task: Option<std::thread::JoinHandle<()>>,
}
impl Worker {
    fn start(
        sid: &str,
        size: (u32, u32),
        settings: Profile,
        bps: u32,
        since: Instant,
        _inputs: Inputs,
    ) -> Option<Self> {
        let (tx, requests) = mpsc::sync_channel::<Request>(1);
        let (packets, rx) = mpsc::sync_channel(1);
        let ready = Arc::new(AtomicBool::new(false));
        let active = ready.clone();
        let (begun, startup) = mpsc::sync_channel(1);
        let id = sid.to_owned();
        let _task = std::thread::Builder::new()
            .name("desktop-avc".into())
            .spawn(move || {
                let Some(mut encoder) = Encoder::new(size, settings.fps, bps) else {
                    return;
                };
                #[cfg(windows)]
                if _inputs == Inputs::Reuse {
                    // Unsupported allocators leave the original per-frame
                    // upload intact. Never block an active frame on setup.
                    let _ = encoder.prepare_inputs();
                }
                active.store(true, Ordering::Release);
                let _ = begun.send(());
                #[cfg(windows)]
                let mut bps = bps;
                while let Ok(request) = requests.recv() {
                    let (image, source, refresh) = match request {
                        Request::Frame(image, source, refresh) => (image, source, refresh),
                        #[cfg(windows)]
                        Request::Bitrate(target, done) => {
                            let accepted = encoder.set_bitrate(target);
                            if accepted {
                                bps = target;
                            }
                            if done.send(accepted).is_err() {
                                break;
                            }
                            continue;
                        }
                    };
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
            #[cfg(windows)]
            task: Some(_task),
        })
    }

    #[cfg(windows)]
    fn set_rate(&mut self, bps: u32, now: Instant) -> Option<bool> {
        let (done, result) = mpsc::sync_channel(1);
        self.tx.try_send(Request::Bitrate(bps, done)).ok()?;
        let accepted = result.recv_timeout(Duration::from_millis(80)).ok()?;
        if accepted {
            self.bps = bps;
            self.since = now;
        }
        Some(accepted)
    }

    fn frame(
        &self,
        rgb: &Arc<RgbImage>,
        source: (u32, u32),
        refresh: bool,
        timeout: Duration,
    ) -> Option<Vec<u8>> {
        self.tx
            .try_send(Request::Frame(rgb.clone(), source, refresh))
            .ok()?;
        self.rx.recv_timeout(timeout).ok()
    }
}

#[cfg(windows)]
#[derive(Default)]
struct Upgrade {
    pending: Option<Worker>,
    // Disconnect both channels on retirement. Never wait for a stuck driver
    // or start another speculative encoder while the last one is exiting.
    retiring: Option<(Instant, std::thread::JoinHandle<()>)>,
    failed_at: Option<Instant>,
}

#[cfg(windows)]
impl Upgrade {
    fn cancel(&mut self) {
        if let Some(worker) = self.pending.take() {
            self.retiring = worker.task.map(|thread| (worker.since, thread));
        }
    }

    fn draining(&self) -> bool {
        self.retiring
            .as_ref()
            .is_some_and(|(_, task)| !task.is_finished())
    }

    fn busy(&self, now: Instant) -> bool {
        self.pending.is_some()
            || self
                .failed_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(5))
            || self
                .retiring
                .as_ref()
                .is_some_and(|(at, _)| now.saturating_duration_since(*at) < Duration::from_secs(5))
    }
}

#[derive(Default)]
pub(in crate::live) struct Motion {
    worker: Option<Worker>,
    #[cfg(windows)]
    upgrade: Upgrade,
    last: Option<Instant>,
    streak: u8,
    unavailable: bool,
    refresh: bool,
    retry_after: Option<Instant>,
    avoid_pool: bool,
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
    fn needs_restart(&mut self, _sid: &str, bps: u32, now: Instant) -> bool {
        let Some(w) = self.worker.as_mut() else {
            return false;
        };
        if !rate_change(w.bps, bps, now.saturating_duration_since(w.since)) {
            return false;
        }
        #[cfg(windows)]
        {
            let raising = bps > w.bps;
            // No more control calls while a prior worker is stuck. A rate
            // cut still replaces the active stream through the serial path.
            if self.upgrade.draining() {
                return !raising;
            }
            if raising && (self.refresh || self.upgrade.busy(now)) {
                return false;
            }
            match w.set_rate(bps, now) {
                Some(true) => return false,
                None => {
                    // A timeout is not a rejection. Never send this worker
                    // another frame or abandon its thread without tracking it.
                    self.upgrade.retiring = w.task.take().map(|task| (now, task));
                }
                Some(false)
                    if raising
                        && self.upgrade.failed_at.is_none()
                        && w.ready.load(Ordering::Acquire) =>
                {
                    self.upgrade.pending =
                        Worker::start(_sid, w.size, w.settings, bps, now, Inputs::Fresh);
                    if self.upgrade.pending.is_none() {
                        self.upgrade.failed_at = Some(now);
                    }
                    return false;
                }
                _ => {}
            }
        }
        true
    }

    fn failed(&mut self, now: Instant) {
        #[cfg(windows)]
        self.upgrade.cancel();
        self.worker = None;
        // Even if the delayed retry succeeds and clears its cooldown, a
        // later size change must not reintroduce a rejected upload method.
        self.avoid_pool = true;
        // A transient device reset or heavily loaded system gets one
        // new IDR attempt. Never spin on unsupported hardware.
        if self.retry_after.is_some() {
            self.unavailable = true;
        } else {
            self.retry_after = Some(now + Duration::from_secs(2));
        }
    }

    fn inputs(&self, (w, h): (u32, u32), budget: u32, restart: bool) -> Inputs {
        // Opening a pool can delay warm-up. Only try it on an ordinary
        // asynchronous start with room for JPEGs while the worker opens.
        if cfg!(windows)
            && !self.avoid_pool
            && !self.refresh
            && !restart
            && budget > 12_000_000
            && u64::from(w) * u64::from(h) <= 1920 * 1080
        {
            Inputs::Reuse
        } else {
            Inputs::Fresh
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

    pub(in crate::live) fn may_start(&self, size: (u32, u32)) -> bool {
        !self.unavailable && valid(size.0, size.1)
    }

    pub(in crate::live) fn request_idr(&mut self) {
        #[cfg(windows)]
        self.upgrade.cancel();
        self.refresh = true;
    }
    pub(in crate::live) fn rest(&mut self) {
        #[cfg(windows)]
        self.upgrade.cancel();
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
        #[cfg(windows)]
        if self.upgrade.failed_at == Some(now) {
            return true;
        }
        self.worker.as_ref().is_some_and(|w| {
            w.defer_until.is_some_and(|until| now < until)
                && (w.since == now || !w.ready.load(Ordering::Acquire))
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
        // A serial bitrate change can miss the grace period by one capture
        // tick. Only extend a previously deferred burst when the actual
        // fallback JPEG alone would occupy the link for at least a second.
        // Reuse the startup deadline, never extend it from the next tick.
        if let Some(until) = worker.defer_until
            && now >= until
            && self.streak >= 2
            && worker.settings.mbps == 0
            && let Some(window) = startup_window(bytes, budget)
            && now < worker.since + window
        {
            worker.defer_until = Some(worker.since + window);
            return true;
        }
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
            self.worker = Worker::start(sid, size, p, target(size, p, budget), now, Inputs::Fresh);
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
        if !self.may_start(size) || self.retry_after.is_some_and(|at| now < at) {
            return None;
        }
        let source = source?;
        let bps = target(size, p, budget);
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.size != size || w.settings != p)
        {
            #[cfg(windows)]
            self.upgrade.cancel();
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
            #[cfg(windows)]
            self.upgrade.cancel();
            return None;
        }
        #[cfg(windows)]
        if let Some(next) = &self.upgrade.pending {
            if bps < next.bps || self.refresh {
                self.upgrade.cancel();
            } else if now.saturating_duration_since(next.since) >= BACKGROUND_GRACE
                || matches!(next.rx.try_recv(), Err(mpsc::TryRecvError::Disconnected))
            {
                self.upgrade.cancel();
                self.upgrade.failed_at = Some(now);
            } else if next.ready.load(Ordering::Acquire) {
                // Submit this tick to only one encoder. Commit after the
                // fresh IDR. On failure the old prediction chain is intact.
                self.last = Some(now);
                let packet = next.frame(rgb, source, false, Duration::from_millis(120));
                if packet
                    .as_ref()
                    .is_some_and(|p| p.get(sid.len() + 8) == Some(&1))
                {
                    std::mem::swap(&mut self.worker, &mut self.upgrade.pending);
                    self.upgrade.cancel();
                    return packet;
                }
                self.upgrade.cancel();
                self.upgrade.failed_at = Some(now);
                return None;
            }
        }
        let restart = self.needs_restart(sid, bps, now);
        if restart {
            self.worker = None;
        }
        if self.worker.is_none() {
            self.worker = Worker::start(sid, size, p, bps, now, self.inputs(size, budget, restart));
            self.unavailable = self.worker.is_none();
            if !self.refresh {
                if restart && let Some(worker) = &mut self.worker {
                    worker.defer_until = Some(now + RETUNE_GRACE);
                }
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
        let result = worker.frame(rgb, source, refresh, timeout);
        // A requested IDR may rebuild a hardware encoder and take longer
        // than the automatic motion timeout. Keep an existing burst alive
        // from completion. An idle stream still needs two large updates.
        if refresh && result.is_some() && p.mbps == 0 && self.streak >= 2 {
            self.last = Some(now.max(Instant::now()));
        }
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
    fn automatic_retune_has_hysteresis_and_a_bounded_restart_window() {
        let old = 4_000_000;
        assert!(!rate_change(old, 1_000_000, Duration::from_millis(1999)));
        assert!(rate_change(old, 2_500_000, Duration::from_secs(2)));
        assert!(!rate_change(old, 3_500_000, Duration::from_secs(30)));
        assert!(!rate_change(old, 5_000_000, Duration::from_secs(30)));
        assert!(!rate_change(old, 6_000_000, Duration::from_secs(4)));
        assert!(rate_change(old, 6_000_000, Duration::from_secs(5)));
        assert!(RETUNE_GRACE < Duration::from_millis(500));
    }

    // Exercise handover without requiring a particular driver or reserving
    // another hardware slot. An idle worker accepts at most one picture.
    #[cfg(windows)]
    fn simulated_worker(now: Instant, bps: u32, key: bool) -> Worker {
        let (tx, requests) = mpsc::sync_channel(1);
        let (packets, rx) = mpsc::sync_channel(1);
        let task = std::thread::spawn(move || {
            if let Ok(Request::Frame(_, _, refresh)) = requests.recv() {
                let mut packet = vec![0; 9];
                packet[8] = u8::from(refresh || key);
                let _ = packets.send(packet);
            }
        });
        Worker {
            size: (640, 480),
            settings: Profile::default(),
            bps,
            since: now,
            ready: Arc::new(AtomicBool::new(true)),
            defer_until: None,
            tx,
            rx,
            task: Some(task),
            startup: mpsc::sync_channel(1).1,
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_slow_background_upgrade_keeps_sending_until_ready_or_timed_out() {
        let image = Arc::new(RgbImage::new(640, 480));
        let size = image.dimensions();
        let p = Profile::default();
        let t = Instant::now();
        let low = target(size, p, 400_000);
        let high = target(size, p, 800_000);
        for ready in [true, false] {
            let mut m = Motion {
                worker: Some(simulated_worker(t, low, false)),
                streak: 2,
                last: Some(t + Duration::from_millis(430)),
                ..Default::default()
            };
            let pending = simulated_worker(t, high, true);
            let available = pending.ready.clone();
            available.store(false, Ordering::Release);
            m.upgrade.pending = Some(pending);
            let at = |ms| t + Duration::from_millis(ms);
            let picture =
                |m: &mut Motion, ms| m.next("", &image, Some(size), p, 800_000, at(ms)).unwrap()[8];
            assert_eq!(picture(&mut m, 470), 0);
            assert!(m.upgrade.pending.is_some());
            m.worker = Some(simulated_worker(t, low, false));
            available.store(ready, Ordering::Release);
            assert_eq!(
                picture(&mut m, if ready { 530 } else { 910 }),
                u8::from(ready)
            );
            assert!(m.upgrade.pending.is_none());
            assert_eq!(m.upgrade.failed_at.is_none(), ready);
            assert_eq!(
                m.worker.as_ref().unwrap().bps,
                if ready { high } else { low }
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_ready_upgrade_needs_a_key_and_must_yield_to_a_lower_budget_or_repair() {
        let image = Arc::new(RgbImage::new(640, 480));
        let p = Profile::default();
        let t = Instant::now();
        let low = target((640, 480), p, 400_000);
        let high = target((640, 480), p, 800_000);
        assert!(low < high);
        for (key, budget, repair, switched) in [
            (true, 800_000, false, true),
            (false, 800_000, false, false),
            (true, 400_000, false, false),
            (true, 800_000, true, false),
        ] {
            let mut m = Motion {
                worker: Some(simulated_worker(t, low, false)),
                streak: 2,
                last: Some(t),
                ..Default::default()
            };
            m.upgrade.pending = Some(simulated_worker(t, high, key));
            if repair {
                m.request_idr();
            }
            let frame = m.next("", &image, Some((640, 480)), p, budget, t);
            if !key {
                assert!(frame.is_none() && m.coalescing(t));
            } else {
                assert_eq!(frame.unwrap()[8], u8::from(switched || repair));
            }
            assert_eq!(
                m.worker.as_ref().unwrap().bps,
                if switched { high } else { low }
            );
            assert!(m.upgrade.pending.is_none());
        }
    }
    #[cfg(windows)]
    #[test]
    fn a_slow_requested_key_keeps_only_an_active_motion_run_alive() {
        let image = Arc::new(RgbImage::new(640, 480));
        let size = image.dimensions();
        let p = Profile::default();
        let budget = 1_200_000;
        let bps = target(size, p, budget);
        // Model a 491 ms forced key without sleeping or requiring a GPU.
        let finished = Instant::now();
        let start = finished - Duration::from_millis(491);
        for moving in [true, false] {
            let mut m = Motion {
                worker: Some(simulated_worker(start, bps, false)),
                last: Some(start),
                streak: 2,
                ..Default::default()
            };
            if !moving {
                m.rest();
            }
            m.request_idr();
            let key = m.next("", &image, Some(size), p, budget, start).unwrap();
            assert_eq!(key[8], 1);
            // The simulated device accepts one frame per test worker.
            m.worker = Some(simulated_worker(finished, bps, false));
            let next = finished + Duration::from_millis(100);
            let packet = m.next("", &image, Some(size), p, budget, next);
            assert_eq!(packet.map(|b| b[8]), moving.then_some(0));
            m.rest();
            assert_eq!(m.streak, 0);
            assert!(m.last.is_none());
        }
    }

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

    #[cfg(windows)]
    #[test]
    fn retune_uses_the_actual_slow_jpeg_cost_and_never_extends_past_startup() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut worker = simulated_worker(start, 781_650, true);
        worker.defer_until = Some(start + RETUNE_GRACE);
        let ready = worker.ready.clone();
        ready.store(false, Ordering::Release);
        let mut state = Motion {
            worker: Some(worker),
            streak: 2,
            last: Some(at(430)),
            ..Default::default()
        };
        // Observed fallback after 463 ms on a relay estimated at 868.5 kbps.
        let retry =
            |m: &mut Motion, bytes, ms| m.defer_large(bytes, 868_500, Duration::ZERO, at(ms));
        assert!(!retry(&mut state, 12_000, 463));
        state.worker.as_mut().unwrap().settings.mbps = 1;
        assert!(!retry(&mut state, 208_454, 463));
        state.worker.as_mut().unwrap().settings.mbps = 0;
        assert!(retry(&mut state, 208_454, 463));
        assert!(state.coalescing(at(510)));
        ready.store(true, Ordering::Release);
        assert!(!state.coalescing(at(510)));
        ready.store(false, Ordering::Release);
        assert!(!state.coalescing(at(1100)));
        assert!(!retry(&mut state, 400_000, 1100));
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
                #[cfg(windows)]
                task: None,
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
        // The worker can report ready in the time between returning None
        // and the caller checking whether it should send a JPEG.
        assert!(state.coalescing(now));
        assert!(!state.coalescing(now + Duration::from_millis(1)));
        state.rest();
        assert!(!state.observe(b"LPS1", during));
        assert!(!state.observe(b"LPR1", during));
        assert!(!state.observe(b"LPS1", during));
        assert!(state.observe(&vec![0; 80_000], during));
    }
    #[cfg(windows)]
    #[test]
    fn only_ordinary_async_starts_can_try_input_reuse() {
        let mut m = Motion::default();
        let hd = (1920, 1080);
        let lan = 32_000_000;
        assert_eq!(m.inputs(hd, lan, false), Inputs::Reuse);
        assert_eq!(m.inputs(hd, 12_000_000, false), Inputs::Fresh);
        assert_eq!(m.inputs((1920, 1082), lan, false), Inputs::Fresh);
        assert_eq!(m.inputs(hd, lan, true), Inputs::Fresh);
        m.request_idr();
        assert_eq!(m.inputs(hd, lan, false), Inputs::Fresh);
        m.refresh = false;
        m.failed(Instant::now());
        assert_eq!(m.inputs(hd, lan, false), Inputs::Fresh);
        m.retry_after = None;
        assert_eq!(m.inputs(hd, lan, false), Inputs::Fresh);
        assert_eq!(Motion::default().inputs(hd, lan, false), Inputs::Reuse);
    }

    #[test]
    fn device_failure_has_only_one_delayed_retry() {
        let mut state = Motion::default();
        let now = Instant::now();
        assert!(state.may_start((1920, 1080)));
        assert!(!state.may_start((1919, 1080)));
        state.failed(now);
        assert!(state.may_start((1920, 1080)));
        assert!(!state.unavailable && state.retry_after == Some(now + Duration::from_secs(2)));
        state.failed(now + Duration::from_secs(3));
        assert!(state.unavailable);
        assert!(!state.may_start((1920, 1080)));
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
