//! One connection per registration. A closed connection never replays old
//! invitations or queued inputs into a new session.
use super::*;
pub(super) mod regions;
mod route;
use futures_util::{SinkExt, StreamExt};
use route::Route;
use tokio::time::{Instant, interval, timeout};
use tokio_tungstenite::tungstenite::Message;

const LOST: &str = "实时连接已断开，正在重试";
const INVALID: &str = "实时协议异常，请检查客户端和服务端版本";
const LIMIT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum Signal {
    Ready {
        #[serde(default)]
        tools: bool,
        #[serde(default)]
        catalog: bool,
        id: String,
    },
    Waiting {
        sid: String,
    },
    Offer {
        sid: String,
        id: String,
        name: String,
        same: bool,
        watch: bool,
        #[serde(flatten)]
        mobile: MobileGrant,
    },
    Started {
        sid: String,
        #[serde(default)]
        v: u8,
        #[serde(default)]
        regions: bool,
        #[serde(default)]
        atlas: bool,
        #[serde(default)]
        tailnet: bool,
        #[serde(default)]
        feedback: bool,
        #[serde(default)]
        avc: bool,
        #[serde(default)]
        avc_recovery: bool,
        #[serde(default)]
        same: bool,
        #[serde(flatten)]
        mobile: MobileGrant,
    },
    AvcRefresh {
        sid: String,
    },
    AvcStop {
        sid: String,
    },
    Feedback {
        sid: String,
        kbps: u32,
        received: u16,
        decoded: u16,
        decode_ms: u16,
        // Locally matched probes only. Never accept this hint from the peer.
        #[serde(skip)]
        delayed_at: Option<Instant>,
    },
    FrameAck {
        sid: String,
        base: u32,
    },
    Profile {
        sid: String,
        #[serde(flatten)]
        settings: Profile,
    },
    Lan {
        sid: String,
        cert: String,
        addrs: Vec<String>,
    },
    MobileConnected {
        sid: String,
    },
    Relay {
        sid: String,
    },
    Probe {
        sid: String,
        seq: u32,
    },
    Echo {
        sid: String,
        seq: u32,
    },
    Input {
        sid: String,
        event: Input,
    },
    Text {
        sid: String,
        text: String,
    },
    Ended {
        sid: Option<String>,
        reason: String,
    },
    App {
        sid: String,
        app: String,
    },
    AppResult {
        sid: String,
        app: String,
        ok: bool,
    },
    Pong,
}

pub(super) enum Update {
    Registered(String),
    File(crate::transfer::Event),
    Chunk(Vec<u8>),
    Power(crate::power::Event),
    Catalog(crate::catalog::Event),
    Stats(String, Stats),
    RelayPressure(String, RelayPressure, Instant),
    Message(Signal),
    MobilePreview(String),
    Path(String, MediaPath),
    InputReset(String, u64),
    Image(String, Arc<RenderImage>, Option<(u32, u32)>),
    #[cfg(all(windows, target_arch = "x86_64"))]
    Fitted(
        String,
        Arc<RenderImage>,
        Arc<RenderImage>,
        Option<(u32, u32)>,
    ),
    HostFailure(String, String),
    Failed(String),
}

// Decoding must not fill the FIFO used for grants, input, or revocation.
// Only a fully decoded picture may replace another. Notify retains one permit
// while the window is busy, so a single final still survives without polling.
#[derive(Default)]
struct Latest {
    #[cfg(all(windows, target_arch = "x86_64"))]
    viewport: Arc<fit::Viewport>,
    frame: std::sync::Mutex<Option<Update>>,
    ready: tokio::sync::Notify,
    // A busy window only needs the latest sample. Use a separate permit
    // so a statistics update cannot consume the wake for a final still.
    stats: std::sync::Mutex<Option<Update>>,
    stats_ready: tokio::sync::Notify,
}

