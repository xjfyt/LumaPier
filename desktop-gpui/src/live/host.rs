//! Only an accepted live grant owns these workers. The OS input queue never
//! waits behind JPEG encoding. At most one unencoded frame can be pending.
use super::*;
#[cfg(any(windows, target_os = "macos"))]
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

#[cfg(target_os = "macos")]
use super::macos::Host;
#[cfg(windows)]
use super::windows::Host;
#[cfg(windows)]
use crate::second_display::{ScreenLease, Selection};

#[cfg(any(windows, target_os = "macos", test))]
mod encoder;
#[cfg(windows)]
mod pacer;
#[cfg(any(windows, target_os = "macos", test))]
mod rate;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering as Order};

const PENDING: u8 = 0;
const RELAY: u8 = 1;
const DIRECT: u8 = 2;
const TAILNET: u8 = 3;
const MOBILE_PREVIEW: u8 = 4;

#[derive(Default)]
struct Flow {
    #[cfg(windows)]
    pacer: Option<pacer::Pacer>,
    watch: bool,
    avc: std::sync::atomic::AtomicBool,
    refresh: std::sync::atomic::AtomicBool,
    idr: std::sync::atomic::AtomicBool,
    #[cfg(any(windows, target_os = "macos", test))]
    motion: std::sync::atomic::AtomicBool,
    path: AtomicU8,
    ack: AtomicU32,
    #[cfg(any(windows, target_os = "macos", test))]
    regions: bool,
    #[cfg(any(windows, target_os = "macos", test))]
    atlas: bool,
    #[cfg(any(windows, target_os = "macos", test))]
    rate: std::sync::Mutex<rate::Rate>,
    #[cfg(any(windows, target_os = "macos", test))]
    idle_base: std::sync::Mutex<(u32, std::sync::Weak<image::RgbImage>)>,
}

#[cfg(any(windows, target_os = "macos", test))]
impl Flow {
    #[cfg(any(windows, target_os = "macos"))]
    fn wait(&self, delay: Duration) {
        #[cfg(windows)]
        if let Some(pacer) = &self.pacer
            && pacer.wait(delay)
        {
            return;
        }
        std::thread::park_timeout(delay);
    }

    // Keep a short repair interval until the viewer has acknowledged
    // exactly the RGB snapshot still being deduplicated. A stale ACK, a
    // later crop, or a dropped packet must never extend the interval.
    fn repair_due(&self, age: Duration, previous: Option<&Arc<image::RgbImage>>) -> bool {
        if age < Duration::from_secs(4) {
            return false;
        }
        if !self.regions || age >= Duration::from_secs(45) {
            return true;
        }
        let (id, base) = &*self.idle_base.lock().unwrap_or_else(|e| e.into_inner());
        *id == 0
            || self.ack.load(Order::Acquire) != *id
            || previous.is_none_or(|p| !std::ptr::eq(Arc::as_ptr(p), base.as_ptr()))
    }
}

// Blink-sized edits can keep a manual AVC stream alive for hours. Bound
// the work on changing desktops by stopping at the first 8K changed pixels
// (counted conservatively in entire 64-pixel runs, including both edges).
#[cfg(any(windows, target_os = "macos", test))]
fn tiny_change(before: &image::RgbImage, now: &image::RgbImage) -> bool {
    before.dimensions() == now.dimensions()
        && before
            .as_raw()
            .chunks(64 * 3)
            .zip(now.as_raw().chunks(64 * 3))
            .filter(|(a, b)| a != b)
            .nth(128)
            .is_none()
}

pub(super) struct Codecs {
    pub regions: bool,
    pub atlas: bool,
    pub avc: bool,
}

pub(super) struct Grant {
    input: async_channel::Sender<Input>,
    settings: async_channel::Sender<Profile>,
    worker: std::thread::Thread,
    flow: Arc<Flow>,
}

impl Grant {
    fn wake(&self) {
        #[cfg(windows)]
        if let Some(pacer) = &self.flow.pacer
            && pacer.wake()
        {
            return;
        }
        self.worker.unpark();
    }

    pub(super) fn deliver(&self, event: Input) -> bool {
        if self.flow.watch {
            return false;
        }
        let ok = self.input.try_send(event).is_ok();
        self.wake();
        ok
    }

    pub(super) fn configure(&self, profile: Profile) {
        // Concurrent slider changes supersede old requests. A closed grant
        // has no future recipient and must never start another session.
        if self.settings.force_send(profile).is_ok() {
            self.wake();
        }
    }

