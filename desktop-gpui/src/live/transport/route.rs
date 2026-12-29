//! WSS always owns the grant. Only an active, accepted same-account pair
//! may switch its media and input to the ephemeral, authenticated LAN path.
#[cfg(windows)]
mod backlog;
#[cfg(windows)]
mod burst;
mod mobile_lan;
mod recovery;
mod transit;
use super::*;
use crate::live::lan::{self, Notice};
use recovery::{Action, Chain, Recovery};
#[cfg(windows)]
use std::sync::atomic::AtomicU8;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tokio::sync::{mpsc, oneshot};

type Reply = Result<Option<Message>, String>;

const VIDEO_QUEUE: usize = 4;
const RTT_TTL: Duration = Duration::from_secs(4);
const LEGACY_PROTOCOL: &str = "未协商桌面协议 v2，请检查两端和站点版本";
const CROSS_ACCOUNT: &str = "跨账号协助通过服务器中转";
const DIRECT_INTERRUPTED: &str = "直连已中断，已切换至中转";
const RELAY_BEFORE_OFFER: &str = "对端请求中转，未收到直连地址";
const RELAY_AFTER_OFFER: &str = "已收到直连地址，对端请求中转";
const NEGOTIATION_ABORTED: &str = "直连协商未完成，已切换至中转";
const MOBILE_RELAY: &str = "对端未启用手机直连";

impl Stats {
    // Only local, fixed messages may be copied into shareable diagnostics.
    pub(in crate::live) fn safe_relay_reason(&self) -> Option<&'static str> {
        if self.path != MediaPath::Relay || self.negotiating {
            return None;
        }
        const KNOWN: &[&str] = &[
            LEGACY_PROTOCOL,
            CROSS_ACCOUNT,
            DIRECT_INTERRUPTED,
            RELAY_BEFORE_OFFER,
            RELAY_AFTER_OFFER,
            NEGOTIATION_ABORTED,
            MOBILE_RELAY,
            lan::UNAVAILABLE,
            lan::NO_ADAPTER,
            lan::NO_MATCH,
            lan::NO_OFFER,
            lan::TIMEOUT,
            lan::CLOSED,
        ];
        Some(
            self.relay_reason
                .filter(|s| KNOWN.contains(s))
                .unwrap_or("原因未知"),
        )
    }
}

fn is_avc(packet: &[u8]) -> bool {
    packet.get(36..40) == Some(b"LPH1")
}

// Only independent images may replace a queued picture. For a full AVC
// queue keep the valid prefix, reject the new picture, then request repair.
// Returning false also covers a JPEG displacing an AVC dependency.
fn queue_picture<T: AsRef<[u8]>>(
    tx: &async_channel::Sender<T>,
    packet: T,
) -> Result<bool, &'static str> {
    if is_avc(packet.as_ref()) {
        match tx.try_send(packet) {
            Ok(()) => Ok(true),
            Err(async_channel::TrySendError::Full(_)) => Ok(false),
            Err(async_channel::TrySendError::Closed(_)) => Err(LOST),
        }
    } else {
        let evicted = tx.force_send(packet).map_err(|_| LOST)?;
        Ok(!evicted.is_some_and(|p| is_avc(p.as_ref())))
    }
}

enum Peer {
    Desktop(oneshot::Sender<(String, Vec<String>)>),
    Mobile {
        nonce: Option<String>,
        connected: oneshot::Sender<()>,
    },
}

struct Direct {
    task: tokio::task::JoinHandle<()>,
    peer: Option<Peer>,
    events: mpsc::Receiver<Notice>,
    send: async_channel::Sender<Vec<u8>>,
    pending_input: Option<(Instant, Vec<u8>)>,
    active: bool,
    previous: (u64, u64),
}

impl Direct {
    fn queue(
        viewer: bool,
        avc: bool,
    ) -> (
        async_channel::Sender<Vec<u8>>,
        async_channel::Receiver<Vec<u8>>,
    ) {
        // A few ordered slots cover a short burst of dependent frames.
        async_channel::bounded(if viewer {
            64
        } else if avc {
            VIDEO_QUEUE
        } else {
            1
        })
    }

    fn start(viewer: bool, tailnet: bool, avc: bool) -> Self {
        let (notices, events) = mpsc::channel(16);
        let (peer, params) = oneshot::channel();
        let (send, outbound) = Self::queue(viewer, avc);
        let task = tokio::spawn(async move {
            // The notice channel closes on failure. WSS stays connected.
            let _ = lan::run(viewer, tailnet, notices, params, outbound).await;
        });
        Self {
            task,
            peer: Some(Peer::Desktop(peer)),
            events,
            send,
            pending_input: None,
            active: false,
            previous: (0, 0),
        }
    }