impl Latest {
    fn take(&self) -> Option<Update> {
        self.frame.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn take_stats(&self) -> Option<Update> {
        self.stats.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

#[derive(Clone)]
struct Events {
    control: async_channel::Sender<Update>,
    latest: Arc<Latest>,
}

impl Events {
    fn try_send(&self, event: Update) -> Result<(), &'static str> {
        if matches!(event, Update::Stats(..)) {
            if self.control.is_closed() {
                return Err(LOST);
            }
            *self.latest.stats.lock().unwrap_or_else(|e| e.into_inner()) = Some(event);
            self.latest.stats_ready.notify_one();
            return Ok(());
        }
        self.control.try_send(event).map_err(|_| LOST)
    }
}

pub(super) struct Updates {
    control: async_channel::Receiver<Update>,
    latest: Arc<Latest>,
}

impl Updates {
    pub(super) async fn recv(&self) -> Result<Update, async_channel::RecvError> {
        loop {
            tokio::select! {
                biased;
                event = self.control.recv() => return event,
                _ = self.latest.stats_ready.notified() => {
                    if let Some(stats) = self.latest.take_stats() {
                        return Ok(stats);
                    }
                }
                _ = self.latest.ready.notified() => {
                    // Ending a grant can clear the picture after the wake.
                    if let Some(image) = self.latest.take() {
                        return Ok(image);
                    }
                }
            }
        }
    }
}

fn event_channels(capacity: usize) -> (Events, Updates) {
    let (tx, rx) = async_channel::bounded(capacity);
    let latest = Arc::new(Latest::default());
    (
        Events {
            control: tx,
            latest: latest.clone(),
        },
        Updates {
            control: rx,
            latest,
        },
    )
}

pub(super) enum Outbound {
    Signal(serde_json::Value),
    // Local epochs invalidate queued gestures on a path change. Never
    // include the epoch in either the QUIC or relay wire format.
    Input {
        sid: String,
        epoch: u64,
        event: Input,
    },
    Frame(Vec<u8>),
    Preview(Vec<u8>),
    Chunk(Vec<u8>),
}

fn decode(jpeg: &[u8]) -> Result<Arc<RenderImage>, String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(3840);
    limits.max_image_height = Some(2160);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut rgba = reader.decode().map_err(|_| INVALID)?.into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

pub(super) struct Link {
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub(super) viewport: Arc<fit::Viewport>,
    pub(super) tx: async_channel::Sender<Outbound>,
    pub(super) events: async_channel::Sender<Update>,
    cancel: async_channel::Sender<()>,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.cancel.close();
        self.tx.close();
        self.events.close();
    }
}

// Runs only on the dedicated link thread. Runtime::drop joins blocking
// tasks, including a decoder that may still be inside a driver call.
// Publish a link failure before that wait so the window can end the grant
// and start a fresh registration with its own update channels.
fn run_link<F>(sink: &Events, registration: Result<String, String>, serve: impl FnOnce(String) -> F)
where
    F: Future<Output = Result<(), String>>,
{
    let failed = |error| {
        let _ = sink.control.send_blocking(Update::Failed(error));
    };
    let id = match registration {
        Ok(id) => id,
        Err(error) => return failed(error),
    };
    if sink
        .control
        .send_blocking(Update::Registered(id.clone()))
        .is_err()
    {
        return;
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return failed(LOST.into()),
    };
    if let Err(error) = runtime.block_on(serve(id)) {
        failed(error);
    }
}

impl Link {
    pub(super) fn start(session: Session) -> Result<(Self, Updates), String> {
        let (tx, rx) = async_channel::bounded(96);
        let (sink, updates) = event_channels(32);
        let (cancel, stop) = async_channel::bounded(1);
        let events = sink.control.clone();
        std::thread::Builder::new()
            .name("desktop-live".into())
            .spawn(move || {
                // Blocking account requests must finish outside the Tokio runtime.
                let sink = &sink;
                run_link(sink, session.register(), |id| async move {
                    tokio::select! {
                        biased;
                        _=stop.recv()=>Ok(()),
                        result=serve(&session,&id,rx,sink)=>result
                    }
                });
            })
            .map_err(|_| "无法启动实时连接")?;
        Ok((
            Self {
                #[cfg(all(windows, target_arch = "x86_64"))]
                viewport: updates.latest.viewport.clone(),
                tx,
                events,
                cancel,
            },
            updates,
        ))
    }
}

async fn serve(
    session: &Session,
    local: &str,
    rx: async_channel::Receiver<Outbound>,
    sink: &Events,
) -> Result<(), String> {
    pump(session.open_socket().await?, local, rx, sink).await
}

async fn pump<T>(
    ws: tokio_tungstenite::WebSocketStream<T>,
    local: &str,
    rx: async_channel::Receiver<Outbound>,
    sink: &Events,
) -> Result<(), String>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut timer = interval(Duration::from_secs(1));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    timer.tick().await;
    let mut heartbeat = interval(Duration::from_secs(5));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    heartbeat.tick().await;
    let mut route = Route::new(local, sink);
    let (mut writer, mut reader) = ws.split();
    let mut replies = std::collections::VecDeque::new();
    loop {
        let can_send = route.can_send();
        let outgoing = if let Some(reply) = replies.pop_front() {
            Some(reply)
        } else {
            tokio::select! {
                _=timer.tick()=>route.tick(&mut replies)?,
                _=heartbeat.tick()=>Some(Message::text(r#"{"type":"ping"}"#)),
                cmd=rx.recv(), if can_send=>{
                    // A failed control enqueue revokes the link. async-channel
                    // still returns queued keys on close, even to a waiting recv.
                    if rx.is_closed() {
                        return Err(LOST.into());
                    }
                    route.outgoing(cmd.map_err(|_|LOST)?)?
                },
                event=route.next_media()=>event?,
                packet=reader.next()=>route.incoming(packet.ok_or(LOST)?.map_err(|_|LOST)?)?,
            }
        };
        if let Some(message) = outgoing {
            // Never restart a partially written WebSocket frame. Keep the read
            // half running during large uploads: a slow relay must not block
            // remote input, revocation, frame acknowledgements or hangup.
            let binary = message.is_binary();
            let send = timeout(LIMIT, writer.send(message));
            tokio::pin!(send);
            loop {
                let reply = tokio::select! {
                    biased;
                    sent=&mut send=>{
                        sent.map_err(|_|LOST)?.map_err(|_|LOST)?;
                        break;
                    }
                    packet=reader.next(),if binary=>{
                        route.incoming(packet.ok_or(LOST)?.map_err(|_|LOST)?)?
                    }
                    // A slow preview upload must not hold up LAN activation.
                    event=route.next_media(),if binary && route.negotiating_mobile_host()=>event?,
                };
                if let Some(reply) = reply {
                    if replies.len() >= 16 {
                        return Err(LOST.into());
                    }
                    replies.push_back(reply);
                }
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in crate::live) fn test_link() -> (Link, async_channel::Receiver<Outbound>) {
        let (tx, rx) = async_channel::bounded(16);
        let (events, _) = async_channel::bounded(16);
        let (cancel, _) = async_channel::bounded(1);
        (
            Link {
                #[cfg(all(windows, target_arch = "x86_64"))]
                viewport: Default::default(),
                tx,
                events,
                cancel,
            },
            rx,
        )
    }
    #[test]
    fn registration_failure_reports_once_and_cancellation_stays_quiet() {
        let (events, updates) = event_channels(4);
        run_link(&events, Err(INVALID.into()), |_| std::future::ready(Ok(())));
        assert!(matches!(updates.control.try_recv(), Ok(Update::Failed(e)) if e == INVALID));
        assert!(updates.control.is_empty());

        let (events, updates) = event_channels(4);
        run_link(&events, Ok("next".into()), |_| std::future::ready(Ok(())));
        assert!(matches!(updates.control.try_recv(), Ok(Update::Registered(id)) if id == "next"));
        assert!(updates.control.is_empty());
    }

    #[tokio::test]
    async fn link_failure_precedes_blocking_decoder_shutdown() {
        let (events, updates) = event_channels(4);
        let (release, latch) = std::sync::mpsc::channel::<()>();
        let link = std::thread::spawn(move || {
            run_link(&events, Ok("old".into()), |_| async move {
                let (started, ready) = tokio::sync::oneshot::channel();
                let _decoder = tokio::task::spawn_blocking(move || {
                    let _ = started.send(());
                    let _ = latch.recv();
                });
                ready.await.unwrap();
                Err(LOST.into())
            });
        });

        let registered = timeout(LIMIT, updates.recv()).await;
        let failure = timeout(LIMIT, updates.recv()).await;
        let waiting = !link.is_finished();
        // Always release before assertions, including on a failed timeout.
        let _ = release.send(());
        tokio::task::spawn_blocking(move || link.join().unwrap())
            .await
            .unwrap();
        assert!(matches!(registered, Ok(Ok(Update::Registered(id))) if id == "old"));
        assert!(matches!(failure, Ok(Ok(Update::Failed(e))) if e == LOST));
        assert!(waiting);
        assert!(updates.recv().await.is_err());
    }

    // Use a real pair of WebSocket codecs over memory, never a user's desktop.
    #[tokio::test]
    async fn native_viewer_receives_only_the_accepted_frame_and_sends_control() {
        viewer_until_disconnect(false).await;
    }

    #[tokio::test]
    async fn overflowing_a_release_revokes_queued_key_presses() {
        viewer_until_disconnect(true).await;
    }

    async fn viewer_until_disconnect(overflow: bool) {
        use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};
        let (a, b) = tokio::io::duplex(65536);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        let (link, rx) = test_link();
        let (events, updates) = event_channels(8);
        let id = "1234567890";
        let sid = uuid::Uuid::new_v4().to_string();
        let task = tokio::spawn(async move { pump(client, id, rx, &events).await });
        let mut frame = sid.as_bytes().to_vec();
        image::codecs::jpeg::JpegEncoder::new(&mut frame)
            .encode_image(&image::RgbImage::new(120, 90))
            .unwrap();
        server
            .send(Message::text(json!({"type":"ready","id":id}).to_string()))
            .await
            .unwrap();
        server.send(Message::binary(frame.clone())).await.unwrap();
        for kind in ["waiting", "started"] {
            server
                .send(Message::text(json!({"type":kind,"sid":sid}).to_string()))
                .await
                .unwrap();
        }
        server.send(Message::binary(frame)).await.unwrap();
        timeout(Duration::from_secs(3),async{
            for _ in 0..3{
                assert!(matches!(updates.recv().await,Ok(Update::Message(_))));
            }
            assert!(matches!(updates.recv().await,Ok(Update::Image(actual,image,_)) if actual==sid && image.size(0).width.0==120));
            let capacity = link.tx.capacity().unwrap();
            let live = Live { link: Some(link), phase: Phase::Viewing, sid: sid.clone(), ..Default::default() };
            live.send_input(Input::Release);
            let message=server.next().await.unwrap().unwrap().into_text().unwrap();
            let value:serde_json::Value=serde_json::from_str(&message).unwrap();
            assert_eq!(value["event"]["kind"],"release");
            assert_eq!(value["sid"],sid);
            if !overflow {
                server.close(None).await.unwrap();
                assert!(task.await.unwrap().is_err());
                return;
            }
            // The single-threaded pump cannot run during this burst. The final
            // release overflows the link and must revoke the queued key presses.
            for _ in 0..capacity {
                live.send_input(Input::Key { key: "a".into(), down: true });
            }
            live.send_input(Input::Release);
            assert_eq!(task.await.unwrap(), Err(LOST.into()));
            assert!(!matches!(server.next().await, Some(Ok(Message::Text(_)))));
        }).await.unwrap();
    }

    #[tokio::test]
    async fn relay_upload_does_not_delay_input_or_session_revocation() {
        use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};
        timeout(Duration::from_secs(3),async{
            let (a,b)=tokio::io::duplex(4096);
            let client=WebSocketStream::from_raw_socket(a,Role::Client,None).await;
            let mut server=WebSocketStream::from_raw_socket(b,Role::Server,None).await;
            let (tx,rx)=async_channel::bounded(4);
            let (sink,updates)=event_channels(8);
            let id="1234567890";
            let sid=uuid::Uuid::new_v4().to_string();
            let task=tokio::spawn(async move {pump(client,id,rx,&sink).await});
            for value in [
               json!({"type":"ready","id":id}),
               json!({"type":"offer","id":"1234567891","sid":sid,"same":false,"watch":false,"name":"peer"})
            ] {
               server.send(Message::text(value.to_string())).await.unwrap();
               updates.recv().await.unwrap();
            }
            tx.send(Outbound::Signal(json!({"type":"accept","sid":sid}))).await.unwrap();
            assert!(server.next().await.unwrap().unwrap().is_text());
            server.send(Message::text(json!({"type":"started","v":2,"same":false,"sid":sid}).to_string())).await.unwrap();
            assert!(matches!(updates.recv().await.unwrap(),Update::Message(Signal::Started{..})));
            let mut frame=sid.as_bytes().to_vec();
            frame.resize(512*1024,1);
            tx.send(Outbound::Frame(frame)).await.unwrap();
            // The pending write cannot complete until this test reads the frame.
            while !tx.is_empty(){tokio::task::yield_now().await;}
            server.send(Message::text(json!({"type":"input","sid":sid,"event":Input::Release}).to_string())).await.unwrap();
            server.send(Message::text(json!({"type":"ended","sid":sid,"reason":"closed"}).to_string())).await.unwrap();
            assert!(matches!(updates.recv().await.unwrap(),Update::Message(Signal::Input{..})));
            assert!(matches!(updates.recv().await.unwrap(),Update::Message(Signal::Ended{..})));
            assert_eq!(server.next().await.unwrap().unwrap().len(),512*1024);
            server.close(None).await.unwrap();
            assert!(task.await.unwrap().is_err());
        }).await.unwrap();
    }

    #[test]
    fn decoder_guards_dimensions_and_jpeg_format() {
        let mut data = Vec::new();
        for width in [128, 1920, 3841] {
            data.clear();
            image::codecs::jpeg::JpegEncoder::new(&mut data)
                .encode_image(&image::RgbImage::new(width, 48))
                .unwrap();
            assert_eq!(decode(&data).is_ok(), width <= 3840);
        }
        assert!(decode(b"broken").is_err());
    }
}