    pub(super) fn preview(&self) {
        if self
            .flow
            .path
            .compare_exchange(PENDING, MOBILE_PREVIEW, Order::AcqRel, Order::Acquire)
            .is_ok()
        {
            self.wake();
        }
    }

    pub(super) fn path(&self, path: MediaPath) {
        let selected = match path {
            MediaPath::Relay => RELAY,
            MediaPath::Lan => DIRECT,
            MediaPath::Tailnet => TAILNET,
        };
        if self.flow.path.swap(selected, Order::AcqRel) != selected {
            #[cfg(any(windows, target_os = "macos", test))]
            {
                *self.flow.rate.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            }
        }
        self.wake();
    }

    pub(super) fn relay_pressure(&self, pressure: RelayPressure) {
        #[cfg(any(windows, target_os = "macos", test))]
        if self.flow.path.load(Order::Acquire) == RELAY && self.flow.avc.load(Order::Acquire) {
            let mut rate = self.flow.rate.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            match pressure {
                RelayPressure::Estimate {
                    delivered_kbps,
                    offered_kbps,
                } => rate.pressure(delivered_kbps, offered_kbps, now),
                RelayPressure::Backlog => rate.backlog(now),
            }
        }
        #[cfg(not(any(windows, target_os = "macos", test)))]
        let _ = pressure;
    }
    pub(super) fn feedback(
        &self,
        kbps: u32,
        received: u16,
        decoded: u16,
        decode_ms: u16,
        delayed: bool,
    ) {
        #[cfg(any(windows, target_os = "macos", test))]
        if self.flow.path.load(Order::Acquire) != DIRECT {
            let mut rate = self.flow.rate.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            if delayed && self.flow.avc.load(Order::Acquire) {
                rate.defer_video_raise(now);
            }
            rate.feedback(kbps, received, decoded, decode_ms, now);
        }
        #[cfg(not(any(windows, target_os = "macos", test)))]
        let _ = (kbps, received, decoded, decode_ms, delayed);
    }
    pub(super) fn refresh_avc(&self) {
        if self.flow.avc.load(Order::Acquire) {
            self.flow.idr.store(true, Order::Release);
            self.flow.refresh.store(true, Order::Release);
            self.wake();
        }
    }
    pub(super) fn stop_avc(&self) {
        if self.flow.avc.swap(false, Order::AcqRel) {
            self.flow.refresh.store(true, Order::Release);
            self.wake();
        }
    }

    pub(super) fn confirm(&self, id: u32) {
        self.flow.ack.store(id, Order::Release);
        #[cfg(any(windows, target_os = "macos", test))]
        if self.flow.path.load(Order::Acquire) != DIRECT {
            self.flow
                .rate
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .confirm(id, std::time::Instant::now());
        }
    }

