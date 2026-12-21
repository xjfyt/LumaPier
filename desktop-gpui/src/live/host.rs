//! A grant owns the capture thread. Closing the grant discards queued input,
//! releases held keys and prevents delivery of additional frames.
use super::*;
#[cfg(any(windows, target_os = "macos"))]
use std::time::Instant;

#[cfg(target_os = "macos")]
use super::macos::Host;
#[cfg(windows)]
use super::windows::Host;

pub(super) struct Grant(async_channel::Sender<Input>);

impl Grant {
    pub(super) fn deliver(&self, event: Input) -> bool {
        self.0.try_send(event).is_ok()
    }
    pub(super) fn start(sid: String, watch: bool, link: &Link) -> Result<Self, String> {
        let (tx, rx) = async_channel::bounded(96);
        let output = link.tx.clone();
        let events = link.events.clone();
        std::thread::Builder::new()
            .name("shared-desktop".into())
            .spawn(move || {
                if let Err(error) = stream(&sid, watch, rx, output) {
                    let _ = events.send_blocking(Update::HostFailure(sid, error));
                }
            })
            .map_err(|_| "无法启动屏幕共享")?;
        Ok(Self(tx))
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn stream(
    _: &str,
    _: bool,
    _: async_channel::Receiver<Input>,
    _: async_channel::Sender<Outbound>,
) -> Result<(), String> {
    Err("当前系统仅支持发起连接".into())
}

#[cfg(any(windows, target_os = "macos"))]
fn stream(
    sid: &str,
    watch: bool,
    rx: async_channel::Receiver<Input>,
    out: async_channel::Sender<Outbound>,
) -> Result<(), String> {
    let mut host = Host::new(watch)?;
    let mut next = Instant::now();
    let mut previous = None;
    let mut last_sent = Instant::now();
    while !rx.is_closed() && !out.is_closed() {
        while let Ok(event) = rx.try_recv() {
            if rx.is_closed() || out.is_closed() {
                return Ok(());
            }
            if !watch {
                host.input(&event)?
            }
        }
        if Instant::now() < next || !out.is_empty() {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }
        next = Instant::now() + Duration::from_millis(83);
        let rgb = host.frame()?;
        // A slow viewer can cause the relay to drop a video frame. Periodically
        // resend even a still image so the final desktop cannot remain stale.
        if previous.as_ref() == Some(&rgb) && last_sent.elapsed() < Duration::from_secs(4) {
            continue;
        }
        let mut packet = sid.as_bytes().to_vec();
        for quality in [74, 48, 28] {
            packet.truncate(sid.len());
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut packet, quality)
                .encode_image(&rgb)
                .map_err(|_| "画面压缩失败")?;
            if packet.len() <= 1024 * 1024 + 36 {
                break;
            }
        }
        if packet.len() > 1024 * 1024 + 36 {
            return Err("当前画面过大，请降低主显示器分辨率".into());
        }
        if rx.is_closed() {
            break;
        }
        if out.try_send(Outbound::Frame(packet)).is_ok() {
            previous = Some(rgb);
            last_sent = Instant::now();
        }
    }
    Ok(())
}
