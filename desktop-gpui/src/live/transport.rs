//! One connection per registration. A closed connection never replays old
//! invitations or queued inputs into a new session.
use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::time::{Instant, interval, timeout};
use tokio_tungstenite::tungstenite::Message;

const LOST: &str = "实时连接已断开，正在重试";
const INVALID: &str = "实时协议异常，请检查客户端和服务端版本";
const LIMIT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(super) enum Signal {
    Ready {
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
    },
    Started {
        sid: String,
    },
    Input {
        sid: String,
        event: Input,
    },
    Ended {
        sid: Option<String>,
        reason: String,
    },
    Pong,
}

pub(super) enum Update {
    Registered(String),
    Message(Signal),
    Image(String, Arc<RenderImage>),
    HostFailure(String, String),
    Failed(String),
}

pub(super) enum Outbound {
    Signal(serde_json::Value),
    Frame(Vec<u8>),
}

fn decode(jpeg: &[u8]) -> Result<Arc<RenderImage>, String> {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1600);
    limits.max_image_height = Some(1000);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let mut rgba = reader.decode().map_err(|_| INVALID)?.into_rgba8();
    for pixel in rgba.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

pub(super) struct Link {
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

impl Link {
    pub(super) fn start(
        session: Session,
    ) -> Result<(Self, async_channel::Receiver<Update>), String> {
        let (tx, rx) = async_channel::bounded(96);
        let (events, updates) = async_channel::bounded(32);
        let (cancel, stop) = async_channel::bounded(1);
        let sink = events.clone();
        std::thread::Builder::new()
            .name("desktop-live".into())
            .spawn(move || {
                let run = || -> Result<(), String> {
                    // Blocking account requests must finish outside the Tokio runtime.
                    let id = session.register()?;
                    sink.send_blocking(Update::Registered(id.clone()))
                        .map_err(|_| LOST)?;
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| LOST)?;
                    runtime.block_on(async {
                        tokio::select! {
                            biased;
                            _=stop.recv()=>Ok(()),
                            result=serve(&session,&id,rx,&sink)=>result
                        }
                    })
                };
                if let Err(e) = run() {
                    let _ = sink.send_blocking(Update::Failed(e));
                }
            })
            .map_err(|_| "无法启动实时连接")?;
        Ok((Self { tx, events, cancel }, updates))
    }
}

async fn serve(
    session: &Session,
    local: &str,
    rx: async_channel::Receiver<Outbound>,
    sink: &async_channel::Sender<Update>,
) -> Result<(), String> {
    pump(session.open_socket().await?, local, rx, sink).await
}

async fn pump<T>(
    mut ws: tokio_tungstenite::WebSocketStream<T>,
    local: &str,
    rx: async_channel::Receiver<Outbound>,
    sink: &async_channel::Sender<Update>,
) -> Result<(), String>
where
    T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let mut beat = interval(LIMIT);
    let mut last = Instant::now();
    let mut ready = false;
    let mut viewing = None;
    let mut waiting = None;
    beat.tick().await;
    loop {
        let outgoing = tokio::select! {
            _=beat.tick()=>{
                if last.elapsed()>Duration::from_secs(16){return Err(LOST.into());}
                Message::text(r#"{"type":"ping"}"#)
            }
            cmd=rx.recv()=>match cmd.map_err(|_|LOST)?{
                Outbound::Signal(value)=>Message::text(value.to_string()),
                Outbound::Frame(bytes)=>Message::binary(bytes),
            },
            packet=ws.next()=>{
                match packet.ok_or(LOST)?.map_err(|_|LOST)?{
                    Message::Text(data) if data.len()<=4096=>{
                        let msg:Signal=serde_json::from_str(&data).map_err(|_|INVALID)?;
                        match &msg {
                            Signal::Ready{id} if !ready && id==local=>ready=true,
                            Signal::Ready{..}=>return Err(INVALID.into()),
                            _ if !ready =>return Err(INVALID.into()),
                            Signal::Pong=>{last=Instant::now();continue;}
                            Signal::Waiting{sid}=>waiting=Some(sid.clone()),
                            Signal::Started{sid} if waiting.as_ref()==Some(sid)=>viewing=waiting.take(),
                            Signal::Ended{..}=>{viewing=None;waiting=None;}
                            _=>{}
                        }
                        sink.try_send(Update::Message(msg)).map_err(|_|LOST)?;
                    }
                    Message::Binary(data) if data.len()>36=>{
                        if let Some(ref sid)=viewing && sid.as_bytes()==&data[..36] {
                            let image=decode(&data[36..])?;
                            sink.try_send(Update::Image(sid.clone(),image)).map_err(|_|LOST)?;
                        }
                    }
                    Message::Ping(_)|Message::Pong(_)=>{},
                    _=>return Err(LOST.into())
                }
                continue;
            }
        };
        timeout(LIMIT, ws.send(outgoing))
            .await
            .map_err(|_| LOST)?
            .map_err(|_| LOST)?;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in crate::live) fn test_link() -> (Link, async_channel::Receiver<Outbound>) {
        let (tx, rx) = async_channel::bounded(16);
        let (events, _) = async_channel::bounded(16);
        let (cancel, _) = async_channel::bounded(1);
        (Link { tx, events, cancel }, rx)
    }
    // Use a real pair of WebSocket codecs over memory, never a user's desktop.
    #[tokio::test]
    async fn native_viewer_receives_only_the_accepted_frame_and_sends_control() {
        use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};
        let (a, b) = tokio::io::duplex(65536);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, None).await;
        let mut server = WebSocketStream::from_raw_socket(b, Role::Server, None).await;
        let (tx, rx) = async_channel::bounded(2);
        let (events, updates) = async_channel::bounded(8);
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
            assert!(matches!(updates.recv().await,Ok(Update::Image(actual,image)) if actual==sid && image.size(0).width.0==120));
            tx.send(Outbound::Signal(json!({"type":"input","sid":sid,"event":Input::Release}))).await.unwrap();
            let message=server.next().await.unwrap().unwrap().into_text().unwrap();
            let value:serde_json::Value=serde_json::from_str(&message).unwrap();
            assert_eq!(value["event"]["kind"],"release");
            assert_eq!(value["sid"],sid);
            server.close(None).await.unwrap();
            assert!(task.await.unwrap().is_err());
        }).await.unwrap();
    }

    #[test]
    fn decoder_guards_dimensions_and_jpeg_format() {
        let mut data = Vec::new();
        for width in [128, 1601] {
            data.clear();
            image::codecs::jpeg::JpegEncoder::new(&mut data)
                .encode_image(&image::RgbImage::new(width, 48))
                .unwrap();
            assert_eq!(decode(&data).is_ok(), width == 128);
        }
        assert!(decode(b"broken").is_err());
    }
}