    pub(super) fn start(
        sid: String,
        watch: bool,
        link: &Link,
        modern: bool,
        same: bool,
        codecs: Codecs,
        #[cfg(windows)] display: Option<Selection>,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        if display.is_some() && (!watch || !modern) {
            return Err("无线副屏只支持新版只读连接".into());
        }
        let Codecs {
            regions,
            atlas,
            avc,
        } = codecs;
        #[cfg(not(any(windows, target_os = "macos", test)))]
        let _ = (regions, atlas);
        let flow = Arc::new(Flow {
            watch,
            // Older Windows releases do not implement high-resolution timers.
            #[cfg(windows)]
            pacer: pacer::Pacer::new().ok(),
            avc: std::sync::atomic::AtomicBool::new(modern && avc),
            path: AtomicU8::new(if modern && same { PENDING } else { RELAY }),
            #[cfg(any(windows, target_os = "macos", test))]
            regions: modern && regions,
            #[cfg(any(windows, target_os = "macos", test))]
            atlas: modern && regions && atlas,
            ..Default::default()
        });
        let state = flow.clone();
        let (input, rx) = async_channel::bounded(96);
        let (settings, updates) = async_channel::bounded(1);
        let output = link.tx.clone();
        let events = link.events.clone();
        let handle = std::thread::Builder::new()
            .name("shared-desktop".into())
            .spawn(move || {
                if let Err(error) = stream(
                    &sid,
                    rx,
                    output,
                    updates,
                    &state,
                    modern,
                    #[cfg(windows)]
                    display,
                ) {
                    let _ = events.send_blocking(Update::HostFailure(sid, error));
                }
            })
            .map_err(|_| "无法启动屏幕共享")?;
        Ok(Self {
            input,
            settings,
            flow,
            worker: handle.thread().clone(),
        })
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.input.close();
        self.settings.close();
        self.wake();
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn stream(
    _: &str,
    _: async_channel::Receiver<Input>,
    _: async_channel::Sender<Outbound>,
    _: async_channel::Receiver<Profile>,
    _: &Flow,
    _: bool,
) -> Result<(), String> {
    Err("当前系统仅支持发起连接".into())
}

#[cfg(any(windows, target_os = "macos"))]
fn stream(
    sid: &str,
    rx: async_channel::Receiver<Input>,
    out: async_channel::Sender<Outbound>,
    updates: async_channel::Receiver<Profile>,
    flow: &Flow,
    modern: bool,
    #[cfg(windows)] display: Option<Selection>,
) -> Result<(), String> {
    let watch = flow.watch;
    // Give the direct handshake a head start, counting any display setup
    // against the grace period. Only an accepted mobile grant can preview.
    let preview_after = Instant::now() + Duration::from_millis(180);
    let mut profile = encoder::bounded(Profile::default(), modern);
    if rx.is_closed() || out.is_closed() {
        return Ok(());
    }
    #[cfg(windows)]
    let extended = display.is_some();
    #[cfg(target_os = "macos")]
    let extended = false;
    #[cfg(windows)]
    let host = {
        // The grant can end while Windows is bringing a new output online.
        // Keep the lease on the capture thread, including all early returns.
        let cancelled = || rx.is_closed() || out.is_closed();
        let lease = display
            .map(|selection| ScreenLease::acquire(selection, cancelled))
            .transpose();
        if cancelled() {
            return Ok(());
        }
        Host::new(watch, lease?)
    };
    #[cfg(target_os = "macos")]
    let host = Host::new(watch, encoder::ceiling(profile.height, modern), profile.fps)?;
    let retry = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (tx, frames) = async_channel::bounded(1);
        let output = out.clone();
        let input = rx.clone();
        let worker = std::thread::Builder::new()
            .name("desktop-encoder".into())
            .spawn_scoped(scope, move || {
                encoder::run(sid, frames, output, input, retry, flow)
            })
            .map_err(|_| "无法启动桌面编码")?;
        let capture = (move || {
            let mut host = host;
            let mut next = Instant::now();
            let mut last_frame = next;
            let mut last_activity = next;
            let mut last_quality = None;
            let mut previous: Option<Arc<image::RgbImage>> = None;
            let mut path = PENDING;
            let mut adaptive = encoder::Pressure::default();
            while !rx.is_closed() && !out.is_closed() && !tx.is_closed() {
                #[cfg(windows)]
                if extended && crate::second_display::shutting_down() {
                    return Ok(());
                }
                while let Ok(event) = rx.try_recv() {
                    if rx.is_closed() || out.is_closed() {
                        return Ok(());
                    }
                    if !watch {
                        host.input(&event)?;
                        if last_activity.elapsed() > Duration::from_millis(750) {
                            // A cursor or key change wakes an idle display.
                            next = Instant::now();
                        }
                        last_activity = Instant::now();
                    }
                }
                if let Ok(new) = updates.try_recv() {
                    profile = encoder::bounded(new, modern);
                    if path != MOBILE_PREVIEW {
                        previous = None;
                        adaptive = Default::default();
                        next = Instant::now();
                        last_activity = next;
                    }
                }
                let now = Instant::now();
                let selected = flow.path.load(Order::Acquire);
                if selected == PENDING {
                    // Keep the signalling socket free for candidate exchange.
                    // The route wakes us on success, timeout, or peer fallback.
                    flow.wait(Duration::from_millis(50));
                    continue;
                }
                if path != selected {
                    path = selected;
                    previous = None;
                    next = if path == MOBILE_PREVIEW {
                        now.max(preview_after)
                    } else {
                        now
                    };
                    adaptive = Default::default();
                }
                if now < next {
                    flow.wait(next - now);
                    continue;
                }

                // Avoid producing another full frame when the network is
                // already carrying a backlog. Input is still serviced above.
                let profile = if path == MOBILE_PREVIEW {
                    Profile {
                        height: 540,
                        fps: 2,
                        quality: profile.quality.min(55),
                        ..profile
                    }
                } else if extended {
                    encoder::for_mobile_display(profile, path == DIRECT)
                } else {
                    encoder::for_path(profile, path == DIRECT)
                };
                let blocked = !out.is_empty();
                let effective = adaptive.tick(profile, blocked, now);
                let period = Duration::from_secs_f64(1.0 / f64::from(effective.fps));
                // Carry small wake-up delays into the next deadline. Never
                // chase missed ticks with a burst after a slow capture.
                next = (next + period).max(now + period / 2);
                if blocked {
                    continue;
                }
                let (delay, quality, refresh) = flow
                    .rate
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .plan(profile, now, path == DIRECT);
                if !delay.is_zero() {
                    next = now + delay;
                    continue;
                }
                let size = encoder::ceiling(effective.height, modern);
                // Bypass deduplication after settings changes, queue drops,
                // or the periodic repair interval. Keep the request pending
                // while ScreenCaptureKit drains old-sized samples.
                let repair = flow.repair_due(last_frame.elapsed(), previous.as_ref());
                if flow.refresh.swap(false, Order::Acquire)
                    || retry.swap(false, Ordering::Acquire)
                    || refresh
                    || (repair && !cfg!(windows))
                    || last_quality != Some(effective.quality)
                {
                    previous = None;
                }
                // A long gap can be a paced key frame. Hold the previous RGB
                // snapshot only after a pause so Windows can otherwise reuse
                // its allocation. Verify any changes before leaving motion.
                let paused = previous
                    .as_ref()
                    .filter(|_| {
                        flow.motion.load(Order::Acquire)
                            && now.saturating_duration_since(last_frame)
                                >= Duration::from_millis(400)
                    })
                    .cloned();
                #[cfg(windows)]
                let sampled = host.frame(size, repair, previous.as_mut())?;
                #[cfg(target_os = "macos")]
                let sampled = host.frame(size, effective.fps, previous.as_deref())?;
                let (frame, still) = match sampled {
                    Some(rgb) => {
                        let sparse = paused.as_deref().is_some_and(|old| tiny_change(old, &rgb));
                        (Arc::new(rgb), sparse)
                    }
                    // A forced Windows sample verified equal pixels. Repair
                    // the viewer without invalidating the DXGI background.
                    #[cfg(windows)]
                    None if repair => {
                        let Some(snapshot) = previous.clone() else {
                            continue;
                        };
                        (snapshot, false)
                    }
                    None if flow.motion.load(Order::Acquire)
                        && last_frame.elapsed() >= Duration::from_millis(650) =>
                    {
                        let Some(snapshot) = previous.clone() else {
                            continue;
                        };
                        (snapshot, true)
                    }
                    None => {
                        if previous.is_some()
                            && last_activity.elapsed() > Duration::from_millis(750)
                        {
                            next = next.max(now + Duration::from_millis(75));
                        }
                        continue;
                    }
                };
                last_activity = now;
                last_quality = Some(effective.quality);
                let source = if modern { host.source_size() } else { None };
                if !adaptive.submit(
                    &tx,
                    (
                        frame.clone(),
                        if still {
                            profile.quality
                        } else {
                            quality.min(effective.quality)
                        },
                        source,
                        profile,
                        if path == MOBILE_PREVIEW {
                            encoder::FrameKind::Preview
                        } else if still {
                            encoder::FrameKind::Still
                        } else {
                            encoder::FrameKind::Live
                        },
                    ),
                ) {
                    break;
                }
                previous = Some(frame);
                last_frame = now;
            }
            Ok(())
        })();
        // The input state and producer are already dropped. Never hold a
        // remote key or a platform capture handle while joining the encoder.
        let result = worker.join().map_err(|_| "桌面编码意外终止")?;
        capture.and(result)
    })
}

#[test]
fn read_only_grant_rejects_input_before_queueing() {
    let (input, pending) = async_channel::bounded(2);
    let (settings, _) = async_channel::bounded(1);
    let grant = Grant {
        input,
        settings,
        worker: std::thread::current(),
        flow: Arc::new(Flow {
            watch: true,
            ..Default::default()
        }),
    };
    assert!(!grant.deliver(Input::Move { x: 1, y: 1 }));
    #[cfg(windows)]
    assert!(!grant.deliver(Input::Text { text: "试".into() }));
    assert!(pending.is_empty());
}

#[test]
fn a_caret_can_end_motion_but_a_delayed_full_frame_cannot() {
    let before = image::RgbImage::new(640, 480);
    let mut after = before.clone();
    for y in 100..140 {
        after.put_pixel(63, y, image::Rgb([255; 3]));
        after.put_pixel(64, y, image::Rgb([255; 3]));
    }
    assert!(tiny_change(&before, &after));
    assert!(!tiny_change(&before, &image::RgbImage::new(480, 640)));
    after.fill(200);
    assert!(!tiny_change(&before, &after));
}