    async fn next(&mut self) -> Option<Notice> {
        let Some((deadline, packet)) = &self.pending_input else {
            return self.events.recv().await;
        };
        // Retain the pending key/button across select cancellations. Continue
        // polling both sockets, with a fixed deadline even under heavy traffic.
        tokio::select! {
            notice = self.events.recv() => notice,
            sent = tokio::time::timeout_at(*deadline, self.send.send(packet.clone())) => {
                sent.ok()?.ok()?;
                Some(Notice::InputQueued)
            }
        }
    }
}
impl Drop for Direct {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Picture {
    bytes: Vec<u8>,
    replacement: bool,
}
impl AsRef<[u8]> for Picture {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

// A replacement IDR starts an independent chain. Leaving stale pictures
// ahead of it can fill the queue again before the decoder finishes that IDR.
// Only the route sends pictures. Its temporary receiver must not keep a
// failed worker's channel open, or interfere with a frame already decoding.
fn queue_decode(
    frames: &async_channel::Sender<Picture>,
    pending: &async_channel::WeakReceiver<Picture>,
    picture: Picture,
    extended: bool,
) -> Result<bool, &'static str> {
    if picture.replacement {
        let queue = pending.upgrade().ok_or(LOST)?;
        while queue.try_recv().is_ok() {}
    } else if !extended && frames.len() >= VIDEO_QUEUE && frames.capacity() > Some(VIDEO_QUEUE) {
        // The extra slots are for a train of small, ordered P pictures only.
        // Independent frames still replace queued work at the normal limit.
        if is_avc(&picture.bytes) {
            return if frames.is_closed() {
                Err(LOST)
            } else {
                Ok(false)
            };
        }
        let queue = pending.upgrade().ok_or(LOST)?;
        let mut intact = true;
        while queue.len() >= VIDEO_QUEUE {
            let Ok(old) = queue.try_recv() else { break };
            intact &= !is_avc(&old.bytes);
        }
        drop(queue);
        return queue_picture(frames, picture).map(|accepted| intact && accepted);
    }
    queue_picture(frames, picture)
}

// Keep native codecs on a single worker for their entire lifetime. Neither
// decoding nor the UI backlog may suspend the socket or delay revocation.
struct Decoder {
    frames: async_channel::Sender<Picture>,
    pending: async_channel::WeakReceiver<Picture>,
    micros: Arc<AtomicU32>,
    #[cfg(windows)]
    output: Arc<AtomicU8>,
    decoded: Arc<AtomicU32>,
    failed: Arc<AtomicBool>,
    wake: Arc<tokio::sync::Notify>,
    ack: Arc<AtomicU32>,
    latest: Arc<Latest>,
}
impl Decoder {
    fn start(
        sid: String,
        sink: Events,
        regions: bool,
        atlas: bool,
        avc: bool,
        chain: Option<Chain>,
    ) -> Self {
        let capacity = if avc { VIDEO_QUEUE } else { 1 };
        #[cfg(windows)]
        let capacity = if chain.is_some() {
            burst::CAPACITY
        } else {
            capacity
        };
        let (frames, rx) = async_channel::bounded::<Picture>(capacity);
        let queued = rx.downgrade();
        let micros = Arc::new(AtomicU32::new(0));
        let decoded = Arc::new(AtomicU32::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let cost = micros.clone();
        #[cfg(windows)]
        let output = Arc::new(AtomicU8::new(VideoDecoder::Unknown as u8));
        #[cfg(windows)]
        let path = output.clone();
        let count = decoded.clone();
        let stop = failed.clone();
        let wake = Arc::new(tokio::sync::Notify::new());
        let notify = wake.clone();
        let latest = sink.latest.clone();
        let ack = Arc::new(AtomicU32::new(0));
        let pending = ack.clone();
        tokio::task::spawn_blocking(move || {
            let mut decoder = super::regions::Decoder::default();
            #[cfg(all(windows, target_arch = "x86_64"))]
            let mut filter = fit::Filter::default();
            #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
            let mut video = crate::live::avc::Decoder::default();
            #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
            let mut decoded_p = false;
            #[cfg(windows)]
            let mut pressure = backlog::Pressure::default();
            let mut carry = None;
            while let Some(mut packet) = carry.take().or_else(|| rx.recv_blocking().ok()) {
                // JPEGs can be coalesced. Never skip a predictive frame, even
                // when switching from one encoding to the other mid-burst.
                while !is_avc(&packet.bytes) {
                    let Ok(newer) = rx.try_recv() else { break };
                    packet = newer;
                }
                if rx.is_closed() || sink.control.is_closed() {
                    break;
                }
                // A decoder stalled on an earlier picture has resumed. Even
                // the last packet of an idle desktop must wake the route.
                if chain.as_ref().is_some_and(Chain::draining) {
                    notify.notify_one();
                }
                let start = Instant::now();
                let mut decoded_in_batch = 0u32;
                let mut record_decode = || {
                    decoded_in_batch += 1;
                    // Feedback describes one picture. GPU batches share
                    // their final readback and color conversion.
                    let per_picture = start.elapsed() / decoded_in_batch;
                    cost.store(
                        per_picture.as_micros().min(u32::MAX as u128) as u32,
                        Ordering::Relaxed,
                    );
                    #[cfg(feature = "office-observer")]
                    crate::live::office::decoded();
                    count.fetch_add(1, Ordering::Release);
                };
                let Picture {
                    bytes: packet,
                    replacement,
                } = packet;
                let predictive = is_avc(&packet);
                let frame = if predictive {
                    if !avc || stop.load(Ordering::Acquire) {
                        continue;
                    }
                    // A prepared standby implies a known broken chain.
                    // Don't let an obsolete prefix block its replacement.
                    #[cfg(windows)]
                    if !replacement
                        && pressure.waiting_for_repair()
                        && packet.len() > 53
                        && matches!(packet[44], 0 | 1)
                    {
                        continue;
                    }
                    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
                    let result = {
                        if let Some(ref state) = chain
                            && video.missing_reference(&packet[36..])
                        {
                            state.gap(decoded_p);
                            notify.notify_one();
                            continue;
                        }
                        #[cfg(windows)]
                        {
                            if replacement {
                                pressure.repair(&mut video, &packet[36..])
                            } else if packet.get(44) == Some(&1) {
                                pressure.natural(&mut video, &packet[36..], &rx, chain.as_ref())
                            } else if !rx.is_empty() && chain.as_ref().is_some_and(Chain::healthy) {
                                let batch = backlog::read(
                                    &mut video,
                                    &packet[36..],
                                    &rx,
                                    &mut carry,
                                    || {
                                        !stop.load(Ordering::Acquire)
                                            && !rx.is_closed()
                                            && !sink.control.is_closed()
                                            && chain.as_ref().is_some_and(Chain::healthy)
                                    },
                                    &mut record_decode,
                                );
                                // A failure after a valid sample still
                                // publishes that picture before fallback.
                                if batch.failed && batch.picture.is_some() {
                                    stop.store(true, Ordering::Release);
                                    notify.notify_one();
                                }
                                batch.picture
                            } else {
                                video.decode(&packet[36..])
                            }
                        }
                        #[cfg(not(windows))]
                        {
                            video.decode(&packet[36..])
                        }
                    };
                    #[cfg(not(any(windows, all(target_os = "macos", feature = "macos-avc"))))]
                    let result = None;
                    if result.is_none() {
                        stop.store(true, Ordering::Release);
                        notify.notify_one();
                    } else if replacement && let Some(ref state) = chain {
                        state.repaired();
                    }
                    // Every successful key, including a replacement whose
                    // sequence is not 1, resets proof of dependent progress.
                    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
                    if result.is_some() {
                        decoded_p = packet.get(44) == Some(&0);
                    }
                    result
                } else {
                    match decoder.decode(&packet[36..], regions, atlas) {
                        Ok(frame) => frame,
                        Err(_) => {
                            if !rx.is_closed() {
                                let _ = sink.try_send(Update::HostFailure(
                                    sid.clone(),
                                    "无法解码远程画面".into(),
                                ));
                            }
                            break;
                        }
                    }
                };
                let Some((image, source, ack)) = frame else {
                    continue;
                };
                // Only a successfully decoded IDR establishes the output
                // path. Negotiating AVC alone says nothing about DXVA.
                #[cfg(windows)]
                if predictive && packet.get(44) == Some(&1) {
                    let mode = if video.readback_us().is_some() {
                        VideoDecoder::D3d11
                    } else {
                        VideoDecoder::SystemMemory
                    };
                    path.store(mode as u8, Ordering::Release);
                }
                record_decode();
                #[cfg(windows)]
                if predictive && decoded_in_batch == 1 && packet.get(44) == Some(&0) {
                    pressure.observe(Instant::now(), rx.len(), start.elapsed(), || {
                        video.readback_us()
                    });
                }
                #[cfg(all(windows, target_arch = "x86_64"))]
                let update = match filter.streaming(&image, &sink.latest.viewport, rx.len()) {
                    Some(small) => Update::Fitted(sid.clone(), image, small, source),
                    None => Update::Image(sid.clone(), image, source),
                };
                #[cfg(not(all(windows, target_arch = "x86_64")))]
                let update = Update::Image(sid.clone(), image, source);
                let old = {
                    let mut frame = sink.latest.frame.lock().unwrap_or_else(|e| e.into_inner());
                    // Drop closes rx before clearing this same slot, so a late
                    // decode from a previous grant cannot replace a new image.
                    if rx.is_closed() || sink.control.is_closed() {
                        break;
                    }
                    frame.replace(update)
                };
                if let Some(id) = ack {
                    // The decoder now owns this numbered reference even if the
                    // UI immediately skips it. ACK only the newest valid base.
                    pending.store(id, Ordering::Release);
                    notify.notify_one();
                }
                sink.latest.ready.notify_one();
                drop(old);
                #[cfg(windows)]
                if !stop.load(Ordering::Acquire) && predictive {
                    pressure.prepare(&video, &rx, chain.as_ref());
                } else {
                    let stopped = stop.load(Ordering::Acquire);
                    pressure.release(stopped);
                    if !stopped
                        && packet[36..].starts_with(&[0xff, 0xd8])
                        && rx.is_empty()
                        && !rx.is_closed()
                        && chain.as_ref().is_some_and(Chain::healthy)
                    {
                        pressure.still(Instant::now());
                    }
                }
            }
        });
        Self {
            frames,
            pending: queued,
            micros,
            #[cfg(windows)]
            output,
            decoded,
            failed,
            wake,
            ack,
            latest,
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.frames.close();
        self.latest.take();
        // The route publishes samples only for its current viewer. Retire
        // that sample with its picture before a new grant can start.
        self.latest.take_stats();
    }
}

#[derive(Default)]
struct Extensions {
    mobile: MobileGrant,
    avc: bool,
    avc_recovery: bool,
    regions: bool,
    atlas: bool,
    tailnet: bool,
    feedback: bool,
}

struct Active {
    mobile: MobileGrant,
    avc: bool,
    recovery: Option<Recovery>,
    feedback: bool,
    sid: String,
    modern: bool,
    decoder: Option<Decoder>,
    #[cfg(windows)]
    burst: burst::Burst,
    direct: Option<Direct>,
    input_epoch: u64,
    start: Instant,
    sample: Instant,
    bytes: u64,
    frames: u32,
    regions: u32,
    stats: Stats,
    // Keep a short history: a slow echo can arrive after the next probe.
    probes: std::collections::VecDeque<(u32, Instant)>,
    samples: transit::Probes,
    transit: transit::Transit,
    next_probe: u32,
    last_rtt: Option<Instant>,
}

impl Active {
    fn new(
        sid: &str,
        viewer: bool,
        modern: bool,
        same: bool,
        ext: Extensions,
        sink: &Events,
    ) -> Self {
        let avc = modern && ext.avc;
        let recovery = (avc && ext.avc_recovery).then(Recovery::default);
        let direct = if !modern || !same {
            None
        } else if ext.mobile.mobile {
            ext.mobile.mobile_lan.then(|| mobile_lan::start(viewer))
        } else {
            Some(Direct::start(viewer, ext.tailnet, avc))
        };
        let stats = Stats {
            negotiating: direct.is_some(),
            // A legacy "started" omits the account relationship entirely.
            relay_reason: match (modern, same) {
                (false, _) => Some(LEGACY_PROTOCOL),
                (true, false) => Some(CROSS_ACCOUNT),
                (true, true) if direct.is_none() => Some(MOBILE_RELAY),
                (true, true) => None,
            },
            ..Stats::default()
        };
        Self {
            sid: sid.into(),
            mobile: ext.mobile,
            avc,
            feedback: modern && ext.feedback,
            modern,
            direct,
            input_epoch: 0,
            #[cfg(windows)]
            burst: burst::Burst::default(),
            stats,
            decoder: viewer.then(|| {
                Decoder::start(
                    sid.into(),
                    sink.clone(),
                    ext.regions && modern,
                    ext.atlas && ext.regions && modern,
                    avc,
                    recovery.as_ref().map(|r| r.chain.clone()),
                )
            }),
            recovery,
            start: Instant::now(),
            sample: Instant::now(),
            bytes: 0,
            frames: 0,
            regions: 0,
            probes: Default::default(),
            samples: Default::default(),
            transit: Default::default(),
            next_probe: 0,
            last_rtt: None,
        }
    }
    fn accepts_input(&self) -> bool {
        !self.mobile.mobile
            || (self.mobile.control && !self.mobile.display && !self.stats.negotiating)
    }
    fn video(&mut self, data: Vec<u8>) -> Reply {
        if let Some(ref d) = self.decoder
            && data.len() > 36
            && data[..36] == *self.sid.as_bytes()
            && (!self.mobile.mobile || data[36..].starts_with(&[0xff, 0xd8]))
        {
            let predictive = is_avc(&data);
            if predictive && !self.avc {
                return Ok(None);
            }
            let sample = self
                .sample_relay()
                .then(|| self.samples.prepare(&data))
                .flatten();
            #[cfg(feature = "office-observer")]
            crate::live::office::received(data.len(), self.stats.path);
            self.stats.received_any = true;
            self.stats.avc = predictive;
            self.bytes += data.len() as u64;
            self.frames += 1;
            if data[36..].starts_with(b"LPR1")
                || data[36..].starts_with(b"LPA1")
                || data[36..].starts_with(b"LPS1")
            {
                self.regions += 1;
            }
            if !predictive || !d.failed.load(Ordering::Acquire) {
                let admit = self
                    .recovery
                    .as_ref()
                    .map_or(Some(false), |r| r.admit(&data));
                // Only discarded dependent pictures on a congested relay
                // provide evidence that the in-flight prefix is draining.
                if admit.is_none()
                    && self.stats.path == MediaPath::Relay
                    && let Some(r) = &mut self.recovery
                {
                    let now = Instant::now();
                    let measured = self
                        .last_rtt
                        .filter(|at| now.saturating_duration_since(*at) < RTT_TTL)
                        .and(self.stats.rtt_ms)
                        .map_or(Duration::ZERO, |ms| Duration::from_millis(u64::from(ms)));
                    // An echo can fall out of the four-probe history before
                    // delivery. Its successors are still waiting in the FIFO.
                    let pending = self.probes.front().map_or(Duration::ZERO, |(_, sent)| {
                        now.saturating_duration_since(*sent)
                    });
                    r.relay_progress(now, measured.max(pending));
                }
                #[cfg(windows)]
                let extended = if self.sample_relay()
                    && admit == Some(false)
                    && self.recovery.as_ref().is_some_and(|r| r.chain.healthy())
                {
                    let decoded = d.decoded.load(Ordering::Acquire);
                    self.burst.allow(
                        Instant::now(),
                        &data,
                        d.frames.len(),
                        d.micros.load(Ordering::Relaxed),
                        decoded,
                    )
                } else {
                    self.burst = burst::Burst::default();
                    false
                };
                #[cfg(not(windows))]
                let extended = false;
                if let Some(replacement) = admit
                    && !queue_decode(
                        &d.frames,
                        &d.pending,
                        Picture {
                            bytes: data,
                            replacement,
                        },
                        extended,
                    )?
                {
                    if let Some(r) = &mut self.recovery {
                        r.decoder_overflow(Instant::now(), !predictive);
                    } else {
                        d.failed.store(true, Ordering::Release);
                    }
                }
            }
            if let Some(priority) = self.repair() {
                return Ok(Some(priority));
            }
            if let Some(seq) = sample.and_then(|seq| self.samples.send(seq, Instant::now())) {
                return Ok(Some(Message::text(
                    json!({"type":"probe","sid":self.sid,"seq":seq}).to_string(),
                )));
            }
        }
        Ok(None)
    }
    fn sample_relay(&self) -> bool {
        self.feedback && self.avc && !self.stats.negotiating && self.stats.path == MediaPath::Relay
    }
    // Also checked at each tick to enforce the deadline on a silent stream.
    fn repair(&mut self) -> Option<Message> {
        if !self.avc {
            return None;
        }
        let decoder = self.decoder.as_ref()?;
        let action = if decoder.failed.load(Ordering::Acquire) {
            Action::Stop
        } else {
            self.recovery
                .as_mut()?
                .poll_decoder(Instant::now(), decoder.frames.len() >= VIDEO_QUEUE)?
        };
        let kind = match action {
            Action::Request => "avc_refresh",
            Action::Stop => {
                // Skip the obsolete video prefix so the repair JPEG isn't
                // delayed by additional native decoder calls.
                decoder.failed.store(true, Ordering::Release);
                self.avc = false;
                self.stats.video_decoder = VideoDecoder::Stopped;
                "avc_stop"
            }
        };
        Some(Message::text(
            json!({"type":kind,"sid":self.sid}).to_string(),
        ))
    }

    fn decoder_reply(&mut self) -> Option<Message> {
        if let Some(message) = self.repair() {
            if let Some(d) = &self.decoder
                && d.ack.load(Ordering::Acquire) != 0
            {
                d.wake.notify_one();
            }
            return Some(message);
        }
        let base = self.decoder.as_ref()?.ack.swap(0, Ordering::AcqRel);
        (base != 0).then(|| {
            Message::text(json!({"type":"frame_ack","sid":self.sid,"base":base}).to_string())
        })
    }
    fn host_repair(&mut self, sink: &Events) -> Reply {
        if self.avc
            && self.decoder.is_none()
            && let Some(action) = self.recovery.as_mut().and_then(|r| r.poll(Instant::now()))
        {
            let sid = self.sid.clone();
            return forward(
                sink,
                match action {
                    Action::Request => Signal::AvcRefresh { sid },
                    Action::Stop => {
                        self.avc = false;
                        Signal::AvcStop { sid }
                    }
                },
            );
        }
        Ok(None)
    }
    fn reset_sample(&mut self) {
        #[cfg(windows)]
        {
            self.burst = burst::Burst::default();
        }
        self.probes.clear();
        self.samples = Default::default();
        self.transit = Default::default();
        self.last_rtt = None;
        self.stats.rtt_ms = None;
        self.bytes = 0;
        self.frames = 0;
        self.regions = 0;
        self.sample = Instant::now();
        self.stats.region_pct = None;
        self.stats.received_fps = 0.;
        self.stats.fps = 0.;
        self.stats.kbps = 0.;
        self.stats.decode_ms = 0.;
        if let Some(d) = &self.decoder {
            d.decoded.store(0, Ordering::Relaxed);
            d.micros.store(0, Ordering::Relaxed);
        }
    }
    fn announce_path(&mut self, sink: &Events) -> Result<(), &'static str> {
        if self.decoder.is_some() {
            // While the direct writer was blocked, gestures may have queued
            // upstream of the route. Invalidate them before switching writers.
            self.input_epoch = self.input_epoch.wrapping_add(1);
            sink.try_send(Update::InputReset(self.sid.clone(), self.input_epoch))
        } else {
            sink.try_send(Update::Path(self.sid.clone(), self.stats.path))
        }
    }
    fn fallback(&mut self, sink: &Events, notify: bool) -> Reply {
        let Some(conn) = self.direct.take() else {
            return Ok(None);
        };
        self.reset_sample();
        self.stats.path = MediaPath::Relay;
        self.stats.negotiating = false;
        self.stats.loss = None;
        if conn.active && self.mobile.mobile && self.decoder.is_some() {
            // Retire queued LAN pictures, including any in-flight decode,
            // before accepting the first full JPEG from the relay.
            self.decoder = None;
            self.decoder = Some(Decoder::start(
                self.sid.clone(),
                sink.clone(),
                false,
                false,
                false,
                None,
            ));
        }
        if conn.active && self.decoder.is_none() && self.accepts_input() {
            forward(
                sink,
                Signal::Input {
                    sid: self.sid.clone(),
                    event: Input::Release,
                },
            )?;
        }
        if self.decoder.is_none() || conn.active || self.mobile.mobile {
            self.announce_path(sink)?;
        }
        // A peer's relay message has no error detail. The one-shot sender
        // is consumed only when we receive its candidates for this grant.
        if self.stats.relay_reason.is_none() {
            self.stats.relay_reason = Some(if conn.active {
                DIRECT_INTERRUPTED
            } else if !notify && conn.peer.is_some() {
                RELAY_BEFORE_OFFER
            } else if !notify {
                RELAY_AFTER_OFFER
            } else {
                NEGOTIATION_ABORTED
            });
        }
        if self.decoder.is_some() {
            let _ = sink.try_send(Update::Stats(self.sid.clone(), self.stats));
        }
        if notify {
            return Ok(Some(Message::text(
                json!({"type":"relay","sid":self.sid}).to_string(),
            )));
        }
        Ok(None)
    }
    fn tick(&mut self, sink: &Events, replies: &mut std::collections::VecDeque<Message>) -> Reply {
        self.host_repair(sink)?;
        if let Some(request) = self.repair() {
            replies.push_back(request);
        }
        let Some(d) = &self.decoder else {
            return Ok(None);
        };
        let dt = self.sample.elapsed().as_secs_f32().max(0.01);
        self.stats.elapsed = self.start.elapsed().as_secs();
        self.stats.kbps = self.bytes as f32 * 0.008 / dt;
        let decoded = d.decoded.swap(0, Ordering::Relaxed);
        #[cfg(windows)]
        self.burst.sample(decoded);
        #[cfg(windows)]
        if self.avc {
            self.stats.video_decoder = match d.output.load(Ordering::Acquire) {
                n if n == VideoDecoder::D3d11 as u8 => VideoDecoder::D3d11,
                n if n == VideoDecoder::SystemMemory as u8 => VideoDecoder::SystemMemory,
                _ => VideoDecoder::Unknown,
            };
        }
        self.stats.received_fps = self.frames as f32 / dt;
        self.stats.fps = decoded as f32 / dt;
        self.stats.decode_ms = if decoded == 0 {
            0.
        } else {
            d.micros.load(Ordering::Relaxed) as f32 / 1000.
        };
        if self.last_rtt.is_some_and(|at| at.elapsed() >= RTT_TTL) {
            self.last_rtt = None;
            self.stats.rtt_ms = None;
            self.stats.loss = None;
        }
        // Feedback is optional, sampled once per second, and travels on the
        // account socket. Never crowd out user input or the RTT probe.
        if self.feedback
            && !self.stats.negotiating
            && self.stats.path != MediaPath::Lan
            && (0.5..=2.).contains(&dt)
            && replies.is_empty()
        {
            replies.push_back(Message::text(
                json!({
                    "type":"feedback","sid":self.sid,
                    "kbps":(self.stats.kbps.round() as u32).min(1_000_000),
                    "received":self.frames.min(240),"decoded":decoded.min(240),
                    "decode_ms":(self.stats.decode_ms.round() as u32).min(5000)
                })
                .to_string(),
            ));
        }
        if self.frames > 0 {
            self.stats.region_pct = (!self.stats.avc)
                .then_some((u64::from(self.regions) * 100 / u64::from(self.frames)) as u8);
            self.frames = 0;
            self.regions = 0;
        } else {
            self.stats.region_pct = None;
        }
        self.bytes = 0;
        self.sample = Instant::now();
        let _ = sink.try_send(Update::Stats(self.sid.clone(), self.stats));
        if self.modern && self.stats.path == MediaPath::Relay {
            self.next_probe = (self.next_probe.wrapping_add(1) & 0x7fff_ffff).max(1);
            let seq = self.next_probe;
            if self.probes.len() == 4 {
                self.probes.pop_front();
            }
            self.probes.push_back((seq, Instant::now()));
            return Ok(Some(Message::text(
                json!({"type":"probe","sid":self.sid,"seq":seq}).to_string(),
            )));
        }
        Ok(None)
    }
}

fn forward(sink: &Events, msg: Signal) -> Reply {
    sink.try_send(Update::Message(msg))?;
    Ok(None)
}

struct Offer {
    sid: String,
    same: bool,
    watch: bool,
    mobile: MobileGrant,
}

pub(super) struct Route<'a> {
    local: &'a str,
    sink: &'a Events,
    ready: bool,
    last: Instant,
    requested_watch: Option<bool>,
    waiting: Option<String>,
    offered: Option<Offer>,
    accepted: bool,
    active: Option<Active>,
}

impl<'a> Route<'a> {
    pub(super) fn new(local: &'a str, sink: &'a Events) -> Self {
        Self {
            local,
            sink,
            ready: false,
            last: Instant::now(),
            requested_watch: None,
            waiting: None,
            offered: None,
            accepted: false,
            active: None,
        }
    }

