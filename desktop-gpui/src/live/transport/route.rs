//! WSS always owns the grant. Only an active, accepted same-account pair
//! may switch its media and input to the ephemeral, authenticated LAN path.
use super::*;
use crate::live::lan::{self, Notice};
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::{mpsc, oneshot};

type Reply = Result<Option<Message>, String>;
type Events = async_channel::Sender<Update>;

struct Direct {
    task: tokio::task::JoinHandle<()>,
    peer: Option<oneshot::Sender<(String, Vec<String>)>>,
    events: mpsc::Receiver<Notice>,
    send: mpsc::Sender<Vec<u8>>,
    active: bool,
    previous: (u64, u64),
}

impl Direct {
    fn start(viewer: bool) -> Self {
        let (notices, events) = mpsc::channel(16);
        let (peer, params) = oneshot::channel();
        let (send, outbound) = mpsc::channel(if viewer { 64 } else { 2 });
        let task = tokio::spawn(async move {
            // The notice channel closes on failure. WSS stays connected.
            let _ = lan::run(viewer, notices, params, outbound).await;
        });
        Self {
            task,
            peer: Some(peer),
            events,
            send,
            active: false,
            previous: (0, 0),
        }
    }
}
impl Drop for Direct {
    fn drop(&mut self) {
        self.task.abort();
    }
}

