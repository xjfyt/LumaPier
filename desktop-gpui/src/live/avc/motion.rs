//! The device can take hundreds of milliseconds to start. Keep serving
//! desktop updates until the native worker is ready, then submit at most
//! one frame at a time. Never move a COM object between worker threads.
#[cfg(all(windows, any(test, feature = "office-observer")))]
mod idr;
use super::{Encoder, RgbImage, valid};
use crate::live::Profile;
#[cfg(windows)]
use std::sync::OnceLock;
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
    #[cfg(windows)]
    RateCut,
}

// A whole-second report can include mostly fast traffic. A finer sample
// may arrive while a driver which refused the rate change is opening.
// Seal the decision before publishing readiness, on the same COM thread.
#[cfg(windows)]
fn finish_cut<T>(
    initial: T,
    bps: u32,
    correction: &OnceLock<u32>,
    reopen: impl FnOnce(u32) -> Option<T>,
) -> Option<(T, u32)> {
    let final_bps = *correction.get_or_init(|| bps);
    if final_bps == bps {
        return Some((initial, bps));
    }
    drop(initial);
    Some((reopen(final_bps)?, final_bps))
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

fn idle_window(settings: Profile) -> Duration {
    if settings.mbps == 0 {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(4)
    }
}

struct Worker {
    size: (u32, u32),
    settings: Profile,
    bps: u32,
    since: Instant,
    defer: Option<std::ops::Range<Instant>>,
    ready: Arc<AtomicBool>,
    startup: mpsc::Receiver<()>,
    tx: mpsc::SyncSender<Request>,
    rx: mpsc::Receiver<Result<Vec<u8>, Duration>>,
    #[cfg(windows)]
    task: Option<std::thread::JoinHandle<()>>,
    #[cfg(windows)]
    predictions: u8,
    #[cfg(windows)]
    delivery: Option<(Instant, Instant)>,
    #[cfg(windows)]
    cut: Option<Arc<OnceLock<u32>>>,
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
        #[cfg(windows)]
        let cut = (_inputs == Inputs::RateCut).then(|| Arc::new(OnceLock::new()));
        #[cfg(windows)]
        let opening = cut.clone();
        let id = sid.to_owned();
        let _task = std::thread::Builder::new()
            .name("desktop-avc".into())
            .spawn(move || {
                #[cfg(windows)]
                let mut bps = bps;
                #[cfg(windows)]
                let started = Encoder::open(size, settings.fps, &mut bps, opening.as_deref());
                #[cfg(not(windows))]
                let started = Encoder::new(size, settings.fps, bps);
                let Some(mut encoder) = started else {
                    return;
                };
                #[cfg(windows)]
                if let Some(slot) = opening {
                    let Some(opened) = finish_cut(encoder, bps, &slot, |target| {
                        // No frames can be submitted before readiness. A
                        // closed channel means the session retired this run.
                        if !matches!(requests.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                            return None;
                        }
                        Encoder::new(size, settings.fps, target)
                    }) else {
                        return;
                    };
                    (encoder, bps) = opened;
                }
                #[cfg(windows)]
                if _inputs == Inputs::Reuse {
                    // Unsupported allocators leave the original per-frame
                    // upload intact. Never block an active frame on setup.
                    let _ = encoder.prepare_inputs();
                }
                active.store(true, Ordering::Release);
                let _ = begun.send(());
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
                    let started = Instant::now();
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
                        // Signal failure before native Flush/Shutdown. Slow
                        // teardown is not time spent encoding this frame.
                        let _ = packets.send(Err(started.elapsed()));
                        break;
                    };
                    if packets.send(Ok(packet)).is_err() {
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
            defer: None,
            ready,
            startup,
            tx,
            rx,
            #[cfg(windows)]
            task: Some(_task),
            #[cfg(windows)]
            predictions: 0,
            #[cfg(windows)]
            delivery: None,
            #[cfg(windows)]
            cut,
        })
    }

    #[cfg(windows)]
    fn correct_cut(&mut self, target: u32, now: Instant) {
        // Never reset the startup deadline or the ordinary rate hysteresis.
        if let Some(slot) = &self.cut
            && self.settings.mbps == 0
            && target <= self.bps / 2
            && self
                .defer
                .as_ref()
                .is_some_and(|r| now < r.start + RETUNE_GRACE)
            && slot.set(target).is_ok()
        {
            self.bps = target;
        }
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
    ) -> Result<Vec<u8>, Duration> {
        self.tx
            .try_send(Request::Frame(rgb.clone(), source, refresh))
            .map_err(|_| Duration::ZERO)?;
        self.rx
            .recv_timeout(timeout)
            .unwrap_or_else(|error| match error {
                mpsc::RecvTimeoutError::Timeout => Err(timeout),
                mpsc::RecvTimeoutError::Disconnected => Err(Duration::ZERO),
            })
    }

    #[cfg(windows)]
    fn expire_delivery(&mut self, now: Instant) {
        if self.delivery.is_some_and(|(_, last)| {
            now.saturating_duration_since(last) >= idle_window(self.settings)
        }) {
            self.delivery = None;
            self.predictions = 0;
        }
    }

    // A rate change alters 'since', and an idle device can be open for
    // hours. Rearm retries only after a sustained burst of actual output.
    #[cfg(windows)]
    fn delivered(&mut self, now: Instant, prediction: bool) -> bool {
        self.expire_delivery(now);
        let (first, last) = self.delivery.get_or_insert((now, now));
        *last = now;
        self.predictions = if prediction {
            self.predictions.saturating_add(1)
        } else {
            0
        };
        self.predictions >= 30 && now.saturating_duration_since(*first) >= Duration::from_secs(10)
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

// A running encoder can miss its deadline twice during a short burst of
// GPU contention. Cold devices and rejected inputs still get just one retry.
#[cfg(windows)]
#[derive(Default)]
struct Recovery {
    extra: bool,
    retiring: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl Recovery {
    fn after_failure(
        &mut self,
        first: bool,
        worker: Option<&mut Worker>,
        ordinary_frame: Option<Duration>,
    ) -> bool {
        let slow = worker.as_ref().is_some_and(|w| w.predictions >= 30)
            && ordinary_frame.is_some_and(|d| d >= Duration::from_millis(100));
        // Keep only the join handle. Keeping the request channel alive
        // here could leave an idle encoder waiting forever.
        self.retiring = worker.and_then(|w| w.task.take());
        let retry = !first && self.extra && slow;
        self.extra = first && slow;
        retry
    }
}

// A recovered device must finish retiring before its replacement opens.
// Keep the original rate-cut deadline across that non-blocking handoff.
#[cfg(windows)]
struct Retune {
    since: Instant,
    size: (u32, u32),
    settings: Profile,
}

#[derive(Default)]
pub(in crate::live) struct Motion {
    #[cfg(all(windows, any(test, feature = "office-observer")))]
    pub(in crate::live) trial: idr::Trial,
    #[cfg(windows)]
    retune: Option<Retune>,
    worker: Option<Worker>,
    #[cfg(windows)]
    upgrade: Upgrade,
    #[cfg(windows)]
    recovery: Recovery,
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
            #[cfg(any(test, feature = "office-observer"))]
            if raising && self.trial.cooling_down(now) {
                return false;
            }
            // No more control calls while a prior worker is stuck. A rate
            // cut still replaces the active stream through the serial path.
            if self.upgrade.draining() || !w.ready.load(Ordering::Acquire) {
                return !raising;
            }
            if raising && (self.refresh || self.upgrade.busy(now)) {
                return false;
            }
            match w.set_rate(bps, now) {
                Some(true) => {
                    #[cfg(any(test, feature = "office-observer"))]
                    self.trial.online_change(raising);
                    return false;
                }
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

    fn failed(&mut self, now: Instant, _ordinary_frame: Option<Duration>) {
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        self.trial.reset("retry");
        #[cfg(windows)]
        self.upgrade.cancel();
        #[cfg(windows)]
        let extra = self.recovery.after_failure(
            self.retry_after.is_none(),
            self.worker.as_mut(),
            _ordinary_frame,
        );
        self.worker = None;
        // Even if the delayed retry succeeds and clears its cooldown, a
        // later size change must not reintroduce a rejected upload method.
        self.avoid_pool = true;
        #[cfg(windows)]
        if extra {
            self.retry_after = Some(now + Duration::from_secs(5));
            return;
        }
        // A transient device reset or heavily loaded system gets one
        // new IDR attempt. Never spin on unsupported hardware.
        if self.retry_after.is_some() {
            self.unavailable = true;
        } else {
            self.retry_after = Some(now + Duration::from_secs(2));
        }
    }

    fn retry_ready(&self, now: Instant) -> bool {
        if self.retry_after.is_some_and(|at| now < at) {
            return false;
        }
        #[cfg(windows)]
        if self.worker.is_none() {
            return (self.retry_after.is_none() || !self.upgrade.draining())
                && self
                    .recovery
                    .retiring
                    .as_ref()
                    .is_none_or(|t| t.is_finished());
        }
        true
    }

    fn discard_worker(&mut self) {
        // Track a ready worker's shutdown without delaying the next frame.
        // If a previous shutdown is still running, or a device is still
        // opening, wait for this worker to exit before starting one more.
        #[cfg(windows)]
        if let Some(worker) = &mut self.worker
            && let Some(task) = worker.task.take()
        {
            if worker.ready.load(Ordering::Acquire) && !self.upgrade.draining() {
                self.upgrade.retiring = Some((worker.since, task));
            } else {
                self.recovery.retiring = Some(task);
            }
        }
        self.worker = None;
    }

    fn inputs(&self, (w, h): (u32, u32), budget: u32, restart: bool) -> Inputs {
        #[cfg(windows)]
        if self.retune.is_some() {
            return Inputs::RateCut;
        }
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
        {
            self.retune = None;
            self.upgrade.cancel();
            if let Some(w) = &mut self.worker {
                w.cut = None;
            }
        }
        self.refresh = true;
    }
    pub(in crate::live) fn rest(&mut self) {
        #[cfg(windows)]
        {
            self.retune = None;
            self.upgrade.cancel();
            if let Some(worker) = &mut self.worker {
                worker.delivery = None;
                worker.predictions = 0;
                worker.cut = None;
            }
        }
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
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        if self.trial.held_at == Some(now) {
            return true;
        }
        #[cfg(windows)]
        if self.upgrade.failed_at == Some(now)
            || self
                .retune
                .as_ref()
                .is_some_and(|r| now < r.since + RETUNE_GRACE)
        {
            return true;
        }
        self.worker.as_ref().is_some_and(|w| {
            #[cfg(windows)]
            if w.cut.is_some() && self.streak >= 2 && w.defer.as_ref().is_some_and(|r| now < r.end)
            {
                // It may have become ready just after next returned None.
                return true;
            }
            w.defer.as_ref().is_some_and(|window| now < window.end)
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
        if let Some(wait) = &mut worker.defer
            && now >= wait.end
            && self.streak >= 2
            && worker.settings.mbps == 0
            && let Some(window) = startup_window(bytes, budget)
            && now < wait.start + window
        {
            wait.end = wait.start + window;
            return true;
        }
        let delay = coalesce_window(bytes, budget, debt);
        if self.streak < 2
            || delay.is_zero()
            || worker.defer.is_some()
            || worker.ready.load(Ordering::Acquire)
            || now >= worker.since + delay
        {
            return false;
        }
        worker.defer = Some(worker.since..worker.since + delay);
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
            && self.retry_ready(now)
            && valid(size.0, size.1)
        {
            self.worker = Worker::start(sid, size, p, target(size, p, budget), now, Inputs::Fresh);
            self.unavailable = self.worker.is_none();
        }
    }

    fn install(&mut self, worker: Option<Worker>, restart: bool) {
        #[cfg(windows)]
        let pending = self.retune.take();
        self.worker = worker;
        self.unavailable = self.worker.is_none();
        if restart
            && !self.refresh
            && let Some(w) = &mut self.worker
        {
            // Keep the actual device age and the tick on which it opened.
            // Charge retirement to the original startup and JPEG deadlines.
            let since = w.since;
            #[cfg(windows)]
            let since = pending.map_or(since, |r| r.since);
            w.defer = Some(since..since + RETUNE_GRACE);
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
        #[cfg(windows)]
        if self.retune.as_ref().is_some_and(|r| {
            r.size != size || r.settings != p || source.is_none() || now >= r.since + RETUNE_GRACE
        }) {
            self.retune = None;
        }
        if !self.may_start(size) || !self.retry_ready(now) {
            return None;
        }
        #[cfg(windows)]
        if source.is_none()
            && let Some(w) = &mut self.worker
        {
            w.cut = None;
        }
        let source = source?;
        let bps = target(size, p, budget);
        if self
            .worker
            .as_ref()
            .is_some_and(|w| w.size != size || w.settings != p)
        {
            #[cfg(all(windows, any(test, feature = "office-observer")))]
            self.trial
                .reset(if self.worker.as_ref().is_some_and(|w| w.size != size) {
                    "resize"
                } else {
                    "profile"
                });
            #[cfg(windows)]
            self.upgrade.cancel();
            self.discard_worker();
        }
        // Captures received while warming still count as activity, even
        // when startup exceeds the 500 ms automatic motion idle limit.
        if self.coalescing(now) {
            self.last = Some(now);
        } else if self
            .last
            .is_none_or(|at| now.saturating_duration_since(at) >= idle_window(p))
        {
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
                let packet = next
                    .frame(rgb, source, false, Duration::from_millis(120))
                    .ok();
                if packet
                    .as_ref()
                    .is_some_and(|p| p.get(sid.len() + 8) == Some(&1))
                {
                    // An uncommitted candidate is the only safe picture to skip.
                    // Request fresh pixels next tick, with the old chain intact.
                    #[cfg(any(test, feature = "office-observer"))]
                    if let Some(key) = &packet
                        && self.trial.hold(
                            key.len(),
                            now,
                            idr::eligible(self.worker.as_ref(), next, now),
                        )
                    {
                        self.upgrade.cancel();
                        return None;
                    }
                    std::mem::swap(&mut self.worker, &mut self.upgrade.pending);
                    self.upgrade.cancel();
                    return packet;
                }
                self.upgrade.cancel();
                self.upgrade.failed_at = Some(now);
                return None;
            }
        }
        #[cfg(windows)]
        if !self.refresh
            && let Some(w) = &mut self.worker
        {
            w.correct_cut(bps, now);
        }
        let restart = self.needs_restart(sid, bps, now);
        if restart {
            #[cfg(all(windows, any(test, feature = "office-observer")))]
            self.trial
                .reset(if self.worker.as_ref().is_some_and(|w| bps > w.bps) {
                    "serial_raise"
                } else {
                    "rate_cut"
                });
            #[cfg(windows)]
            let cut = !self.refresh
                && p.mbps == 0
                && self
                    .worker
                    .as_ref()
                    .is_some_and(|w| bps < w.bps && w.ready.load(Ordering::Acquire));
            self.discard_worker();
            #[cfg(windows)]
            if cut {
                self.retune = Some(Retune {
                    since: now,
                    size,
                    settings: p,
                });
            }
        }
        if self.worker.is_none() {
            if !self.retry_ready(now) {
                return None;
            }
            #[cfg(windows)]
            let restart = restart || self.retune.is_some();
            let inputs = self.inputs(size, budget, restart);
            self.install(Worker::start(sid, size, p, bps, now, inputs), restart);
            if !self.refresh {
                return None;
            }
        }
        let worker = self.worker.as_mut()?;
        if self.refresh && !worker.ready.load(Ordering::Acquire) {
            let _ = worker.startup.recv_timeout(Duration::from_millis(500));
        }
        if !worker.ready.load(Ordering::Acquire) {
            if matches!(worker.rx.try_recv(), Err(mpsc::TryRecvError::Disconnected))
                || now.saturating_duration_since(worker.since) > Duration::from_secs(4)
            {
                self.failed(now, None);
            }
            return None;
        }
        self.last = Some(now);
        let refresh = std::mem::take(&mut self.refresh);
        #[cfg(windows)]
        {
            worker.cut = None;
        }
        let timeout = if refresh {
            Duration::from_millis(900)
        } else {
            Duration::from_millis(1250)
                .saturating_sub(now.saturating_duration_since(worker.since))
                .clamp(Duration::from_millis(180), Duration::from_millis(900))
        };
        // A failed or timed-out native encoder never blocks account or input
        // traffic and never resumes a prediction chain after losing a frame.
        #[cfg(windows)]
        worker.expire_delivery(now);
        let result = worker.frame(rgb, source, refresh, timeout);
        let packet = match result {
            Ok(packet) => packet,
            Err(elapsed) => {
                self.failed(now, (!refresh).then_some(elapsed));
                return None;
            }
        };
        // A requested IDR may rebuild a hardware encoder and take longer
        // than the automatic motion timeout. Keep an existing burst alive
        // from completion. An idle stream still needs two large updates.
        if refresh && p.mbps == 0 && self.streak >= 2 {
            self.last = Some(now.max(Instant::now()));
        }
        #[cfg(windows)]
        let stable = worker.delivered(Instant::now(), packet.get(sid.len() + 8) == Some(&0));
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        if packet.get(sid.len() + 8) == Some(&1) {
            self.trial.key(packet.len(), refresh);
        }
        #[cfg(not(windows))]
        let stable = now.saturating_duration_since(worker.since) >= Duration::from_secs(10);
        if stable {
            // One short device reset must not disable recovery forever.
            self.retry_after = None;
        }
        Some(packet)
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
        simulated_packet(now, bps, key, 9)
    }

    #[cfg(windows)]
    fn simulated_packet(now: Instant, bps: u32, key: bool, bytes: usize) -> Worker {
        let (tx, requests) = mpsc::sync_channel(1);
        let (packets, rx) = mpsc::sync_channel(1);
        let task = std::thread::spawn(move || {
            if let Ok(Request::Frame(_, _, refresh)) = requests.recv() {
                let mut packet = vec![0; bytes];
                packet[8] = u8::from(refresh || key);
                let _ = packets.send(Ok(packet));
            }
        });
        Worker {
            size: (640, 480),
            settings: Profile::default(),
            bps,
            since: now,
            ready: Arc::new(AtomicBool::new(true)),
            defer: None,
            tx,
            rx,
            task: Some(task),
            predictions: 0,
            delivery: None,
            cut: None,
            startup: mpsc::sync_channel(1).1,
        }
    }

    #[cfg(windows)]
    #[test]
    fn idr_experiment_only_postpones_a_disposable_upgrade() {
        let image = Arc::new(RgbImage::new(640, 480));
        let size = image.dimensions();
        let t = Instant::now();
        for (auto, mbps, repair, established, should_hold) in [
            (true, 0, false, true, true),
            (true, 0, false, false, false),
            (false, 0, false, true, false),
            (true, 1, false, true, false),
            (true, 0, true, true, false),
        ] {
            let p = Profile {
                auto,
                mbps,
                ..Default::default()
            };
            let low = target(size, p, 400_000);
            let high = target(size, p, 800_000);
            let mut worker = simulated_worker(t, low, false);
            worker.settings = p;
            if established {
                worker.delivered(t, true);
            }
            let mut m = Motion {
                worker: Some(worker),
                streak: 2,
                last: Some(t),
                ..Default::default()
            };
            let mut candidate = simulated_packet(t, high, true, 159_601);
            candidate.settings = p;
            m.upgrade.pending = Some(candidate);
            m.trial.mode = idr::Mode::Guard;
            m.trial
                .sample(true, Some(150_000), 1_200_000, Duration::ZERO);
            if repair {
                m.request_idr();
            }
            let frame = m.next("", &image, Some(size), p, 800_000, t);
            assert!(m.upgrade.pending.is_none() && m.upgrade.failed_at.is_none());
            if should_hold {
                assert!(frame.is_none() && m.coalescing(t));
                assert_eq!(m.worker.as_ref().unwrap().bps, low);
                let next = t + Duration::from_millis(33);
                assert!(!m.coalescing(next));
                let old = m.next("", &image, Some(size), p, 800_000, next).unwrap();
                assert_eq!(old[8], 0);
            } else {
                assert_eq!(frame.unwrap()[8], 1);
                assert_eq!(
                    m.worker.as_ref().unwrap().bps,
                    if repair { low } else { high }
                );
            }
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
    fn a_second_cut_can_correct_one_unpublished_open_without_extending_its_deadline() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut worker = simulated_worker(t, 3_736_530, true);
        let slot = Arc::new(OnceLock::new());
        worker.cut = Some(slot.clone());
        worker.defer = Some(t..t + RETUNE_GRACE);
        worker.ready.store(false, Ordering::Release);
        worker.correct_cut(1_868_266, at(100));
        assert!(slot.get().is_none());
        worker.correct_cut(748_440, at(168));
        worker.correct_cut(300_000, at(210));
        assert_eq!(worker.bps, 748_440);
        assert_eq!(worker.since, t);
        let original = Arc::new(());
        let weak = Arc::downgrade(&original);
        let (_, selected) = finish_cut(original, 3_736_530, &slot, |rate| {
            assert!(weak.upgrade().is_none());
            assert_eq!(rate, worker.bps);
            Some(Arc::new(()))
        })
        .unwrap();
        assert_eq!(selected, 748_440);
        let ready = worker.ready.clone();
        let mut m = Motion {
            worker: Some(worker),
            streak: 2,
            last: Some(t),
            ..Default::default()
        };
        assert!(m.coalescing(at(449)) && !m.coalescing(at(450)));
        assert!(!m.defer_large(103_949, 831_600, Duration::ZERO, at(450)));
        assert!(m.defer_large(103_950, 831_600, Duration::ZERO, at(450)));
        assert!(m.coalescing(at(849)) && !m.coalescing(at(850)));
        assert!(m.defer_large(169_549, 831_600, Duration::ZERO, at(860)));
        assert!(m.coalescing(at(1099)) && !m.coalescing(at(1100)));
        ready.store(true, Ordering::Release);
        assert!(m.coalescing(at(870)));
        let image = Arc::new(RgbImage::new(640, 480));
        let packet = m.next(
            "",
            &image,
            Some(image.dimensions()),
            Profile::default(),
            831_600,
            at(899),
        );
        assert_eq!(packet.unwrap()[8], 1);
        assert!(!m.coalescing(at(900)));
        assert!(m.worker.as_ref().unwrap().cut.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn peeking_at_output_setup_leaves_late_corrections_for_the_ready_check() {
        let slot = OnceLock::new();
        // SAFETY: exactly the borrowed slot passed by Encoder::open.
        let peek =
            || unsafe { super::super::peek_cut(std::ptr::from_ref(&slot).cast(), 3_736_530) };
        let before = peek();
        assert_eq!(before, 3_736_530);
        slot.set(748_440u32).unwrap();

        // A later candidate consumed the cut. Do not rebuild it a second time.
        let selected = peek();
        assert_eq!(selected, 748_440);
        assert_eq!(
            finish_cut(7, selected, &slot, |_| unreachable!()),
            Some((7, selected))
        );

        // The original candidate committed before the cut. It must still reopen.
        assert_eq!(
            finish_cut(7, before, &slot, |bps| {
                assert_eq!(bps, selected);
                Some(8)
            }),
            Some((8, selected))
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows hardware encoder"]
    fn native_output_setup_reports_the_committed_cut_before_the_first_idr() {
        let slot = OnceLock::from(748_440);
        let size = (1920, 1080);
        let mut bps = 3_736_530;
        let encoder = Encoder::open(size, 30, &mut bps, Some(&slot)).unwrap();
        assert_eq!(bps, 748_440);
        let (mut encoder, _) = finish_cut(encoder, bps, &slot, |_| unreachable!()).unwrap();
        let image = RgbImage::new(size.0, size.1);
        assert_eq!(encoder.encode(&image, size, "").unwrap()[8], 1);
    }

    #[cfg(windows)]
    #[test]
    fn opening_is_sealed_before_the_first_frame_and_ignores_late_or_ineligible_cuts() {
        let t = Instant::now();
        let mut w = simulated_worker(t, 3_736_530, true);
        w.defer = Some(t..t + Duration::from_millis(1100));
        let slot = Arc::new(OnceLock::new());
        w.cut = Some(slot.clone());
        w.correct_cut(748_440, t + RETUNE_GRACE);
        assert!(slot.get().is_none());
        w.settings.mbps = 1;
        w.correct_cut(748_440, t);
        assert!(slot.get().is_none());
        w.settings.mbps = 0;
        assert_eq!(
            finish_cut(7, w.bps, &slot, |_| unreachable!()),
            Some((7, w.bps))
        );
        w.correct_cut(748_440, t);
        assert_eq!(w.bps, 3_736_530);
        let failed = OnceLock::from(748_440);
        assert!(finish_cut(7, w.bps, &failed, |_| None).is_none());

        let mut m = Motion {
            worker: Some(w),
            ..Default::default()
        };
        m.rest();
        assert!(m.worker.as_ref().unwrap().cut.is_none());
        m.worker.as_mut().unwrap().cut = Some(slot);
        m.request_idr();
        assert!(m.worker.as_ref().unwrap().cut.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn retune_uses_the_actual_slow_jpeg_cost_and_never_extends_past_startup() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut worker = simulated_worker(start, 781_650, true);
        worker.defer = Some(start..start + RETUNE_GRACE);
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
                defer: None,
                tx,
                rx,
                #[cfg(windows)]
                task: None,
                #[cfg(windows)]
                predictions: 0,
                #[cfg(windows)]
                delivery: None,
                #[cfg(windows)]
                cut: None,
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
    fn retry_rearms_on_delivered_motion_not_worker_age_or_a_rate_change() {
        let now = Instant::now();
        let mut w = simulated_worker(now, 4_000_000, false);
        let first = now + Duration::from_secs(20);
        assert!(!w.delivered(first, false));
        for i in 1..100 {
            assert!(!w.delivered(first + Duration::from_millis(i * 100), true));
        }
        // A successful rate change restarts the retune timer only.
        w.since = first + Duration::from_millis(9800);
        assert!(w.delivered(first + Duration::from_secs(10), true));
        w.expire_delivery(first + Duration::from_millis(10_499));
        assert_eq!(w.predictions, 100);
        w.expire_delivery(first + Duration::from_millis(10_500));
        assert_eq!(w.predictions, 0);
        assert!(w.delivery.is_none());
        assert!(!w.delivered(first + Duration::from_millis(10_500), true));
        assert_eq!(w.predictions, 1);
        // Repeated independent keys are not an established prediction chain.
        for i in 0..=110 {
            assert!(!w.delivered(first + Duration::from_millis(10_600 + i * 100), i % 30 != 0));
        }
        let mut m = Motion {
            worker: Some(w),
            ..Default::default()
        };
        m.rest();
        let w = m.worker.as_ref().unwrap();
        assert!(w.delivery.is_none());
        assert_eq!(w.predictions, 0);
    }

    #[cfg(windows)]
    fn rejected_cut(now: Instant) -> (Motion, mpsc::Sender<()>) {
        let (release, exit) = mpsc::channel();
        let (tx, requests) = mpsc::sync_channel(1);
        let mut w = simulated_worker(now - Duration::from_secs(3), 972_000, false);
        w.tx = tx;
        w.task.take().unwrap().join().unwrap();
        w.task = Some(std::thread::spawn(move || {
            let Ok(Request::Bitrate(540_000, done)) = requests.recv() else {
                panic!("expected automatic rate cut")
            };
            done.send(false).unwrap();
            let _ = exit.recv();
        }));
        let mut m = Motion {
            worker: Some(w),
            streak: 2,
            last: Some(now),
            retry_after: Some(now - Duration::from_secs(2)),
            ..Default::default()
        };
        let image = Arc::new(RgbImage::new(640, 480));
        assert!(
            m.next(
                "",
                &image,
                Some(image.dimensions()),
                Profile::default(),
                600_000,
                now
            )
            .is_none()
        );
        assert!(m.worker.is_none() && !m.retry_ready(now) && m.coalescing(now));
        (m, release)
    }

    #[cfg(windows)]
    #[test]
    fn retiring_rate_cut_expires_or_yields_to_settings_still_and_repair() {
        let t = Instant::now();
        for case in 0..6 {
            let (mut m, _release) = rejected_cut(t);
            let mut p = Profile::default();
            let mut size = (640, 480);
            let mut now = t + RETUNE_GRACE - Duration::from_millis(1);
            match case {
                0 => now += Duration::from_millis(1),
                1 => p.fps = 60,
                2 => size = (800, 600),
                3 => m.rest(),
                4 => m.request_idr(),
                _ => {}
            }
            let image = Arc::new(RgbImage::new(size.0, size.1));
            let source = (case != 5).then_some(size);
            assert!(m.next("", &image, source, p, 600_000, now).is_none());
            assert!(m.worker.is_none() && !m.coalescing(now) && !m.retry_ready(now));
            assert_eq!(m.refresh, case == 4);
        }
    }

    #[cfg(windows)]
    #[test]
    fn one_retune_deadline_covers_shutdown_and_open_then_key_or_fallback() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let image = Arc::new(RgbImage::new(640, 480));
        for success in [false, true] {
            let (mut m, release) = rejected_cut(t);
            let frame = |m: &mut Motion, ms| {
                m.next(
                    "",
                    &image,
                    Some(image.dimensions()),
                    Profile::default(),
                    600_000,
                    at(ms),
                )
            };
            assert!(frame(&mut m, 80).is_none() && m.coalescing(at(80)));
            release.send(()).unwrap();
            m.upgrade.retiring.take().unwrap().1.join().unwrap();
            assert!(m.retry_ready(at(100)));
            let worker = simulated_worker(at(100), 540_000, true);
            let ready = worker.ready.clone();
            m.install(Some(worker), true);
            assert!(m.coalescing(at(100)) && !m.coalescing(at(101)));
            ready.store(false, Ordering::Release);
            assert!(m.coalescing(at(449)) && !m.coalescing(at(450)));
            if !success {
                // A disconnected native opener must allow a JPEG this tick.
                let w = m.worker.as_mut().unwrap();
                w.tx = mpsc::sync_channel(1).0;
                w.task.take().unwrap().join().unwrap();
                assert!(frame(&mut m, 200).is_none());
                assert!(!m.coalescing(at(200)) && m.worker.is_none());
                continue;
            }
            assert!(m.defer_large(169_549, 600_000, Duration::ZERO, at(450)));
            assert!(m.coalescing(at(1099)) && !m.coalescing(at(1100)));
            ready.store(true, Ordering::Release);
            assert_eq!(frame(&mut m, 470).unwrap()[8], 1);
            assert!(m.retry_after.is_some());
        }
    }
    #[cfg(windows)]
    #[test]
    fn serial_replacements_cannot_stack_slow_shutdowns() {
        let now = Instant::now();
        let mut state = Motion::default();
        let mut release = Vec::new();
        for first in [true, false] {
            let (tx, latch) = mpsc::channel::<()>();
            let shutdown = std::thread::spawn(move || {
                let _ = latch.recv();
            });
            release.push(tx);
            let mut worker = simulated_worker(now, 4_000_000, false);
            let old = worker.task.replace(shutdown).unwrap();
            state.worker = Some(worker);
            state.discard_worker();
            old.join().unwrap();
            assert!(state.upgrade.draining());
            assert_eq!(state.retry_ready(now), first);
        }
        drop(release);
        state.upgrade.retiring.take().unwrap().1.join().unwrap();
        state.recovery.retiring.take().unwrap().join().unwrap();
        assert!(state.retry_ready(now));
    }

    #[cfg(windows)]
    #[test]
    fn early_rejection_reports_encoding_cost_before_device_teardown() {
        let now = Instant::now();
        let rgb = Arc::new(RgbImage::new(640, 480));
        let mut w = simulated_worker(now, 4_000_000, false);
        let (tx, requests) = mpsc::sync_channel(1);
        let (packets, rx) = mpsc::sync_channel(1);
        let (release, exit) = mpsc::channel::<()>();
        w.tx = tx;
        w.rx = rx;
        w.task.take().unwrap().join().unwrap();
        let cost = Duration::from_millis(4);
        let task = std::thread::spawn(move || {
            assert!(matches!(requests.recv(), Ok(Request::Frame(_, _, false))));
            packets.send(Err(cost)).unwrap();
            let _ = exit.recv();
        });
        let deadline = Duration::from_secs(2);
        assert_eq!(w.frame(&rgb, rgb.dimensions(), false, deadline), Err(cost));
        assert!(!task.is_finished());
        release.send(()).unwrap();
        task.join().unwrap();
        assert_eq!(
            w.frame(&rgb, rgb.dimensions(), false, deadline),
            Err(Duration::ZERO)
        );
    }

    #[cfg(windows)]
    #[test]
    fn size_change_waits_for_an_abandoned_device_open() {
        let now = Instant::now();
        let rgb = Arc::new(RgbImage::new(800, 600));
        let mut w = simulated_worker(now, 4_000_000, false);
        let (release, wait) = mpsc::channel::<()>();
        let opener = std::thread::spawn(move || {
            let _ = wait.recv();
        });
        w.ready.store(false, Ordering::Release);
        let old = w.task.replace(opener).unwrap();
        let mut m = Motion {
            worker: Some(w),
            retry_after: Some(now),
            last: Some(now),
            streak: 2,
            ..Default::default()
        };
        for _ in 0..3 {
            assert!(
                m.next(
                    "",
                    &rgb,
                    Some(rgb.dimensions()),
                    Profile::default(),
                    4_000_000,
                    now
                )
                .is_none()
            );
            assert!(m.worker.is_none());
            assert!(!m.retry_ready(now));
        }
        release.send(()).unwrap();
        m.recovery.retiring.take().unwrap().join().unwrap();
        old.join().unwrap();
        assert!(m.retry_ready(now));
    }

    #[cfg(windows)]
    #[test]
    fn only_two_established_slow_streams_earn_one_extra_restart() {
        let now = Instant::now();
        let slow = Some(Duration::from_millis(100));
        let fail = |m: &mut Motion, at, predictions, elapsed| {
            let mut worker = simulated_worker(at, 4_000_000, false);
            worker.predictions = predictions;
            m.worker = Some(worker);
            m.failed(at, elapsed);
            // Dropping the request sender lets an idle worker exit.
            m.recovery.retiring.take().unwrap().join().unwrap();
        };
        for (count, elapsed, allowed) in [
            (30, slow, true),
            (29, slow, false),
            (30, Some(Duration::from_millis(99)), false),
            (30, None, false), // cold start or a requested key
        ] {
            for first in [true, false] {
                let mut m = Motion::default();
                let second = now + Duration::from_secs(3);
                let (a, b) = ((count, elapsed), (30, slow));
                let (a, b) = if first { (a, b) } else { (b, a) };
                fail(&mut m, now, a.0, a.1);
                assert_eq!(m.retry_after, Some(now + Duration::from_secs(2)));
                fail(&mut m, second, b.0, b.1);
                assert_eq!(m.unavailable, !allowed);
                if allowed {
                    assert!(!m.retry_ready(second + Duration::from_millis(4999)));
                    let third = second + Duration::from_secs(5);
                    assert!(m.retry_ready(third));
                    assert_eq!(m.inputs((640, 480), 32_000_000, false), Inputs::Fresh);
                    fail(&mut m, third, 40, slow);
                    assert!(m.unavailable);
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn retry_never_starts_a_device_while_an_old_worker_is_exiting() {
        let now = Instant::now();
        let later = now + Duration::from_secs(30);
        let image = Arc::new(RgbImage::new(640, 480));
        let size = image.dimensions();
        for background in [false, true] {
            let (release, exit) = mpsc::channel();
            let task = std::thread::spawn(move || {
                let _ = exit.recv();
            });
            let mut m = Motion::default();
            m.failed(now, None);
            if background {
                m.upgrade.retiring = Some((now, task));
            } else {
                m.recovery.retiring = Some(task);
            }
            m.observe(b"LPS1", later);
            m.observe(b"LPS1", later);
            m.prepare("", size, Profile::default(), 4_000_000, later);
            assert!(m.worker.is_none());
            assert!(
                m.next(
                    "",
                    &image,
                    Some(size),
                    Profile::default(),
                    32_000_000,
                    later
                )
                .is_none()
            );
            assert!(m.worker.is_none());
            release.send(()).unwrap();
            let task = if background {
                m.upgrade.retiring.take().unwrap().1
            } else {
                m.recovery.retiring.take().unwrap()
            };
            task.join().unwrap();
            assert!(m.retry_ready(later));
        }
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
        m.failed(Instant::now(), None);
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
        state.failed(now, None);
        assert!(state.may_start((1920, 1080)));
        assert!(!state.unavailable && state.retry_after == Some(now + Duration::from_secs(2)));
        state.failed(now + Duration::from_secs(3), None);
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