    pub(super) fn can_send(&self) -> bool {
        self.active
            .as_ref()
            .and_then(|a| a.direct.as_ref())
            .is_none_or(|d| d.pending_input.is_none())
    }
    pub(super) fn negotiating_mobile_host(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.mobile.mobile_lan && a.stats.negotiating && a.decoder.is_none())
    }
    // A gap may be detected only after the last packet has left the socket.
    // Wake the pump even on an otherwise idle connection.
    pub(super) async fn next_media(&mut self) -> Reply {
        let Some((wake, retry)) = self.active.as_ref().and_then(|a| {
            let d = a.decoder.as_ref()?;
            let retry = if a.avc && d.frames.len() < VIDEO_QUEUE {
                a.recovery.as_ref().and_then(Recovery::retry_at)
            } else {
                None
            };
            Some((d.wake.clone(), retry))
        }) else {
            let event = self.next_lan().await;
            return self.on_lan(event);
        };
        // The screen can stop changing while a second refresh is cooling
        // down. An absolute deadline survives unrelated socket activity.
        let decoder_event = async {
            if let Some(deadline) = retry {
                let _ = tokio::time::timeout_at(deadline, wake.notified()).await;
            } else {
                wake.notified().await;
            }
        };
        tokio::select! {
            _ = decoder_event => Ok(self.active.as_mut().and_then(Active::decoder_reply)),
            event = self.next_lan() => self.on_lan(event),
        }
    }
    pub(super) async fn next_lan(&mut self) -> Option<Notice> {
        match self.active.as_mut().and_then(|a| a.direct.as_mut()) {
            Some(lan) => lan.next().await,
            None => std::future::pending().await,
        }
    }
    pub(super) fn on_lan(&mut self, event: Option<Notice>) -> Reply {
        let Some(a) = self.active.as_mut() else {
            return Ok(None);
        };
        let Some(d) = a.direct.as_mut() else {
            return Ok(None);
        };
        match event {
            Some(Notice::InputQueued) => d.pending_input = None,
            Some(Notice::Candidates { cert, addrs }) => {
                if a.mobile.mobile {
                    let Some(Peer::Mobile { nonce, .. }) = &mut d.peer else {
                        return a.fallback(self.sink, true);
                    };
                    let Some(nonce) = nonce.take() else {
                        return a.fallback(self.sink, true);
                    };
                    // The pump writes this offer before accepting any queued
                    // preview, including a stationary screen's only picture.
                    if a.decoder.is_none() {
                        self.sink.try_send(Update::MobilePreview(a.sid.clone()))?;
                    }
                    return Ok(Some(Message::text(
                        json!({"type":"mobile_lan","sid":a.sid,"cert":cert,"addrs":addrs,"nonce":nonce}).to_string(),
                    )));
                }
                return Ok(Some(Message::text(
                    json!({"type":"lan","sid":a.sid,"cert":cert,"addrs":addrs}).to_string(),
                )));
            }
            Some(Notice::Unavailable(reason)) => {
                a.stats.relay_reason = Some(reason);
                return a.fallback(self.sink, true);
            }
            Some(Notice::Connected(path)) => {
                d.active = true;
                a.reset_sample();
                a.stats.path = path;
                a.stats.negotiating = false;
                // Input state changes on both ends. Keep the reset ordered
                // with control messages, independent of the latest sample.
                a.announce_path(self.sink)?;
                if a.decoder.is_some() {
                    let _ = self.sink.try_send(Update::Stats(a.sid.clone(), a.stats));
                } else if a.accepts_input() {
                    // Clear possible modifiers left on the slower relay before cutover.
                    return forward(
                        self.sink,
                        Signal::Input {
                            sid: a.sid.clone(),
                            event: Input::Release,
                        },
                    );
                }
            }
            Some(Notice::Stats {
                rtt_ms,
                lost_packets,
                sent_packets,
            }) => {
                let sent = sent_packets.saturating_sub(d.previous.1);
                let lost = lost_packets.saturating_sub(d.previous.0);
                d.previous = (lost_packets, sent_packets);
                a.stats.rtt_ms = Some(rtt_ms);
                a.last_rtt = Some(Instant::now());
                if sent > 0 {
                    a.stats.loss = Some((100. * lost as f32 / sent as f32).min(100.));
                }
            }
            Some(Notice::Data(packet)) if d.active => {
                if a.decoder.is_some() {
                    return a.video(packet);
                }
                // A raw LAN datagram can never start, accept or modify a grant.
                if a.accepts_input()
                    && packet.len() <= 1024
                    && let Ok(Signal::Input { sid, event }) = serde_json::from_slice(&packet)
                    && sid == a.sid
                {
                    return forward(self.sink, Signal::Input { sid, event });
                }
                return a.fallback(self.sink, true);
            }
            _ => return a.fallback(self.sink, true),
        }
        Ok(None)
    }
    pub(super) fn tick(&mut self, replies: &mut std::collections::VecDeque<Message>) -> Reply {
        if self.last.elapsed() > Duration::from_secs(16) {
            return Err(LOST.into());
        }
        if let Some(a) = self.active.as_mut() {
            a.tick(self.sink, replies)
        } else {
            Ok(None)
        }
    }
    pub(super) fn outgoing(&mut self, msg: Outbound) -> Reply {
        match msg {
            Outbound::Input { sid, epoch, event } => {
                let Some(a) = &mut self.active else {
                    return Ok(None);
                };
                if a.sid != sid
                    || a.decoder.is_none()
                    || a.input_epoch != epoch
                    || !a.accepts_input()
                {
                    return Ok(None);
                }
                let value = json!({"type":"input","sid":sid,"event":event}).to_string();
                if let Some(d) = &mut a.direct
                    && d.active
                {
                    match d.send.try_send(value.into_bytes()) {
                        Ok(()) => {}
                        Err(async_channel::TrySendError::Full(packet)) => {
                            d.pending_input =
                                Some((Instant::now() + Duration::from_millis(250), packet));
                        }
                        Err(async_channel::TrySendError::Closed(_)) => {
                            return a.fallback(self.sink, true);
                        }
                    }
                    return Ok(None);
                }
                Ok(Some(Message::text(value)))
            }
            Outbound::Signal(value) => {
                let sid = value["sid"].as_str();
                match value["type"].as_str() {
                    Some("call") => self.requested_watch = value["watch"].as_bool(),
                    Some("accept") => {
                        self.accepted = self
                            .offered
                            .as_ref()
                            .is_some_and(|offer| Some(offer.sid.as_str()) == sid)
                    }
                    Some("end") => {
                        if self.waiting.as_deref() == sid {
                            self.waiting = None;
                            self.requested_watch = None;
                        }
                        if self
                            .active
                            .as_ref()
                            .is_some_and(|a| Some(a.sid.as_str()) == sid)
                        {
                            self.active = None;
                        }
                        self.accepted = false;
                    }
                    // Inputs must carry the local route epoch above.
                    Some("input") => return Ok(None),
                    _ => {}
                }
                Ok(Some(Message::text(value.to_string())))
            }
            Outbound::Chunk(bytes) => {
                if self.active.is_none()
                    && self.ready
                    && bytes.starts_with(b"LPF1")
                    && (49..=65584).contains(&bytes.len())
                {
                    Ok(Some(Message::binary(bytes)))
                } else {
                    Err(INVALID.into())
                }
            }
            Outbound::Preview(bytes) => {
                // Only between the candidate offer and the peer's WSS
                // confirmation. Never turn a late preview into a live frame.
                if self.negotiating_mobile_host()
                    && let Some(a) = &self.active
                    && matches!(
                        a.direct.as_ref().and_then(|d| d.peer.as_ref()),
                        Some(Peer::Mobile { nonce: None, .. })
                    )
                    && bytes.starts_with(a.sid.as_bytes())
                    && bytes.get(36..38) == Some(&[0xff, 0xd8])
                {
                    return Ok(Some(Message::binary(bytes)));
                }
                Ok(None)
            }
            Outbound::Frame(bytes) => {
                let Some(a) = &mut self.active else {
                    return Ok(None);
                };
                if a.decoder.is_some()
                    || a.stats.negotiating
                    || !bytes.starts_with(a.sid.as_bytes())
                    || (!a.avc && is_avc(&bytes))
                {
                    return Ok(None);
                }
                let replacement = if a.avc
                    && let Some(r) = &a.recovery
                {
                    let Some(marked) = r.admit(&bytes) else {
                        return Ok(None);
                    };
                    marked
                } else {
                    false
                };
                if let Some(d) = &a.direct
                    && d.active
                {
                    let Ok(intact) = queue_picture(&d.send, bytes) else {
                        return a.fallback(self.sink, true);
                    };
                    if a.avc && !intact {
                        if let Some(r) = &a.recovery {
                            r.overflow();
                            return a.host_repair(self.sink);
                        }
                        a.avc = false;
                        return forward(self.sink, Signal::AvcStop { sid: a.sid.clone() });
                    }
                    if replacement && let Some(r) = &a.recovery {
                        r.chain.repaired();
                    }
                    return Ok(None);
                }
                if replacement && let Some(r) = &a.recovery {
                    r.chain.repaired();
                }
                if a.sample_relay() {
                    a.transit.sent(&bytes, Instant::now());
                }
                Ok(Some(Message::binary(bytes)))
            }
        }
    }