// Keep just the newest encoded frame. Decoding must not suspend mouse input,
// heartbeats or a revocation event on the socket's single-threaded runtime.
struct Decoder {
    frames: async_channel::Sender<Vec<u8>>,
    micros: Arc<AtomicU32>,
    decoded: Arc<AtomicU32>,
}
impl Decoder {
    fn start(sid: String, sink: Events) -> Self {
        let (frames, rx) = async_channel::bounded::<Vec<u8>>(1);
        let micros = Arc::new(AtomicU32::new(0));
        let decoded = Arc::new(AtomicU32::new(0));
        let cost = micros.clone();
        let count = decoded.clone();
        tokio::spawn(async move {
            while let Ok(packet) = rx.recv().await {
                if rx.is_closed() {
                    break;
                }
                let start = Instant::now();
                let result = tokio::task::spawn_blocking(move || decode(&packet[36..])).await;
                if rx.is_closed() {
                    break;
                }
                let Ok(Ok(image)) = result else {
                    let _ = sink
                        .send(Update::HostFailure(sid.clone(), "无法解码远程画面".into()))
                        .await;
                    break;
                };
                cost.store(
                    start.elapsed().as_micros().min(u32::MAX as u128) as u32,
                    Ordering::Relaxed,
                );
                if sink.len() > 2 {
                    continue;
                }
                if sink.send(Update::Image(sid.clone(), image)).await.is_err() {
                    break;
                }
                count.fetch_add(1, Ordering::Relaxed);
            }
        });
        Self {
            frames,
            micros,
            decoded,
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.frames.close();
    }
}

struct Active {
    sid: String,
    modern: bool,
    decoder: Option<Decoder>,
    direct: Option<Direct>,
    start: Instant,
    sample: Instant,
    bytes: u64,
    stats: Stats,
    probe: Option<(u32, Instant)>,
}

impl Active {
    fn new(sid: &str, viewer: bool, modern: bool, same: bool, sink: &Events) -> Self {
        let direct = (modern && same).then(|| Direct::start(viewer));
        let stats = Stats {
            negotiating: direct.is_some(),
            ..Stats::default()
        };
        Self {
            sid: sid.into(),
            modern,
            direct,
            stats,
            decoder: viewer.then(|| Decoder::start(sid.into(), sink.clone())),
            start: Instant::now(),
            sample: Instant::now(),
            bytes: 0,
            probe: None,
        }
    }
    fn video(&mut self, data: Vec<u8>) -> Reply {
        if let Some(ref d) = self.decoder
            && data.len() > 36
            && data[..36] == *self.sid.as_bytes()
        {
            self.bytes += data.len() as u64;
            d.frames.force_send(data).map_err(|_| INVALID)?;
        }
        Ok(None)
    }
    fn fallback(&mut self, sink: &Events, notify: bool) -> Reply {
        let Some(conn) = self.direct.take() else {
            return Ok(None);
        };
        self.stats.lan = false;
        self.stats.negotiating = false;
        self.stats.loss = None;
        self.stats.rtt_ms = None;
        if conn.active && self.decoder.is_none() {
            forward(
                sink,
                Signal::Input {
                    sid: self.sid.clone(),
                    event: Input::Release,
                },
            )?;
        }
        if notify {
            return Ok(Some(Message::text(
                json!({"type":"relay","sid":self.sid}).to_string(),
            )));
        }
        Ok(None)
    }
    fn tick(&mut self, sink: &Events) -> Reply {
        let Some(d) = &self.decoder else {
            return Ok(None);
        };
        let dt = self.sample.elapsed().as_secs_f32().max(0.01);
        self.stats.elapsed = self.start.elapsed().as_secs();
        self.stats.kbps = self.bytes as f32 * 0.008 / dt;
        self.stats.fps = d.decoded.swap(0, Ordering::Relaxed) as f32 / dt;
        self.stats.decode_ms = d.micros.load(Ordering::Relaxed) as f32 / 1000.;
        self.bytes = 0;
        self.sample = Instant::now();
        let _ = sink.try_send(Update::Stats(self.sid.clone(), self.stats));
        if self.modern && !self.stats.lan {
            let seq = self.start.elapsed().as_millis() as u32;
            self.probe = Some((seq, Instant::now()));
            return Ok(Some(Message::text(
                json!({"type":"probe","sid":self.sid,"seq":seq}).to_string(),
            )));
        }
        Ok(None)
    }
}

fn forward(sink: &Events, msg: Signal) -> Reply {
    sink.try_send(Update::Message(msg)).map_err(|_| LOST)?;
    Ok(None)
}

pub(super) struct Route<'a> {
    local: &'a str,
    sink: &'a Events,
    ready: bool,
    last: Instant,
    waiting: Option<String>,
    offered: Option<(String, bool)>,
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
            waiting: None,
            offered: None,
            accepted: false,
            active: None,
        }
    }

    pub(super) async fn next_lan(&mut self) -> Option<Notice> {
        match self.active.as_mut().and_then(|a| a.direct.as_mut()) {
            Some(lan) => lan.events.recv().await,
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
            Some(Notice::Candidates { cert, addrs }) => {
                return Ok(Some(Message::text(
                    json!({"type":"lan","sid":a.sid,"cert":cert,"addrs":addrs}).to_string(),
                )));
            }
            Some(Notice::Connected) => {
                d.active = true;
                a.probe = None;
                a.stats.lan = true;
                a.stats.negotiating = false;
                if a.decoder.is_none() {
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
                if sent > 0 {
                    a.stats.loss = Some((100. * lost as f32 / sent as f32).min(100.));
                }
            }
            Some(Notice::Data(packet)) if d.active => {
                if a.decoder.is_some() {
                    return a.video(packet);
                }
                // A raw LAN datagram can never start, accept or modify a grant.
                if packet.len() <= 1024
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
    pub(super) fn tick(&mut self) -> Reply {
        if self.last.elapsed() > Duration::from_secs(16) {
            return Err(LOST.into());
        }
        if let Some(a) = self.active.as_mut() {
            a.tick(self.sink)
        } else {
            Ok(None)
        }
    }
    pub(super) fn outgoing(&mut self, msg: Outbound) -> Reply {
        match msg {
            Outbound::Signal(value) => {
                let sid = value["sid"].as_str();
                match value["type"].as_str() {
                    Some("accept") => {
                        self.accepted = self
                            .offered
                            .as_ref()
                            .is_some_and(|(id, _)| Some(id.as_str()) == sid)
                    }
                    Some("end") => {
                        if self
                            .active
                            .as_ref()
                            .is_some_and(|a| Some(a.sid.as_str()) == sid)
                        {
                            self.active = None;
                        }
                        self.accepted = false;
                    }
                    Some("input") => {
                        let Some(a) = &mut self.active else {
                            return Ok(None);
                        };
                        if Some(a.sid.as_str()) != sid || a.decoder.is_none() {
                            return Ok(None);
                        }
                        if let Some(d) = &a.direct
                            && d.active
                        {
                            if d.send.try_send(value.to_string().into_bytes()).is_err() {
                                return a.fallback(self.sink, true);
                            }
                            return Ok(None);
                        }
                    }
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
            Outbound::Frame(bytes) => {
                let Some(a) = &mut self.active else {
                    return Ok(None);
                };
                if a.decoder.is_some() || !bytes.starts_with(a.sid.as_bytes()) {
                    return Ok(None);
                }
                if let Some(d) = &a.direct
                    && d.active
                {
                    match d.send.try_send(bytes) {
                        Ok(()) | Err(mpsc::error::TrySendError::Full(_)) => return Ok(None),
                        Err(_) => return a.fallback(self.sink, true),
                    }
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
                    self.sink
                        .try_send(Update::Catalog(event))
                        .map_err(|_| LOST)?;
                    return Ok(None);
                }
                if self.ready && (tag.kind.starts_with("file_") || tag.kind.starts_with("power_")) {
                    let message = if tag.kind.starts_with("file_") {
                        Update::File(serde_json::from_str(&data).map_err(|_| INVALID)?)
                    } else {
                        Update::Power(serde_json::from_str(&data).map_err(|_| INVALID)?)
                    };
                    self.sink.try_send(message).map_err(|_| LOST)?;
                    return Ok(None);
                }
                let msg: Signal = serde_json::from_str(&data).map_err(|_| INVALID)?;
                match &msg {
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
                    Signal::Offer { sid, same, .. } => {
                        self.offered = Some((sid.clone(), *same));
                        self.accepted = false;
                    }
                    Signal::Started { sid, v, same } => {
                        let viewer = self.waiting.as_ref() == Some(sid);
                        let host =
                            self.accepted && self.offered.as_ref().is_some_and(|(id, _)| id == sid);
                        if (!viewer && !host)
                            || self.active.is_some()
                            || sid.len() != 36
                            || uuid::Uuid::parse_str(sid).is_err()
                        {
                            return Ok(None);
                        }
                        let same =
                            *same && (viewer || self.offered.as_ref().is_some_and(|(_, s)| *s));
                        self.active = Some(Active::new(sid, viewer, *v == 2, same, self.sink));
                        self.accepted = false;
                        self.offered = None;
                        self.waiting = None;
                    }
                    Signal::Ended { sid: Some(id), .. } => {
                        if self.active.as_ref().is_some_and(|a| &a.sid == id) {
                            self.active = None;
                        }
                        if self.waiting.as_ref() == Some(id) {
                            self.waiting = None;
                        }
                        if self.offered.as_ref().is_some_and(|(s, _)| s == id) {
                            self.offered = None;
                            self.accepted = false;
                        }
                    }
                    Signal::Lan { sid, cert, addrs } => {
                        if let Some(a) = &mut self.active
                            && &a.sid == sid
                            && let Some(tx) = a.direct.as_mut().and_then(|d| d.peer.take())
                        {
                            let _ = tx.send((cert.clone(), addrs.clone()));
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
                    Signal::Input { sid, .. } => {
                        if !self
                            .active
                            .as_ref()
                            .is_some_and(|a| &a.sid == sid && a.decoder.is_none() && !a.stats.lan)
                        {
                            return Ok(None);
                        }
                    }
                    Signal::Probe { sid, seq } => {
                        if self
                            .active
                            .as_ref()
                            .is_some_and(|a| a.modern && a.decoder.is_none() && &a.sid == sid)
                        {
                            return Ok(Some(Message::text(
                                json!({"type":"echo","sid":sid,"seq":seq}).to_string(),
                            )));
                        }
                        return Ok(None);
                    }
                    Signal::Echo { sid, seq } => {
                        if let Some(a) = &mut self.active
                            && &a.sid == sid
                            && let Some((expected, t)) = a.probe
                            && expected == *seq
                        {
                            a.stats.rtt_ms = Some(t.elapsed().as_millis() as u32);
                            a.probe = None;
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
                self.sink
                    .try_send(Update::Chunk(data.to_vec()))
                    .map_err(|_| LOST)?;
                Ok(None)
            }
            Message::Binary(data) if data.len() > 36 => {
                if let Some(a) = &mut self.active
                    && !a.stats.lan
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

    fn receive(route: &mut Route<'_>, signal: serde_json::Value) -> Option<Message> {
        route.incoming(Message::text(signal.to_string())).unwrap()
    }

    #[tokio::test]
    async fn host_switches_only_after_acceptance_and_never_replays_delayed_inputs() {
        let (events, updates) = async_channel::bounded(32);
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
        route.on_lan(Some(Notice::Connected)).unwrap();
        while updates.try_recv().is_ok() {}
        let input = json!({"type":"input","sid":sid,"event":Input::Move{x:32,y:50}});
        receive(&mut route, input.clone());
        assert!(updates.is_empty());
        route
            .on_lan(Some(Notice::Data(input.to_string().into_bytes())))
            .unwrap();
        assert!(matches!(
            updates.try_recv(),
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
            updates.try_recv(),
            Ok(Update::Message(Signal::Input {
                event: Input::Release,
                ..
            }))
        ));
        route
            .on_lan(Some(Notice::Data(input.to_string().into_bytes())))
            .unwrap();
        assert!(updates.is_empty());
        receive(&mut route, input);
        assert!(matches!(
            updates.try_recv(),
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

    #[tokio::test]
    async fn viewer_uses_relay_for_other_accounts_and_discards_stale_end_and_echo() {
        let (events, _updates) = async_channel::bounded(32);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(&mut route, json!({"type":"ready","id":"1234567890"}));
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        receive(
            &mut route,
            json!({"type":"started","sid":sid,"v":2,"same":false}),
        );
        let probe = route.tick().unwrap().unwrap();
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
                .outgoing(Outbound::Signal(
                    json!({"type":"input","sid":sid,"event":Input::Release})
                ))
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn desktop_tools_use_typed_wss_messages_and_never_enter_the_frame_decoder() {
        let (events, updates) = async_channel::bounded(12);
        let mut route = Route::new("1234567890", &events);
        let sid = uuid::Uuid::new_v4().to_string();
        receive(
            &mut route,
            json!({"type":"ready","id":"1234567890","tools":true}),
        );
        assert!(matches!(
            updates.try_recv(),
            Ok(Update::Message(Signal::Ready { tools: true, .. }))
        ));
        let rid = "b".repeat(32);
        receive(
            &mut route,
            json!({"type":"catalog_offer","peer":"1234567891","rid":rid}),
        );
        assert!(
            matches!(updates.try_recv(),Ok(Update::Catalog(crate::catalog::Event::Offer{peer,..})) if peer=="1234567891")
        );
        let large = json!({"type":"catalog_result","rid":rid,"apps":[{"id":"c".repeat(32),"name":"预览","icon":"A".repeat(6000)}]});
        receive(&mut route, large);
        assert!(
            matches!(updates.try_recv(),Ok(Update::Catalog(crate::catalog::Event::Result{apps,..})) if apps.len()==1)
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
            updates.try_recv(),
            Ok(Update::Power(crate::power::Event::Ended { sid: None, .. }))
        ));
        receive(
            &mut route,
            json!({"type":"file_offer","id":"1234567891","peer":"Work","sid":sid,"name":"note.txt","size":1,"sha256":"0".repeat(64)}),
        );
        assert!(matches!(
            updates.try_recv(),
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
        assert!(matches!(updates.try_recv(),Ok(Update::Chunk(data)) if data==packet));
        receive(&mut route, json!({"type":"waiting","sid":sid}));
        receive(
            &mut route,
            json!({"type":"started","v":2,"same":false,"sid":sid}),
        );
        assert!(route.outgoing(Outbound::Chunk(packet)).is_err());
    }
}