    pub(super) fn incoming(&mut self, packet: Message) -> Reply {
        match packet {
            Message::Text(data) if data.len() <= 416 * 1024 => {
                #[derive(Deserialize)]
                struct Tag<'a> {
                    #[serde(rename = "type")]
                    kind: &'a str,
                }
                let tag: Tag<'_> = serde_json::from_str(&data).map_err(|_| INVALID)?;
                if data.len() > 4096 && tag.kind != "catalog_result" {
                    return Err(INVALID.into());
                }
                if self.ready && tag.kind.starts_with("catalog_") {
                    let event = serde_json::from_str(&data).map_err(|_| INVALID)?;
                    self.sink.try_send(Update::Catalog(event))?;
                    return Ok(None);
                }
                if self.ready && (tag.kind.starts_with("file_") || tag.kind.starts_with("power_")) {
                    let message = if tag.kind.starts_with("file_") {
                        Update::File(serde_json::from_str(&data).map_err(|_| INVALID)?)
                    } else {
                        Update::Power(serde_json::from_str(&data).map_err(|_| INVALID)?)
                    };
                    self.sink.try_send(message)?;
                    return Ok(None);
                }
                let mut msg: Signal = serde_json::from_str(&data).map_err(|_| INVALID)?;
                match &mut msg {
                    Signal::Ready { id, .. } if !self.ready && id == self.local => {
                        self.ready = true
                    }
                    Signal::Ready { .. } => return Err(INVALID.into()),
                    _ if !self.ready => return Err(INVALID.into()),
                    Signal::Pong => {
                        self.last = Instant::now();
                        return Ok(None);
                    }
                    Signal::Waiting { sid } => self.waiting = Some(sid.clone()),
                    Signal::Offer {
                        sid,
                        same,
                        watch,
                        mobile,
                        ..
                    } => {
                        self.offered = Some(Offer {
                            sid: sid.clone(),
                            same: *same,
                            watch: *watch,
                            mobile: *mobile,
                        });
                        self.accepted = false;
                    }
                    Signal::Started {
                        avc,
                        avc_recovery,
                        tailnet,
                        feedback,
                        sid,
                        v,
                        same,
                        regions,
                        atlas,
                        mobile,
                    } => {
                        let viewer = self.waiting.as_ref() == Some(sid);
                        let offer = self.offered.as_ref().filter(|o| o.sid == *sid);
                        let host = self.accepted && offer.is_some();
                        if (!viewer && !host)
                            || self.active.is_some()
                            || sid.len() != 36
                            || uuid::Uuid::parse_str(sid).is_err()
                        {
                            return Ok(None);
                        }
                        let same = *same && (viewer || offer.is_some_and(|o| o.same));
                        // The host approved the identity and mode in the offer. A
                        // mismatched start must never open a different listener.
                        if *mobile != MobileGrant::default()
                            || offer.is_some_and(|o| o.mobile != MobileGrant::default())
                        {
                            let approved = if viewer {
                                !host
                                    && !mobile.display
                                    && self.requested_watch == Some(!mobile.control)
                            } else {
                                offer.is_some_and(|o| {
                                    o.mobile.permits_offer(o.same, o.watch)
                                        && *mobile
                                            == MobileGrant {
                                                control: !o.watch,
                                                ..o.mobile
                                            }
                                })
                            };
                            if !cfg!(windows)
                                || !same
                                || *v != 2
                                || !mobile.mobile
                                || !approved
                                || *avc
                                || *avc_recovery
                                || *tailnet
                                || *regions
                                || *atlas
                                || *feedback
                            {
                                return Err(INVALID.into());
                            }
                        }
                        self.active = Some(Active::new(
                            sid,
                            viewer,
                            *v == 2,
                            same,
                            Extensions {
                                mobile: *mobile,
                                avc: *avc,
                                avc_recovery: *avc_recovery,
                                regions: *regions,
                                atlas: *atlas,
                                tailnet: *tailnet,
                                feedback: *feedback,
                            },
                            self.sink,
                        ));
                        self.accepted = false;
                        self.offered = None;
                        self.waiting = None;
                        self.requested_watch = None;
                    }
                    Signal::Ended { sid: None, .. } => self.requested_watch = None,
                    Signal::Ended { sid: Some(id), .. } => {
                        if self.active.as_ref().is_some_and(|a| &a.sid == id) {
                            self.active = None;
                        }
                        if self.waiting.as_ref() == Some(id) {
                            self.waiting = None;
                            self.requested_watch = None;
                        }
                        if self.offered.as_ref().is_some_and(|o| &o.sid == id) {
                            self.offered = None;
                            self.accepted = false;
                        }
                    }
                    Signal::Lan { sid, cert, addrs } => {
                        if let Some(a) = &mut self.active
                            && !a.mobile.mobile
                            && &a.sid == sid
                            && let Some(Peer::Desktop(tx)) =
                                a.direct.as_mut().and_then(|d| d.peer.take())
                        {
                            let _ = tx.send((cert.clone(), addrs.clone()));
                        }
                        return Ok(None);
                    }
                    Signal::MobileConnected { sid } => {
                        if let Some(a) = &mut self.active
                            && a.mobile.mobile
                            && &a.sid == sid
                            && let Some(d) = &mut a.direct
                            && matches!(d.peer, Some(Peer::Mobile { nonce: None, .. }))
                            && let Some(Peer::Mobile { connected, .. }) = d.peer.take()
                        {
                            let _ = connected.send(());
                        }
                        return Ok(None);
                    }
                    Signal::Relay { sid } => {
                        if let Some(a) = &mut self.active
                            && &a.sid == sid
                        {
                            return a.fallback(self.sink, false);
                        }
                        return Ok(None);
                    }
                    Signal::Text { sid, text } => {
                        if !self.active.as_ref().is_some_and(|a| {
                            &a.sid == sid
                                && a.decoder.is_none()
                                && a.mobile.mobile
                                && a.accepts_input()
                                && crate::live::mobile::valid_text(text)
                        }) {
                            return Ok(None);
                        }
                    }
                    Signal::Input { sid, .. } => {
                        if !self.active.as_ref().is_some_and(|a| {
                            &a.sid == sid
                                && a.decoder.is_none()
                                && a.stats.path == MediaPath::Relay
                                && a.accepts_input()
                        }) {
                            return Ok(None);
                        }
                    }
                    Signal::AvcRefresh { sid } => {
                        if let Some(a) = &mut self.active
                            && a.avc
                            && a.decoder.is_none()
                            && &a.sid == sid
                            && let Some(r) = &mut a.recovery
                            && r.request_from_viewer(Instant::now())
                        {
                            return forward(self.sink, msg);
                        }
                        return Ok(None);
                    }
                    Signal::AvcStop { sid } => {
                        if let Some(a) = &mut self.active
                            && a.decoder.is_none()
                            && &a.sid == sid
                            && a.avc
                        {
                            a.avc = false;
                            return forward(self.sink, msg);
                        }
                        return Ok(None);
                    }
                    Signal::Feedback {
                        sid,
                        kbps,
                        received,
                        decoded,
                        decode_ms,
                        delayed_at,
                    } => {
                        if let Some(a) = self.active.as_ref().filter(|a| {
                            a.feedback
                                && a.decoder.is_none()
                                && &a.sid == sid
                                && a.stats.path != MediaPath::Lan
                                && !a.stats.negotiating
                        }) && *kbps <= 1_000_000
                            && *received <= 240
                            && *decoded <= 240
                            && *decode_ms <= 5000
                        {
                            if a.sample_relay() {
                                *delayed_at = a.transit.delayed_at();
                            }
                            let _ = self.sink.try_send(Update::Message(msg));
                        }
                        return Ok(None);
                    }
                    Signal::Probe { sid, seq } => {
                        if let Some(a) = self
                            .active
                            .as_mut()
                            .filter(|a| a.modern && a.decoder.is_none() && &a.sid == sid)
                        {
                            if a.sample_relay()
                                && let Some(pressure) = a.transit.received(*seq, Instant::now())
                            {
                                let _ = self.sink.try_send(Update::RelayPressure(
                                    sid.clone(),
                                    pressure,
                                    Instant::now(),
                                ));
                            }
                            return Ok(Some(Message::text(
                                json!({"type":"echo","sid":sid,"seq":seq}).to_string(),
                            )));
                        }
                        return Ok(None);
                    }
                    Signal::Echo { sid, seq } => {
                        if let Some(a) = &mut self.active
                            && &a.sid == sid
                            && a.sample_relay()
                        {
                            a.samples.echo(*seq);
                        }
                        if let Some(a) = &mut self.active
                            && &a.sid == sid
                            && a.stats.path == MediaPath::Relay
                            && let Some(index) = a.probes.iter().position(|(sent, _)| sent == seq)
                        {
                            let elapsed = a.probes[index].1.elapsed();
                            // A duplicate or older echo cannot overwrite this sample.
                            a.probes.drain(..=index);
                            if elapsed < RTT_TTL {
                                a.stats.rtt_ms = Some(elapsed.as_millis() as u32);
                                a.last_rtt = Some(Instant::now());
                            }
                        }
                        return Ok(None);
                    }
                    _ => {}
                }
                forward(self.sink, msg)
            }
            Message::Binary(data)
                if self.ready
                    && self.active.is_none()
                    && data.starts_with(b"LPF1")
                    && (49..=65584).contains(&data.len()) =>
            {
                self.sink.try_send(Update::Chunk(data.to_vec()))?;
                Ok(None)
            }
            Message::Binary(data) if data.len() > 36 => {
                if let Some(a) = &mut self.active
                    && a.stats.path == MediaPath::Relay
                    && !(a.mobile.mobile && a.stats.negotiating)
                {
                    a.video(data.to_vec())
                } else {
                    Ok(None)
                }
            }
            Message::Ping(_) | Message::Pong(_) => Ok(None),
            _ => Err(LOST.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;

    fn receive(route: &mut Route<'_>, signal: serde_json::Value) -> Option<Message> {
        route.incoming(Message::text(signal.to_string())).unwrap()
    }

    fn command(sid: &str, epoch: u64, event: Input) -> Outbound {
        Outbound::Input {
            sid: sid.into(),
            epoch,
            event,
        }
    }

    fn connected(
        route: &mut Route<'_>,
        sid: &str,
        viewer: bool,
    ) -> async_channel::Receiver<Vec<u8>> {
        // Stand in for the QUIC writer without opening any network sockets.
        let (send, rx) = Direct::queue(viewer, false);
        let (notices, events) = mpsc::channel(1);
        let mut active = Active::new(sid, viewer, true, false, Extensions::default(), route.sink);
        active.direct = Some(Direct {
            task: tokio::spawn(async move { notices.closed().await }),
            peer: None,
            events,
            send,
            pending_input: None,
            active: true,
            previous: (0, 0),
        });
        active.stats.path = MediaPath::Lan;
        route.active = Some(active);
        route.ready = true;
        rx
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn mobile_watch_cannot_gain_control_or_lan_after_acceptance() {
        let (events, updates) = event_channels(16);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        receive(
            &mut route,
            json!({"type":"offer","id":"1234567891","name":"phone","sid":sid,
            "same":true,"watch":true,"mobile":true,"display":true}),
        );
        route
            .outgoing(Outbound::Signal(json!({"type":"accept","sid":sid})))
            .unwrap();
        let started =
            json!({"type":"started","sid":sid,"v":2,"same":true,"mobile":true,"display":true});
        for (key, value) in [
            ("mobile_lan", true),
            ("control", true),
            ("display", false),
            ("same", false),
        ] {
            let mut changed = started.clone();
            changed[key] = json!(value);
            assert!(route.incoming(Message::text(changed.to_string())).is_err());
            assert!(route.active.is_none());
        }
        receive(&mut route, started);
        while updates.control.try_recv().is_ok() {}
        receive(&mut route, json!({"type":"text","sid":sid,"text":"文字"}));
        receive(
            &mut route,
            json!({"type":"input","sid":sid,"event":Input::Release}),
        );
        assert!(updates.control.is_empty());
        assert!(matches!(
            route.outgoing(Outbound::Frame(still(&sid, 32, None))),
            Ok(Some(Message::Binary(_)))
        ));
    }

    #[tokio::test]
    async fn mobile_cutover_fences_credentials_input_and_revocation() {
        let (events, updates) = event_channels(16);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, false);
        let a = route.active.as_mut().unwrap();
        a.mobile = MobileGrant {
            mobile: true,
            mobile_lan: true,
            control: true,
            display: false,
        };
        a.stats.negotiating = true;
        a.stats.path = MediaPath::Relay;
        let (connected, mut confirmed) = oneshot::channel();
        let d = a.direct.as_mut().unwrap();
        let (notices, events) = mpsc::channel(1);
        d.events = events;
        d.active = false;
        d.peer = Some(Peer::Mobile {
            nonce: Some("test-proof".into()),
            connected,
        });
        let ack = json!({"type":"mobile_connected","sid":sid});
        let input = json!({"type":"input","sid":sid,"event":Input::Move{x:32,y:50}});
        receive(&mut route, ack.clone());
        receive(&mut route, input.clone());
        let image = still(&sid, 32, None);
        let frame = || Outbound::Frame(image.clone());
        let preview = || Outbound::Preview(image.clone());
        assert!(matches!(route.outgoing(preview()), Ok(None)));
        let offer = route
            .on_lan(Some(Notice::Candidates {
                cert: "test-pin".into(),
                addrs: vec!["192.168.1.5:51412".into()],
            }))
            .unwrap()
            .unwrap();
        let offer: serde_json::Value = serde_json::from_str(offer.to_text().unwrap()).unwrap();
        assert_eq!(offer["type"], "mobile_lan");
        assert_eq!(offer["nonce"], "test-proof");
        assert!(matches!(updates.control.try_recv(), Ok(Update::MobilePreview(id)) if id == sid));
        // Only preview JPEGs, never live frames or patches, may use WSS here.
        assert!(matches!(route.outgoing(frame()), Ok(None)));
        assert!(matches!(
            route.outgoing(Outbound::Preview(format!("{sid}LPR1").into_bytes())),
            Ok(None)
        ));
        assert!(matches!(
            route.outgoing(preview()),
            Ok(Some(Message::Binary(bytes))) if bytes[..] == image
        ));
        assert!(packets.is_empty());
        receive(&mut route, json!({"type":"mobile_connected","sid":"wrong"}));
        assert!(matches!(
            confirmed.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        assert!(updates.control.is_empty());
        receive(&mut route, ack);
        assert!(confirmed.try_recv().is_ok());
        assert!(matches!(route.outgoing(preview()), Ok(None)));
        assert!(notices.try_send(Notice::Connected(MediaPath::Lan)).is_ok());
        assert!(route.negotiating_mobile_host());
        assert!(matches!(route.next_media().now_or_never(), Some(Ok(None))));
        assert!(!route.negotiating_mobile_host());
        assert!(matches!(route.outgoing(preview()), Ok(None)));
        assert!(packets.is_empty());
        assert!(matches!(route.outgoing(frame()), Ok(None)));
        assert_eq!(packets.try_recv().unwrap(), image);
        while updates.control.try_recv().is_ok() {}
        receive(&mut route, input.clone());
        receive(&mut route, json!({"type":"text","sid":sid,"text":"文字"}));
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Text { .. }))
        ));
        assert!(updates.control.is_empty());
        let direct = || Notice::Data(input.to_string().into_bytes());
        route.on_lan(Some(direct())).unwrap();
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Move { .. },
                ..
            }))
        ));
        receive(&mut route, json!({"type":"relay","sid":sid}));
        assert!(packets.is_closed());
        assert!(matches!(route.outgoing(preview()), Ok(None)));
        assert!(matches!(
            route.outgoing(frame()),
            Ok(Some(Message::Binary(_)))
        ));
        while updates.control.try_recv().is_ok() {}
        route.on_lan(Some(direct())).unwrap();
        receive(
            &mut route,
            json!({"type":"ended","sid":sid,"reason":"closed"}),
        );
        receive(&mut route, input);
        assert!(matches!(route.outgoing(frame()), Ok(None)));
        assert!(matches!(route.outgoing(preview()), Ok(None)));
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Ended { .. }))
        ));
        assert!(updates.control.is_empty());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn mobile_viewer_requires_its_own_matching_request_before_start() {
        let (events, _updates) = event_channels(16);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        route
            .outgoing(Outbound::Signal(
                json!({"type":"call","id":"1234567891","watch":true}),
            ))
            .unwrap();
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        let mut start =
            json!({"type":"started","sid":sid,"v":2,"same":true,"mobile":true,"control":true});
        assert!(route.incoming(Message::text(start.to_string())).is_err());
        start["control"] = json!(false);
        receive(&mut route, start);
        assert!(
            route
                .outgoing(command(&sid, 0, Input::Release))
                .unwrap()
                .is_none()
        );
        route
            .incoming(Message::binary(still(&sid, 32, None)))
            .unwrap();
        assert!(route.active.as_ref().unwrap().stats.received_any);
    }

    #[tokio::test]
    async fn viewer_reports_the_last_verified_stage_before_relay() {
        for (v, same, offered, reason) in [
            (1, false, false, LEGACY_PROTOCOL),
            (2, false, false, CROSS_ACCOUNT),
            (2, true, false, RELAY_BEFORE_OFFER),
            (2, true, true, RELAY_AFTER_OFFER),
        ] {
            let (events, updates) = event_channels(8);
            let mut route = Route::new("1234567890", &events);
            let sid = uuid::Uuid::new_v4().to_string();
            receive(&mut route, json!({"type":"ready","id":"1234567890"}));
            receive(&mut route, json!({"type":"waiting","sid":sid}));
            let started = json!({"type":"started","sid":sid,"v":v,"same":same});
            receive(&mut route, started);
            if offered {
                let lan = json!({"type":"lan","sid":sid,"cert":"AQID","addrs":["10.1.2.3:50000"]});
                receive(&mut route, lan);
            }
            if same {
                receive(&mut route, json!({"type":"relay","sid":sid}));
            }
            route.tick(&mut Default::default()).unwrap();
            loop {
                if let Update::Stats(_, stats) = updates.recv().now_or_never().unwrap().unwrap() {
                    assert_eq!(stats.path, MediaPath::Relay);
                    assert_eq!(stats.safe_relay_reason(), Some(reason));
                    break;
                }
            }
        }
    }

    #[tokio::test]
    async fn no_initial_media_relay_and_explicit_fallback_when_the_peer_is_unreachable() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, false);
        let a = route.active.as_mut().unwrap();
        a.direct.as_mut().unwrap().active = false;
        a.stats.negotiating = true;
        a.stats.path = MediaPath::Relay;
        let frame = || Outbound::Frame(still(&sid, 32, None));
        assert!(route.outgoing(frame()).unwrap().is_none());
        assert!(packets.is_empty());
        let reply = route
            .on_lan(Some(Notice::Unavailable(lan::TIMEOUT)))
            .unwrap()
            .unwrap();
        assert!(reply.is_text());
        assert!(
            matches!(updates.control.try_recv(),Ok(Update::Path(id,MediaPath::Relay)) if id==sid)
        );
        assert!(matches!(
            route.outgoing(frame()).unwrap(),
            Some(Message::Binary(_))
        ));
        assert_eq!(
            route.active.as_ref().unwrap().stats.safe_relay_reason(),
            Some(lan::TIMEOUT)
        );
    }

    #[tokio::test]
    async fn busy_lan_writer_keeps_only_the_newest_profile_frame() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, false);
        for label in ["old", "older-queued", "new-profile"] {
            let packet = format!("{sid}{label}").into_bytes();
            assert!(route.outgoing(Outbound::Frame(packet)).unwrap().is_none());
        }
        assert_eq!(
            packets.try_recv().unwrap(),
            format!("{sid}new-profile").into_bytes()
        );
        assert!(packets.is_empty() && route.can_send());
    }

    #[tokio::test]
    async fn avc_host_preserves_order_then_stops_once_on_direct_overflow() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let _legacy = connected(&mut route, &sid, false);
        let (writer, packets) = Direct::queue(false, true);
        let active = route.active.as_mut().unwrap();
        active.direct.as_mut().unwrap().send = writer;
        let frame = |i| Outbound::Frame(format!("{sid}LPH1{i}").into_bytes());
        // A new encoder cannot send dependent frames to an old peer.
        route.outgoing(frame(0)).unwrap();
        assert!(packets.is_empty());
        route.active.as_mut().unwrap().avc = true;
        for i in 0..VIDEO_QUEUE {
            route.outgoing(frame(i)).unwrap();
        }
        assert!(updates.control.is_empty());
        for i in 0..VIDEO_QUEUE {
            assert_eq!(
                packets.try_recv().unwrap(),
                format!("{sid}LPH1{i}").into_bytes()
            );
        }
        for i in 0..VIDEO_QUEUE + 2 {
            route.outgoing(frame(i)).unwrap();
        }
        assert!(
            matches!(updates.control.try_recv(), Ok(Update::Message(Signal::AvcStop {sid:id})) if id==sid)
        );
        assert!(updates.control.is_empty());
        let a = route.active.as_ref().unwrap();
        assert!(!a.avc && a.stats.path == MediaPath::Lan);
        for i in 0..VIDEO_QUEUE {
            assert_eq!(
                packets.try_recv().unwrap(),
                format!("{sid}LPH1{i}").into_bytes()
            );
        }
        assert!(packets.is_empty());
    }

    fn dependent(sid: &str) -> Vec<u8> {
        let mut p = sid.as_bytes().to_vec();
        p.extend_from_slice(b"LPH1\0\0\0\x02\0\x07\x80\x04\x38\x07\x80\x04\x38\0\0\x01\x41\xff");
        p
    }

    #[tokio::test]
    async fn feedback_only_carries_local_transit_timing_on_the_current_relay() {
        let (events, updates) = event_channels(16);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut route = Route::new("1234567890", &events);
        route.ready = true;
        let ext = Extensions {
            feedback: true,
            avc: true,
            ..Default::default()
        };
        route.active = Some(Active::new(&sid, false, true, false, ext, &events));
        let report = json!({"type":"feedback","sid":sid,"kbps":1050,"received":30,
            "decoded":30,"decode_ms":5,"delayed_at":"untrusted"});
        let start = Instant::now() - Duration::from_secs(2);
        for (seq, age) in [5, 34, 36, 37, 10, 9, 11].into_iter().enumerate() {
            let now = start + Duration::from_millis(seq as u64 * 170);
            let mut frame = dependent(&sid);
            frame[40..44].copy_from_slice(&(seq as u32 + 2).to_be_bytes());
            let tr = &mut route.active.as_mut().unwrap().transit;
            tr.sent(&frame, now - Duration::from_millis(age));
            assert!(tr.received(transit::token(&frame).unwrap(), now).is_none());
            receive(&mut route, report.clone());
            let Ok(Update::Message(Signal::Feedback { delayed_at, .. })) =
                updates.control.try_recv()
            else {
                panic!("missing feedback")
            };
            let confirmed = start + Duration::from_millis(3 * 170);
            assert_eq!(delayed_at, (seq >= 3).then_some(confirmed));
        }
    }

    #[tokio::test]
    async fn relay_samples_require_feedback_and_never_complete_an_ordinary_probe() {
        let (events, _updates) = event_channels(32);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut route = Route::new("1234567890", &events);
        route.ready = true;
        for (modern, feedback, avc, enabled) in [
            (false, true, true, false),
            (true, false, true, false),
            (true, true, false, false),
            (true, true, true, true),
        ] {
            let ext = Extensions {
                feedback,
                avc,
                avc_recovery: true,
                ..Default::default()
            };
            let mut active = Active::new(&sid, true, modern, false, ext, &events);
            assert_eq!(active.sample_relay(), enabled);
            if !enabled {
                continue;
            }
            active.next_probe = 0x7fff_ffff;
            // Discard this prediction while waiting for a repair, so the
            // test does not depend on native decoder scheduling.
            assert!(
                active
                    .recovery
                    .as_mut()
                    .unwrap()
                    .request_from_viewer(Instant::now())
            );
            let packet = dependent(&sid);
            let sample = active.video(packet.clone()).unwrap().unwrap();
            let id = transit::token(&packet).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(sample.to_text().unwrap()).unwrap(),
                json!({"type":"probe","sid":sid,"seq":id}),
            );
            route.active = Some(active);
            let probe = route.tick(&mut Default::default()).unwrap().unwrap();
            let value =
                serde_json::from_str::<serde_json::Value>(probe.to_text().unwrap()).unwrap();
            assert_eq!(value["seq"], 1);
            receive(&mut route, json!({"type":"echo", "sid":sid, "seq": id}));
            let active = route.active.as_ref().unwrap();
            assert!(active.stats.rtt_ms.is_none());
            assert_eq!(active.probes.len(), 1);

            // A pre-sampling v2 host echoes the opaque sequence unchanged.
            route.active = Some(Active::new(
                &sid,
                false,
                true,
                false,
                Extensions::default(),
                &events,
            ));
            let reply = route.incoming(sample).unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(reply.to_text().unwrap()).unwrap(),
                json!({"type":"echo","sid":sid,"seq":id}),
            );
        }
    }

    #[tokio::test]
    async fn final_jpeg_dequeues_and_wakes_the_waiting_route() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        route.active = Some(Active::new(
            &sid,
            true,
            true,
            false,
            Extensions {
                avc: true,
                avc_recovery: true,
                ..Default::default()
            },
            &events,
        ));
        let mut bytes = sid.as_bytes().to_vec();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode_image(&image::RgbImage::new(64, 64))
            .unwrap();
        // Model a full queue immediately before the worker takes a JPEG.
        // This plain JPEG has no base acknowledgement to wake the route.
        let active = route.active.as_mut().unwrap();
        active
            .recovery
            .as_mut()
            .unwrap()
            .decoder_overflow(Instant::now(), false);
        let decoder = active.decoder.as_ref().unwrap();
        assert!(
            decoder
                .frames
                .try_send(Picture {
                    bytes,
                    replacement: false
                })
                .is_ok()
        );
        let request = timeout(Duration::from_secs(2), route.next_media())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(request.to_text().unwrap()).unwrap(),
            json!({"type":"avc_refresh","sid":sid})
        );
        assert!(matches!(
            timeout(Duration::from_secs(2), updates.recv()).await.unwrap(),
            Ok(Update::Image(id, _, _)) if id == sid
        ));
        assert!(route.active.as_mut().unwrap().repair().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn only_short_relay_trains_can_exceed_the_normal_decode_limit() {
        let (tx, rx) = async_channel::bounded(burst::CAPACITY);
        let weak = rx.downgrade();
        let sid = uuid::Uuid::new_v4().to_string();
        let send = |bytes, extended| {
            queue_decode(
                &tx,
                &weak,
                Picture {
                    bytes,
                    replacement: false,
                },
                extended,
            )
        };
        for _ in 0..VIDEO_QUEUE {
            assert_eq!(send(dependent(&sid), false), Ok(true));
        }
        assert_eq!(send(dependent(&sid), false), Ok(false));
        for _ in VIDEO_QUEUE..burst::CAPACITY {
            assert_eq!(send(dependent(&sid), true), Ok(true));
        }
        assert_eq!(send(dependent(&sid), true), Ok(false));
        // A still can end the train. Report displaced references and do
        // not let a succession of large JPEGs claim the additional slots.
        for i in 0..2 * VIDEO_QUEUE {
            assert_eq!(send(vec![i as u8; 80], false), Ok(i >= VIDEO_QUEUE));
            assert_eq!(rx.len(), VIDEO_QUEUE);
        }
        assert_eq!(rx.try_recv().unwrap().bytes[0], VIDEO_QUEUE as u8);
        drop(rx);
        assert_eq!(send(dependent(&sid), true), Err(LOST));
    }

    #[test]
    fn replacement_idr_reclaims_the_old_prefix_before_the_next_burst() {
        let (tx, rx) = async_channel::bounded(VIDEO_QUEUE);
        let queue = rx.downgrade();
        let sid = uuid::Uuid::new_v4().to_string();
        let send = |replacement| {
            let mut bytes = dependent(&sid);
            if replacement {
                bytes[44] = 1;
                bytes[56] = 0x65;
            }
            queue_decode(&tx, &queue, Picture { bytes, replacement }, false)
        };
        for _ in 0..VIDEO_QUEUE {
            assert_eq!(send(false), Ok(true));
        }
        assert_eq!(send(false), Ok(false));
        assert_eq!(send(true), Ok(true));
        for _ in 1..VIDEO_QUEUE {
            assert_eq!(send(false), Ok(true));
        }
        assert!(rx.try_recv().unwrap().replacement);
        for _ in 1..VIDEO_QUEUE {
            assert!(!rx.try_recv().unwrap().replacement);
        }
        drop(rx);
        assert_eq!(send(true), Err(LOST));
    }

    #[tokio::test]
    async fn a_deferred_refresh_wakes_without_a_following_frame_or_clock_tick() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut active = Active::new(
            &sid,
            true,
            true,
            false,
            Extensions {
                avc: true,
                avc_recovery: true,
                ..Default::default()
            },
            &events,
        );
        let mut key = dependent(&sid);
        key[44] = 1;
        let r = active.recovery.as_mut().unwrap();
        let now = Instant::now();
        let first = now - Duration::from_millis(950);
        r.decoder_overflow(first, false);
        assert!(matches!(r.poll(first), Some(Action::Request)));
        assert_eq!(r.admit(&key), Some(true));
        assert!(r.poll(first + Duration::from_millis(20)).is_none());
        r.chain.repaired();
        r.decoder_overflow(now, false);
        assert!(r.poll(now).is_none());
        let due = r.retry_at().unwrap();
        route.active = Some(active);
        let reply = timeout(Duration::from_secs(2), route.next_media())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(Instant::now() >= due);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(reply.to_text().unwrap()).unwrap(),
            json!({"type":"avc_refresh","sid":sid})
        );
        assert!(route.active.as_mut().unwrap().repair().is_none());
    }

    #[tokio::test]
    async fn ending_a_grant_cancels_a_deferred_viewer_gap() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        route.ready = true;
        route.waiting = Some(sid.clone());
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"avc":true,"avc_recovery":true}),
        );
        let active = route.active.as_mut().unwrap();
        let frames = active.decoder.as_ref().unwrap().frames.clone();
        let r = active.recovery.as_mut().unwrap();
        let mut key = dependent(&sid);
        key[44] = 1;
        let now = Instant::now();
        let first = now - Duration::from_millis(750);
        r.chain.gap(false);
        assert!(matches!(
            r.poll_decoder(first, false),
            Some(Action::Request)
        ));
        assert_eq!(r.admit(&key), Some(true));
        assert!(
            r.poll_decoder(first + Duration::from_millis(50), false)
                .is_none()
        );
        r.chain.repaired();
        r.chain.gap(true);
        assert!(r.poll_decoder(now, false).is_none());
        assert!(r.retry_at().is_some());
        receive(
            &mut route,
            json!({"type":"ended","sid":sid,"reason":"closed"}),
        );
        assert!(frames.is_closed());
        assert!(route.active.is_none());
        let mut replies = Default::default();
        assert!(route.tick(&mut replies).unwrap().is_none());
        assert!(replies.is_empty());
    }

    #[tokio::test]
    async fn refresh_requires_current_negotiated_host_and_is_coalesced() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let refresh = json!({"type":"avc_refresh","sid":sid});
        route.ready = true;
        for (v, avc, can_repair, viewer) in [
            (1, true, true, false),
            (2, false, true, false),
            (2, true, false, false),
            (2, true, true, true),
            (2, true, true, false),
        ] {
            route.active = None;
            if viewer {
                route.waiting = Some(sid.clone());
            } else {
                route.offered = Some(Offer {
                    sid: sid.clone(),
                    same: false,
                    watch: false,
                    mobile: MobileGrant::default(),
                });
                route.accepted = true;
            }
            receive(
                &mut route,
                json!({"type":"started","sid":sid,"v":v,"avc":avc,"avc_recovery":can_repair}),
            );
            assert!(matches!(
                updates.control.try_recv(),
                Ok(Update::Message(Signal::Started { .. }))
            ));
            receive(&mut route, json!({"type":"avc_refresh","sid":"other"}));
            assert!(updates.control.is_empty());
            receive(&mut route, refresh.clone());
            receive(&mut route, refresh.clone());
            if v == 2 && avc && can_repair && !viewer {
                assert!(
                    matches!(updates.control.try_recv(),Ok(Update::Message(Signal::AvcRefresh{sid:id})) if id==sid)
                );
            }
            assert!(updates.control.is_empty());
        }
    }

    #[tokio::test]
    async fn direct_overflow_suppresses_dependents_until_the_replacement() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, false); // one slot
        let active = route.active.as_mut().unwrap();
        active.avc = true;
        active.recovery = Some(Recovery::default());
        let p = dependent(&sid);
        for _ in 0..3 {
            route.outgoing(Outbound::Frame(p.clone())).unwrap();
        }
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::AvcRefresh { .. }))
        ));
        assert_eq!(packets.try_recv().unwrap(), p);
        route.outgoing(Outbound::Frame(p.clone())).unwrap();
        assert!(packets.is_empty());
        let mut key = p.clone();
        key[44] = 1;
        key[56] = 0x65;
        route.outgoing(Outbound::Frame(key.clone())).unwrap();
        assert_eq!(packets.try_recv().unwrap(), key);
        route.outgoing(Outbound::Frame(p.clone())).unwrap();
        assert_eq!(packets.try_recv().unwrap(), p);
        assert!(updates.control.is_empty());
    }

    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
    #[tokio::test]
    async fn missing_initial_reference_requests_one_wss_refresh() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        route.ready = true;
        route.waiting = Some(sid.clone());
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"avc":true,"avc_recovery":true}),
        );
        let request = route.incoming(Message::binary(dependent(&sid))).unwrap();
        let msg = timeout(Duration::from_secs(2), async {
            if let Some(request) = request {
                return request;
            }
            loop {
                let mut replies = std::collections::VecDeque::new();
                route.tick(&mut replies).unwrap();
                if let Some(reply) = replies.pop_front() {
                    return reply;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(msg.to_text().unwrap()).unwrap(),
            json!({"type":"avc_refresh","sid":sid})
        );
        assert!(
            route
                .incoming(Message::binary(dependent(&sid)))
                .unwrap()
                .is_none()
        );
        assert!(route.active.as_ref().unwrap().avc);
    }

    #[tokio::test]
    async fn avc_stop_applies_only_to_current_negotiated_host() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let stop = json!({"type":"avc_stop","sid":sid});
        let _viewer = connected(&mut route, &sid, true);
        route.active.as_mut().unwrap().avc = true;
        receive(&mut route, stop.clone());
        let _host = connected(&mut route, &sid, false);
        receive(&mut route, stop.clone());
        route.active.as_mut().unwrap().avc = true;
        receive(&mut route, json!({"type":"avc_stop","sid":"stale"}));
        assert!(updates.control.is_empty());
        receive(&mut route, stop.clone());
        receive(&mut route, stop);
        assert!(
            matches!(updates.control.try_recv(), Ok(Update::Message(Signal::AvcStop {sid:id})) if id==sid)
        );
        assert!(updates.control.is_empty());
    }

    #[tokio::test]
    async fn malformed_avc_requests_one_still_repair_and_keeps_the_session() {
        let (events, updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let video = || Message::binary(format!("{sid}LPH1").into_bytes());
        let mut replies = std::collections::VecDeque::new();
        for (version, enabled) in [(1, true), (2, false), (2, true)] {
            route.active = None;
            route.ready = true;
            route.waiting = Some(sid.clone());
            receive(
                &mut route,
                json!({"type":"started","sid":sid,"v":version,"same":false,"avc":enabled}),
            );
            assert!(matches!(
                updates.control.try_recv(),
                Ok(Update::Message(Signal::Started { .. }))
            ));
            // The blocking decoder may already reject this packet before
            // incoming returns. Both paths must produce just one stop.
            if let Some(reply) = route.incoming(video()).unwrap() {
                assert!(version == 2 && enabled);
                replies.push_back(reply);
            }
            let a = route.active.as_ref().unwrap();
            assert_eq!(a.stats.avc, version == 2 && enabled);
            assert_eq!(a.stats.received_any, version == 2 && enabled);
            assert_eq!(a.frames, u32::from(a.stats.avc));
        }
        let decoder = route.active.as_ref().unwrap().decoder.as_ref().unwrap();
        timeout(Duration::from_secs(2), async {
            while !decoder.failed.load(Ordering::Acquire) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        route.tick(&mut replies).unwrap();
        let msg = replies.pop_front().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(msg.to_text().unwrap()).unwrap(),
            json!({"type":"avc_stop","sid":sid})
        );
        assert!(route.incoming(video()).unwrap().is_none());
        route.tick(&mut replies).unwrap();
        assert!(replies.is_empty());
        let waiting = route.active.as_ref().unwrap().stats;
        assert_eq!(waiting.video_status(), Some("本次连接已停用 H.264"));
        assert_eq!(waiting.frame_format(), "等待 JPEG");
        while updates.control.try_recv().is_ok() {}
        assert!(matches!(
            updates.recv().now_or_never(),
            Some(Ok(Update::Stats(id, stats))) if id == sid && stats.waiting_for_still()
        ));
        let mut still = sid.as_bytes().to_vec();
        image::codecs::jpeg::JpegEncoder::new(&mut still)
            .encode_image(&image::RgbImage::new(64, 64))
            .unwrap();
        route.incoming(Message::binary(still)).unwrap();
        let still = route.active.as_ref().unwrap().stats;
        assert!(!still.avc);
        assert!(still.received_any);
        assert_eq!(still.frame_format(), "JPEG");
        assert_eq!(still.video_status(), waiting.video_status());
        assert!(
            matches!(timeout(Duration::from_secs(2),updates.recv()).await.unwrap(),
            Ok(Update::Image(id,_,_)) if id==sid)
        );
    }

    #[tokio::test]
    async fn input_pressure_preserves_fifo_and_does_not_block_revocation() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, true);
        let input = |x| json!({"type":"input","sid":sid,"event":Input::Move{x,y:20}});
        let release = json!({"type":"input","sid":sid,"event":Input::Release});
        let fill = |route: &mut Route<'_>| {
            for x in 0..64 {
                assert!(
                    route
                        .outgoing(command(&sid, 0, Input::Move { x, y: 20 }))
                        .unwrap()
                        .is_none()
                );
            }
            assert!(
                route
                    .outgoing(command(&sid, 0, Input::Release))
                    .unwrap()
                    .is_none()
            );
            assert!(!route.can_send());
        };
        fill(&mut route);
        assert_eq!(
            packets.try_recv().unwrap(),
            input(0).to_string().into_bytes()
        );
        let next = route.next_lan().await;
        assert!(matches!(next, Some(Notice::InputQueued)));
        route.on_lan(next).unwrap();
        assert!(route.can_send());
        for x in 1..64 {
            assert_eq!(
                packets.try_recv().unwrap(),
                input(x).to_string().into_bytes()
            );
        }
        assert_eq!(
            packets.try_recv().unwrap(),
            release.to_string().into_bytes()
        );
        fill(&mut route);
        receive(
            &mut route,
            json!({"type":"ended","sid":sid,"reason":"closed"}),
        );
        assert!(route.can_send() && route.active.is_none() && packets.is_closed());
    }

    #[tokio::test]
    async fn viewer_cutovers_survive_dropped_stats() {
        let (events, updates) = event_channels(1);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, true);
        let active = route.active.as_mut().unwrap();
        active.direct.as_mut().unwrap().active = false;
        active.stats.path = MediaPath::Relay;
        active.stats.negotiating = true;
        // A cutover must fit in one control slot even with unread stats.
        route
            .on_lan(Some(Notice::Connected(MediaPath::Lan)))
            .unwrap();
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::InputReset(id, 1)) if id == sid
        ));
        let send = |route: &mut Route<'_>, epoch| {
            route
                .outgoing(command(&sid, epoch, Input::Release))
                .unwrap()
        };
        assert!(send(&mut route, 0).is_none() && packets.is_empty());
        assert!(send(&mut route, 1).is_none());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&packets.try_recv().unwrap()).unwrap(),
            json!({"type":"input","sid":sid,"event":Input::Release})
        );
        route.on_lan(None).unwrap();
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::InputReset(id, 2)) if id == sid
        ));
        assert!(send(&mut route, 0).is_none());
        assert!(send(&mut route, 1).is_none());
        assert!(send(&mut route, 2).is_some());
        assert!(matches!(
            updates.recv().now_or_never(),
            Some(Ok(Update::Stats(id, stats))) if id == sid && stats.path == MediaPath::Relay
        ));
        assert!(updates.recv().now_or_never().is_none());
    }

    #[tokio::test]
    async fn legacy_relay_and_failed_negotiation_keep_initial_input() {
        for pending in [false, true] {
            let (events, _updates) = event_channels(8);
            let mut route = Route::new("1234567890", &events);
            let sid = uuid::Uuid::new_v4().to_string();
            if pending {
                let _packets = connected(&mut route, &sid, true);
                let active = route.active.as_mut().unwrap();
                active.direct.as_mut().unwrap().active = false;
                active.stats.path = MediaPath::Relay;
                active.stats.negotiating = true;
                route.on_lan(None).unwrap();
            } else {
                route.ready = true;
                route.waiting = Some(sid.clone());
                receive(&mut route, json!({"type":"started","sid":sid}));
            }
            let msg = route
                .outgoing(command(&sid, 0, Input::Release))
                .unwrap()
                .unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(msg.to_text().unwrap()).unwrap(),
                json!({"type":"input","sid":sid,"event":Input::Release})
            );
        }
    }

    #[tokio::test]
    async fn stalled_input_times_out_to_relay_without_replaying_old_commands() {
        let (events, _updates) = event_channels(8);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let packets = connected(&mut route, &sid, true);
        for _ in 0..=64 {
            assert!(
                route
                    .outgoing(command(&sid, 0, Input::Release))
                    .unwrap()
                    .is_none()
            );
        }
        assert!(!route.can_send());
        // These may be behind the pending packet in the UI's upstream FIFO.
        let queued = command(
            &sid,
            0,
            Input::Key {
                key: "c".into(),
                down: true,
            },
        );
        let end = Outbound::Signal(json!({"type":"end","sid":sid}));
        let next = timeout(Duration::from_secs(2), route.next_lan())
            .await
            .unwrap();
        assert!(next.is_none());
        let relay = route.on_lan(next).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(relay.to_text().unwrap()).unwrap(),
            json!({"type":"relay","sid":sid})
        );
        assert!(route.can_send() && packets.is_closed());
        assert!(route.outgoing(queued).unwrap().is_none());
        assert!(route.outgoing(end).unwrap().is_some());
        assert!(route.active.is_none());
    }

    fn still(sid: &str, width: u32, base: Option<u32>) -> Vec<u8> {
        let mut packet = sid.as_bytes().to_vec();
        image::codecs::jpeg::JpegEncoder::new(&mut packet)
            .encode_image(&image::RgbImage::new(width, 24))
            .unwrap();
        if let Some(id) = base {
            let mut marker = vec![0xff, 0xef, 0x00, 0x0e];
            marker.extend(crate::live::dimensions::key_marker((width, 24), id).unwrap());
            packet.splice(38..38, marker);
        }
        packet
    }

    #[tokio::test]
    async fn link_failure_and_channel_close_precede_a_pending_sample() {
        let (events, updates) = event_channels(1);
        let sample = || Update::Stats("viewer".into(), Stats::default());
        events.try_send(sample()).unwrap();
        events.try_send(Update::Failed(LOST.into())).unwrap();
        events.control.close();
        assert!(matches!(updates.recv().await, Ok(Update::Failed(_))));
        assert!(updates.recv().await.is_err());
        assert_eq!(events.try_send(sample()), Err(LOST));
    }

    #[tokio::test]
    async fn busy_ui_preserves_control_messages_and_the_last_still_frame() {
        let (events, updates) = event_channels(32);
        let sid = uuid::Uuid::new_v4().to_string();
        let decoder = Decoder::start(sid.clone(), events.clone(), false, false, false, None);
        timeout(Duration::from_secs(3), async {
            let sample = |elapsed| {
                Update::Stats(
                    sid.clone(),
                    Stats {
                        elapsed,
                        ..Stats::default()
                    },
                )
            };
            for elapsed in 1..=128 {
                events.try_send(sample(elapsed)).unwrap();
            }
            for _ in 0..32 {
                events.try_send(Update::Message(Signal::Pong)).unwrap();
            }
            events.try_send(sample(129)).unwrap();
            // The decode counter advances before publication. Wait for each
            // output slot replacement without consuming its wake permit.
            for width in [32, 48, 64] {
                decoder
                    .frames
                    .try_send(Picture {
                        bytes: still(&sid, width, None),
                        replacement: false,
                    })
                    .unwrap();
                while !matches!(
                    updates.latest.frame.lock().unwrap().as_ref(),
                    Some(Update::Image(_, image, _)) if image.size(0).width.0 == width as i32
                ) {
                    tokio::task::yield_now().await;
                }
            }
            for _ in 0..32 {
                assert!(matches!(
                    updates.recv().await,
                    Ok(Update::Message(Signal::Pong))
                ));
            }
            assert!(matches!(
                updates.recv().await,
                Ok(Update::Stats(id, stats)) if id == sid && stats.elapsed == 129
            ));
            assert!(matches!(updates.recv().await,Ok(Update::Image(id,image,_))
                if id==sid && image.size(0).width.0==64));
            assert!(updates.latest.take().is_none());
            assert!(updates.recv().now_or_never().is_none());
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn reference_ack_bypasses_ui_and_grant_end_discards_unseen_frames() {
        let (events, updates) = event_channels(8);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut route = Route::new("1234567890", &events);
        route.ready = true;
        route.waiting = Some(sid.clone());
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"same":false,"regions":true}),
        );
        route
            .incoming(Message::binary(still(&sid, 64, Some(42))))
            .unwrap();
        let reply = timeout(Duration::from_secs(2), route.next_media())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let ack: serde_json::Value = serde_json::from_str(reply.to_text().unwrap()).unwrap();
        assert_eq!(ack, json!({"type":"frame_ack","sid":sid,"base":42}));
        route.tick(&mut Default::default()).unwrap();
        receive(
            &mut route,
            json!({"type":"ended","sid":sid,"reason":"closed"}),
        );
        assert!(updates.latest.take().is_none());
        assert!(matches!(
            updates.recv().await,
            Ok(Update::Message(Signal::Started { .. }))
        ));
        assert!(matches!(
            updates.recv().await,
            Ok(Update::Message(Signal::Ended { .. }))
        ));
        let next = uuid::Uuid::new_v4().to_string();
        route.waiting = Some(next.clone());
        receive(
            &mut route,
            json!({"type":"started","sid":next,"v":2,"same":false}),
        );
        assert!(matches!(
            updates.recv().now_or_never(),
            Some(Ok(Update::Message(Signal::Started { sid, .. }))) if sid == next
        ));
        // The previous grant may have left wake permits, never a sample.
        assert!(updates.recv().now_or_never().is_none());
        route.tick(&mut Default::default()).unwrap();
        assert!(matches!(
            updates.recv().now_or_never(),
            Some(Ok(Update::Stats(id, _))) if id == next
        ));
    }

    #[tokio::test]
    async fn relay_accepts_slow_echo_and_expires_stale_measurements() {
        let (events, _updates) = event_channels(8);
        let sid = uuid::Uuid::new_v4().to_string();
        let mut route = Route::new("1234567890", &events);
        route.ready = true;
        route.waiting = Some(sid.clone());
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"same":false}),
        );
        let tick = |route: &mut Route<'_>| {
            let probe = route.tick(&mut Default::default()).unwrap().unwrap();
            let mut echo: serde_json::Value =
                serde_json::from_str(probe.to_text().unwrap()).unwrap();
            echo["type"] = json!("echo");
            echo
        };
        let slow = tick(&mut route);
        route.active.as_mut().unwrap().probes[0].1 = Instant::now() - Duration::from_millis(1200);
        let old = tick(&mut route);
        receive(&mut route, slow);
        assert!(
            route
                .active
                .as_ref()
                .unwrap()
                .stats
                .rtt_ms
                .is_some_and(|rtt| rtt >= 1200)
        );
        let fresh = tick(&mut route);
        receive(&mut route, fresh);
        let a = route.active.as_mut().unwrap();
        assert!(a.probes.is_empty());
        a.last_rtt = Some(Instant::now() - RTT_TTL);
        tick(&mut route);
        receive(&mut route, old);
        assert_eq!(route.active.as_ref().unwrap().stats.rtt_ms, None);
    }

    #[tokio::test]
    async fn host_switches_only_after_acceptance_and_never_replays_delayed_inputs() {
        let (events, updates) = event_channels(32);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let started = json!({"type":"started","sid":sid,"v":2,"same":true});
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        receive(
            &mut route,
            json!({"type":"offer","sid":sid,"same":true,"watch":false,"id":"1234567891","name":"peer"}),
        );
        receive(&mut route, started.clone());
        assert!(route.active.is_none());
        route
            .outgoing(Outbound::Signal(json!({"type":"accept","sid":sid})))
            .unwrap();
        receive(&mut route, started);
        assert!(route.active.as_ref().unwrap().stats.negotiating);
        assert!(
            route
                .outgoing(Outbound::Frame(format!("{sid}pending").into_bytes()))
                .unwrap()
                .is_none()
        );
        route
            .on_lan(Some(Notice::Connected(MediaPath::Lan)))
            .unwrap();
        while updates.control.try_recv().is_ok() {}
        let input = json!({"type":"input","sid":sid,"event":Input::Move{x:32,y:50}});
        receive(&mut route, input.clone());
        assert!(updates.control.is_empty());
        route
            .on_lan(Some(Notice::Data(input.to_string().into_bytes())))
            .unwrap();
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Move { x: 32, .. },
                ..
            }))
        ));
        let relay = route.on_lan(None).unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(relay.to_text().unwrap()).unwrap()["type"],
            "relay"
        );
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Release,
                ..
            }))
        ));
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Path(_, MediaPath::Relay))
        ));
        route
            .on_lan(Some(Notice::Data(input.to_string().into_bytes())))
            .unwrap();
        assert!(updates.control.is_empty());
        receive(&mut route, input);
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Move { .. },
                ..
            }))
        ));
        receive(
            &mut route,
            json!({"type":"ended","sid":sid,"reason":"closed"}),
        );
        assert!(route.active.is_none());
        assert!(
            route
                .outgoing(Outbound::Frame(sid.into_bytes()))
                .unwrap()
                .is_none()
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn decoder_info_requires_output_and_stays_local_to_this_viewer() {
        let (events, _updates) = event_channels(16);
        let sid = uuid::Uuid::new_v4().to_string();
        let build = || {
            Active::new(
                &sid,
                true,
                true,
                false,
                Extensions {
                    avc: true,
                    feedback: true,
                    ..Default::default()
                },
                &events,
            )
        };
        let mut a = build();
        a.stats.avc = true;
        assert_eq!(a.stats.video_status(), None);
        for mode in [VideoDecoder::D3d11, VideoDecoder::SystemMemory] {
            a.sample = Instant::now() - Duration::from_secs(1);
            let d = a.decoder.as_ref().unwrap();
            d.output.store(mode as u8, Ordering::Release);
            let mut replies = std::collections::VecDeque::new();
            a.tick(&events, &mut replies).unwrap();
            assert_eq!(a.stats.video_decoder, mode);
            let feedback = replies.pop_front().unwrap();
            let data: serde_json::Value =
                serde_json::from_str(feedback.to_text().unwrap()).unwrap();
            assert_eq!(data["type"], "feedback");
            assert_eq!(data.as_object().unwrap().len(), 6);
        }
        a.stats.avc = false;
        assert_eq!(a.stats.video_status(), None);
        assert_eq!(build().stats.video_decoder, VideoDecoder::Unknown);
    }

    #[tokio::test]
    async fn viewer_feedback_tracks_received_and_decoded_frames_without_replacing_probe() {
        let (events, _updates) = event_channels(32);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"same":false,"tailnet":true,"feedback":true}),
        );
        let a = route.active.as_mut().unwrap();
        assert!(a.direct.is_none());
        a.sample = Instant::now() - Duration::from_secs(1);
        a.bytes = 250000;
        a.frames = 25;
        a.regions = 15;
        let d = a.decoder.as_ref().unwrap();
        d.decoded.store(18, Ordering::Relaxed);
        d.micros.store(32500, Ordering::Relaxed);
        let mut replies = std::collections::VecDeque::new();
        let probe = route.tick(&mut replies).unwrap().unwrap();
        assert!(probe.to_text().unwrap().contains("probe"));
        let report = replies.pop_front().unwrap();
        let msg: serde_json::Value = serde_json::from_str(report.to_text().unwrap()).unwrap();
        assert_eq!(msg["type"], "feedback");
        assert_eq!(msg["sid"], sid);
        assert_eq!(msg["received"], 25);
        assert_eq!(msg["decoded"], 18);
        assert_eq!(msg["decode_ms"], 33);
        assert!((1800..=2000).contains(&msg["kbps"].as_u64().unwrap()));
        assert_eq!(route.active.as_ref().unwrap().stats.region_pct, Some(60));
        route.tick(&mut replies).unwrap();
        assert_eq!(route.active.as_ref().unwrap().stats.region_pct, None);
        assert!(replies.is_empty());
    }

    #[tokio::test]
    async fn tailnet_video_bypasses_relay_and_resets_measurements_on_fallback() {
        let (events, updates) = event_channels(16);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        let direct = connected(&mut route, &sid, false);
        route
            .on_lan(Some(Notice::Connected(MediaPath::Tailnet)))
            .unwrap();
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Path(_, MediaPath::Tailnet))
        ));
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Release,
                ..
            }))
        ));
        let frame = [sid.as_bytes(), b"frame"].concat();
        assert!(
            route
                .outgoing(Outbound::Frame(frame.clone()))
                .unwrap()
                .is_none()
        );
        assert_eq!(direct.try_recv().unwrap(), frame);
        let feedback = json!({"type":"feedback","sid":sid,"kbps":1000,"received":9,"decoded":8,"decode_ms":11});
        receive(&mut route, feedback.clone());
        assert!(updates.control.is_empty());
        let a = route.active.as_mut().unwrap();
        a.feedback = true;
        a.stats.kbps = 1000.;
        let mut stale = feedback.clone();
        stale["sid"] = json!("different");
        receive(&mut route, stale);
        assert!(updates.control.is_empty());
        receive(&mut route, feedback);
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Feedback { kbps: 1000, .. }))
        ));
        route.on_lan(None).unwrap();
        let stats = route.active.as_ref().unwrap().stats;
        assert_eq!(stats.path, MediaPath::Relay);
        assert_eq!(stats.kbps, 0.);
        assert!(matches!(
            route.outgoing(Outbound::Frame(frame)).unwrap(),
            Some(Message::Binary(_))
        ));
    }

    #[tokio::test]
    async fn viewer_uses_relay_for_other_accounts_and_discards_stale_end_and_echo() {
        let (events, _updates) = event_channels(32);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"same":false}),
        );
        let probe = route.tick(&mut Default::default()).unwrap().unwrap();
        let mut echo: serde_json::Value = serde_json::from_str(probe.to_text().unwrap()).unwrap();
        assert_eq!(echo["type"], "probe");
        echo["type"] = json!("echo");
        let stale = uuid::Uuid::new_v4().to_string();
        receive(
            &mut route,
            json!({"type":"ended","sid":stale,"reason":"closed"}),
        );
        receive(
            &mut route,
            json!({"type":"echo","sid":stale,"seq":echo["seq"]}),
        );
        assert!(route.active.as_ref().unwrap().stats.rtt_ms.is_none());
        receive(&mut route, echo);
        let a = route.active.as_ref().unwrap();
        assert!(a.stats.rtt_ms.is_some() && a.direct.is_none());
        route
            .outgoing(Outbound::Signal(json!({"type":"end","sid":sid})))
            .unwrap();
        assert!(route.active.is_none());
        assert!(
            route
                .outgoing(command(&sid, 0, Input::Release))
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn desktop_tools_use_typed_wss_messages_and_never_enter_the_frame_decoder() {
        let (events, updates) = event_channels(12);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(
            &mut route,
            json!({"type":"ready","id":"1234567890","tools":true}),
        );
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Message(Signal::Ready { tools: true, .. }))
        ));
        let rid = "b".repeat(32);
        receive(
            &mut route,
            json!({"type":"catalog_offer","peer":"1234567891","rid":rid}),
        );
        assert!(
            matches!(updates.control.try_recv(),Ok(Update::Catalog(crate::catalog::Event::Offer{peer,..})) if peer=="1234567891")
        );
        let large = json!({"type":"catalog_result","rid":rid,"apps":[{"id":"c".repeat(32),"name":"预览","icon":"A".repeat(6000)}]});
        receive(&mut route, large);
        assert!(
            matches!(updates.control.try_recv(),Ok(Update::Catalog(crate::catalog::Event::Result{apps,..})) if apps.len()==1)
        );
        assert!(
            route
                .incoming(Message::text(
                    json!({"type":"catalog_offer","rid":rid,"peer":"A".repeat(6000)}).to_string()
                ))
                .is_err()
        );
        receive(&mut route, json!({"type":"power_ended","reason":"busy"}));
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::Power(crate::power::Event::Ended { sid: None, .. }))
        ));
        receive(
            &mut route,
            json!({"type":"file_offer","id":"1234567891","peer":"Work","sid":sid,"name":"note.txt","size":1,"sha256":"0".repeat(64)}),
        );
        assert!(matches!(
            updates.control.try_recv(),
            Ok(Update::File(crate::transfer::Event::FileOffer {
                size: 1,
                ..
            }))
        ));
        let mut packet = b"LPF1".to_vec();
        packet.extend_from_slice(sid.as_bytes());
        packet.extend_from_slice(&0u64.to_be_bytes());
        packet.push(32);
        let wire = route
            .outgoing(Outbound::Chunk(packet.clone()))
            .unwrap()
            .unwrap();
        route.incoming(wire).unwrap();
        assert!(matches!(updates.control.try_recv(),Ok(Update::Chunk(data)) if data==packet));
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        receive(
            &mut route,
            json!({"type":"started","v":2,"same":false,"sid":sid}),
        );
        assert!(route.outgoing(Outbound::Chunk(packet)).is_err());
    }
}

#[cfg(all(
    test,
    not(debug_assertions),
    any(windows, all(target_os = "macos", feature = "macos-avc"))
))]
mod recovery_loopback;
