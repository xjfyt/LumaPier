//! Sign-in owns the connection. A distinct, accepted invitation owns each
//! session. LAN endpoints exist only during accepted same-account sessions.
#[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
pub(crate) mod avc;
mod connection;
mod desktop_tools;
mod dimensions;
#[cfg(all(windows, target_arch = "x86_64"))]
mod fit;
mod host;
mod lan;
#[cfg(target_os = "macos")]
mod macos;
mod mobile;
#[cfg(feature = "office-observer")]
mod office;
mod preferences;
mod screen;
mod transport;
#[cfg(windows)]
mod windows;

use crate::{Desktop, Session, Target, account};
use gpui_kit::{
    Context, Div, RenderImage,
    component::{
        button::{Button, ButtonVariants},
        h_flex,
    },
    div,
    prelude::*,
    rgb,
};
use mobile::MobileGrant;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{sync::Arc, time::Duration};
use transport::{Link, Outbound, Signal, Update};

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    Move {
        x: u16,
        y: u16,
    },
    Button {
        x: u16,
        y: u16,
        button: u8,
        down: bool,
    },
    Scroll {
        x: u16,
        y: u16,
        delta: i16,
    },
    Key {
        key: String,
        down: bool,
    },
    // Only a separate, authorized WSS text message can produce this input.
    #[cfg(windows)]
    #[serde(skip)]
    Text {
        text: String,
    },
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Profile {
    height: u16,
    quality: u8,
    fps: u8,
    auto: bool,
    #[serde(default)]
    mbps: u16,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            height: 1080,
            quality: 72,
            fps: 30,
            auto: true,
            mbps: 0,
        }
    }
}
impl Profile {
    fn valid(self) -> bool {
        matches!(self.height, 540 | 720 | 900 | 1080 | 1440 | 2160)
            && (30..=95).contains(&self.quality)
            && (5..=60).contains(&self.fps)
            && self.mbps <= 100
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum MediaPath {
    #[default]
    Relay,
    Lan,
    // An authenticated stream over the tailnet. Tailscale may itself
    // relay packets; the application cannot infer that from a QUIC RTT.
    Tailnet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelayPressure {
    Estimate {
        delivered_kbps: u32,
        offered_kbps: u32,
    },
    Backlog,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum VideoDecoder {
    #[default]
    Unknown,
    #[cfg(windows)]
    D3d11,
    #[cfg(windows)]
    SystemMemory,
    Stopped,
}

#[derive(Default, Clone, Copy)]
struct Stats {
    // A grant or a route notice can precede the first media sample.
    received_any: bool,
    avc: bool,
    video_decoder: VideoDecoder,
    path: MediaPath,
    received_fps: f32,
    negotiating: bool,
    relay_reason: Option<&'static str>,
    region_pct: Option<u8>,
    fps: f32,
    kbps: f32,
    rtt_ms: Option<u32>,
    loss: Option<f32>,
    decode_ms: f32,
    elapsed: u64,
}

impl Stats {
    fn waiting_for_still(&self) -> bool {
        // avc describes the last packet. Stopping video does not imply
        // that the replacement JPEG has reached the viewer yet.
        self.avc && self.video_decoder == VideoDecoder::Stopped
    }

    fn frame_format(&self) -> &'static str {
        if self.waiting_for_still() {
            "等待 JPEG"
        } else if self.avc {
            "H.264"
        } else {
            "JPEG"
        }
    }

    fn video_status(&self) -> Option<&'static str> {
        match self.video_decoder {
            // Still desktop JPEGs are normal. Show a persistent stop only
            // after the viewer has actually ended video for this grant.
            VideoDecoder::Stopped => Some("本次连接已停用 H.264"),
            #[cfg(windows)]
            VideoDecoder::D3d11 if self.avc => Some("D3D11 纹理解码"),
            #[cfg(windows)]
            VideoDecoder::SystemMemory if self.avc => Some("系统内存解码"),
            _ => None,
        }
    }
}

#[derive(Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Calling,
    Waiting,
    Offered,
    Accepted,
    Sharing,
    Viewing,
}

#[derive(Default)]
pub(super) struct Live {
    pub(super) ready: bool,
    pub(super) tools: bool,
    pub(super) catalog: bool,
    pending_app: Option<crate::catalog::AppEntry>,
    app_title: String,
    launched: Option<String>,
    app_notice: Option<(std::time::Instant, String)>,
    pub(super) id: String,
    pub(super) status: String,
    pub(super) allow: bool,
    generation: u64,
    link: Option<Link>,
    phase: Phase,
    startup: Option<connection::Startup>,
    redial: Option<connection::Redial>,
    sid: String,
    peer: String,
    target: String,
    watch: bool,
    same: bool,
    mobile: MobileGrant,
    #[cfg(windows)]
    displays: Vec<crate::second_display::Selection>,
    profile: Profile,
    preference: Option<std::path::PathBuf>,
    profile_notice: Option<&'static str>,
    modern: bool,
    regions: bool,
    atlas: bool,
    stats: Stats,
    input_epoch: u64,
    controls: screen::Controls,
    image: Option<Arc<RenderImage>>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    fitted: Option<Arc<RenderImage>>,
    #[cfg(feature = "office-observer")]
    office: office::Pending,
    source_size: Option<(u32, u32)>,
    sharing: Option<host::Grant>,
}

impl Live {
    pub(super) fn engaged(&self) -> bool {
        self.phase != Phase::Idle
    }
    pub(super) fn viewing(&self) -> bool {
        self.phase == Phase::Viewing
    }
    fn signal(&self, v: serde_json::Value) -> bool {
        self.enqueue(Outbound::Signal(v))
    }
    fn enqueue(&self, message: Outbound) -> bool {
        if let Some(link) = &self.link {
            if link.tx.try_send(message).is_ok() {
                return true;
            }
            // Never drop the last key or button release on a congested link.
            link.tx.close();
        }
        false
    }
    fn send_profile(&self, p: Profile) -> bool {
        if !self.viewing() || !self.modern || !p.valid() {
            return false;
        }
        let mut value = json!({"type":"profile","sid":self.sid,"quality":p.quality,"height":p.height,"fps":p.fps,"auto":p.auto});
        if self.atlas && p.mbps != 0 {
            value["mbps"] = p.mbps.into();
        }
        self.signal(value)
    }
    fn send_input(&self, event: Input) {
        if self.viewing() && self.input_permitted() {
            self.enqueue(Outbound::Input {
                sid: self.sid.clone(),
                epoch: self.input_epoch,
                event,
            });
        }
    }
    fn auto_accept(&self) -> bool {
        self.phase == Phase::Offered
            && self.same
            && !self.mobile.mobile
            && self.allow
            && cfg!(any(windows, target_os = "macos"))
    }
    fn end(&mut self, cx: &mut Context<Desktop>) {
        #[cfg(windows)]
        if self.viewing() {
            // GPUI queues fullscreen changes on the foreground executor. Run
            // after any pending toggle, including one just before link loss.
            cx.spawn(async move |view, cx| {
                let _ = view.update_in(cx, |v, w, _| {
                    if !v.live.viewing() && w.is_fullscreen() {
                        w.toggle_fullscreen();
                    }
                });
            })
            .detach();
        }
        self.sharing = None;
        self.pending_app = None;
        self.app_title.clear();
        self.launched = None;
        self.app_notice = None;
        self.phase = Phase::Idle;
        self.startup = None;
        self.sid.clear();
        self.target.clear();
        self.peer.clear();
        self.same = false;
        self.watch = false;
        self.mobile = Default::default();
        #[cfg(windows)]
        self.displays.clear();
        self.controls = Default::default();
        self.input_epoch = 0;
        self.stats = Stats::default();
        self.modern = false;
        self.regions = false;
        self.atlas = false;
        self.profile = Profile::default();
        self.preference = None;
        self.profile_notice = None;
        self.source_size = None;
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(old) = self.fitted.take() {
            cx.defer(move |cx| cx.drop_image(old, None));
        }
        if let Some(old) = self.image.take() {
            // A click or native close temporarily checks the window out of
            // App.windows. Release its last texture once the callback returns.
            cx.defer(move |cx| cx.drop_image(old, None));
        }
    }
}

impl Desktop {
    pub(super) fn reset_live(&mut self, cx: &mut Context<Self>) {
        self.reset_tasks();
        self.live.end(cx);
        self.live = Live {
            generation: self.live.generation.wrapping_add(1),
            ..Default::default()
        };
    }

    pub(super) fn start_live(&mut self, session: Session, cx: &mut Context<Self>) {
        let generation = self.live.generation;
        cx.spawn(async move |this, cx| {
            let mut retry = connection::Retry::default();
            loop {
                // A logout during the backoff (or before the first poll)
                // must prevent even a registration with the previous login.
                if !this
                    .update(cx, |v, _| v.live.generation == generation)
                    .unwrap_or(false)
                {
                    return;
                }
                let updates = match Link::start(session.clone()) {
                    Ok((link, events)) => {
                        if !this
                            .update(cx, |v, _| {
                                if v.live.generation != generation {
                                    return false;
                                }
                                v.live.link = Some(link);
                                true
                            })
                            .unwrap_or(false)
                        {
                            return;
                        }
                        Ok(events)
                    }
                    Err(error) => Err(error),
                };
                loop {
                    let event = match &updates {
                        Ok(events) => events
                            .recv()
                            .await
                            .unwrap_or_else(|_| Update::Failed("实时通道已关闭，正在重试".into())),
                        Err(error) => Update::Failed(error.clone()),
                    };
                    let failed = matches!(event, Update::Failed(_));
                    if matches!(event, Update::Message(Signal::Ready { .. })) {
                        retry.ready(std::time::Instant::now());
                    }
                    if !this
                        .update(cx, |v, cx| {
                            if v.live.generation != generation {
                                return false;
                            }
                            let quiet = matches!(&event, Update::Message(Signal::Input { .. }));
                            v.receive_live(event, cx);
                            if !quiet {
                                cx.notify();
                            }
                            v.live.generation == generation
                        })
                        .unwrap_or(false)
                    {
                        return;
                    }
                    if failed {
                        break;
                    }
                }
                drop(updates);
                cx.background_executor()
                    .timer(retry.delay(std::time::Instant::now()))
                    .await;
            }
        })
        .detach();
    }

    fn receive_live(&mut self, event: Update, cx: &mut Context<Self>) {
        match event {
            Update::File(msg) => {
                if let crate::transfer::Event::FileOffer { sid, .. } = &msg
                    && (self.power.busy() || self.catalog.busy() || self.live.engaged())
                {
                    self.live.signal(json!({"type":"file_end","sid":sid}));
                } else {
                    self.receive_transfer(msg, cx);
                }
            }
            Update::Chunk(packet) => self.receive_chunk(packet, cx),
            Update::Catalog(msg) => self.on_catalog(msg, cx),
            Update::Power(msg) => self.receive_power(msg, cx),
            Update::Failed(error) => {
                self.catalog_lost(cx);
                self.reset_tasks();
                self.live.tools = false;
                self.live.catalog = false;
                if error == account::EXPIRED {
                    self.forget_login();
                    self.clear_session(cx);
                    self.notice = error;
                    return;
                }
                self.live.remember_interruption();
                self.live.end(cx);
                self.live.link = None;
                self.live.ready = false;
                self.live.status = error.clone();
                self.notice = error;
                for device in &mut self.directory.devices {
                    device.online = None;
                }
            }
            Update::Registered(id) => {
                self.live.id = id;
                if self.local_peer.is_none() && !self.busy() {
                    self.refresh(cx);
                }
            }
            Update::Message(Signal::Ready { tools, catalog, .. }) => {
                self.live.tools = tools;
                self.live.catalog = catalog && tools;
                if self.notice == self.live.status {
                    self.notice.clear();
                }
                self.live.status.clear();
                self.live.ready = true;
                if !self.busy() {
                    self.refresh(cx);
                }
            }
            Update::Message(Signal::Waiting { sid }) => {
                if self.live.phase == Phase::Calling {
                    if let Some(startup) = self.live.startup.as_mut() {
                        startup.waiting();
                    }
                    self.live.sid = sid;
                    self.live.phase = Phase::Waiting;
                } else {
                    self.live.signal(json!({"type":"end","sid":sid}));
                }
            }
            Update::Message(Signal::Offer {
                sid,
                id,
                name,
                same,
                watch,
                mobile,
            }) => {
                if self.live.engaged()
                    || self.task_busy()
                    || id == self.live.id
                    || !account::valid_id(&id)
                    || !mobile.permits_offer(same, watch)
                    || !cfg!(any(windows, target_os = "macos"))
                {
                    self.live.signal(json!({"type":"end","sid":sid}));
                    return;
                }
                #[cfg(windows)]
                if mobile.display
                    && let Err(error) = self.live.prepare_displays()
                {
                    self.live.signal(json!({"type":"end","sid":sid}));
                    self.notice = error;
                    self.foreground(cx);
                    return;
                }
                self.chrome.dismiss();
                self.live.redial = None;
                self.live.peer = format!("{} · {}", name.chars().take(22).collect::<String>(), id);
                self.live.target = id;
                self.live.sid = sid;
                self.live.watch = watch;
                self.live.same = same;
                self.live.mobile = mobile;
                self.live.phase = Phase::Offered;
                self.foreground(cx);
                if self.live.auto_accept() {
                    self.accept_live();
                }
            }
            Update::Message(Signal::Started {
                sid,
                v,
                same,
                regions,
                atlas,
                avc,
                mobile,
                ..
            }) if sid == self.live.sid
                && matches!(self.live.phase, Phase::Waiting | Phase::Accepted) =>
            {
                if !self.live.permits_start(mobile, same, v) {
                    self.stop_live(cx);
                    self.notice = "连接权限与本次请求不一致，已停止连接".into();
                    return;
                }
                self.live.mobile = mobile;
                self.live.modern = v == 2;
                self.live.regions = self.live.modern && regions;
                self.live.atlas = self.live.regions && atlas;
                match self.live.phase {
                    Phase::Waiting => {
                        self.live.phase = Phase::Viewing;
                        self.live.stats.negotiating = self.live.modern && same && mobile.try_lan();
                        self.live.same = same;
                        let id = self.live.target.clone();
                        if mobile.mobile {
                            self.live.peer = format!("Android · {id}");
                        }
                        let row = self
                            .directory
                            .devices
                            .iter()
                            .find(|d| d.id == id)
                            .and_then(|d| d.row_id);
                        if let Some(startup) = self.live.startup.as_mut() {
                            startup.accepted(row, self.live.stats.negotiating);
                        }
                        self.begin_profile(row);
                        let mode = if self.live.watch {
                            Target::Watch
                        } else {
                            Target::Web
                        };
                        self.note_opened(&id, row, mode);
                        self.chrome.dismiss();
                        self.foreground(cx);
                    }
                    Phase::Accepted => {
                        if let Some(link) = &self.live.link {
                            match host::Grant::start(
                                sid,
                                self.live.watch,
                                link,
                                self.live.modern,
                                self.live.same && same && mobile.try_lan(),
                                host::Codecs {
                                    regions: self.live.regions,
                                    atlas: self.live.atlas,
                                    avc,
                                },
                                #[cfg(windows)]
                                self.live.displays.first().cloned(),
                            ) {
                                Ok(grant) => {
                                    self.live.sharing = Some(grant);
                                    self.live.phase = Phase::Sharing;
                                }
                                Err(e) => {
                                    self.stop_live(cx);
                                    self.notice = e;
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Update::Message(Signal::Ended { sid, reason }) => {
                if !self.live.engaged() || sid.as_deref().unwrap_or_default() != self.live.sid {
                    return;
                }
                self.live.end(cx);
                self.notice = match reason.as_str() {
                    "busy" => "设备正在其他会话中，请稍后再试",
                    "timeout" => "等待确认超时",
                    "declined" => "对方未接受协助请求",
                    "unavailable" => "设备不可用，请核对 ID、在线状态和客户端版本",
                    _ => "远程连接已结束",
                }
                .into();
            }
            Update::Message(Signal::Input { sid, event })
                if self.live.sid == sid && self.live.input_permitted() =>
            {
                self.deliver_input(event, cx);
            }
            #[cfg(windows)]
            Update::Message(Signal::Text { sid, text })
                if self.live.allows_text(&sid) && mobile::valid_text(&text) =>
            {
                self.deliver_input(Input::Text { text }, cx);
            }
            Update::MobilePreview(sid) if sid == self.live.sid && self.live.mobile.mobile_lan => {
                if let Some(host) = &self.live.sharing {
                    host.preview();
                }
            }
            Update::Path(sid, path) if sid == self.live.sid => {
                if let Some(host) = &self.live.sharing {
                    host.path(path);
                }
            }
            Update::InputReset(sid, epoch) if self.live.viewing() && self.live.sid == sid => {
                self.live.input_epoch = epoch;
                if !self.live.watch {
                    // The host released its keys at cutover. Forget the old
                    // drag and let the next physical event sync modifiers.
                    self.clear_live_input();
                }
            }
            Update::Message(Signal::AvcRefresh { sid }) if self.live.sid == sid => {
                if let Some(host) = &self.live.sharing {
                    host.refresh_avc();
                }
            }
            Update::Message(Signal::AvcStop { sid }) if self.live.sid == sid => {
                if let Some(host) = &self.live.sharing {
                    host.stop_avc();
                }
            }
            Update::RelayPressure(sid, pressure, sampled)
                if self.live.modern
                    && self.live.sid == sid
                    && sampled.elapsed() < Duration::from_millis(300) =>
            {
                if let Some(host) = &self.live.sharing {
                    host.relay_pressure(pressure);
                }
            }
            Update::Message(Signal::Feedback {
                sid,
                kbps,
                received,
                decoded,
                decode_ms,
                delayed_at,
            }) if self.live.modern && self.live.sid == sid => {
                if let Some(host) = &self.live.sharing {
                    let delayed =
                        delayed_at.is_some_and(|at| at.elapsed() < Duration::from_millis(650));
                    host.feedback(kbps, received, decoded, decode_ms, delayed);
                }
            }
            Update::Message(Signal::FrameAck { sid, base })
                if self.live.regions && self.live.sid == sid && base != 0 =>
            {
                if let Some(host) = &self.live.sharing {
                    host.confirm(base);
                }
            }
            Update::Stats(sid, stats) if self.live.viewing() && self.live.sid == sid => {
                if !stats.negotiating
                    && let Some(startup) = self.live.startup.as_mut()
                {
                    startup.routed();
                }
                self.live.stats = stats;
            }
            Update::Message(Signal::Profile { sid, settings })
                if self.live.modern
                    && self.live.sid == sid
                    && settings.valid()
                    && (self.live.atlas || settings.mbps == 0) =>
            {
                if let Some(host) = &self.live.sharing {
                    host.configure(settings);
                }
            }
            Update::HostFailure(sid, error) if self.live.sid == sid => {
                self.stop_live(cx);
                self.notice = error;
            }
            Update::Message(Signal::App { sid, app }) if self.live.sid == sid => {
                self.run_host_app(app, cx);
            }
            Update::Message(Signal::AppResult { sid, app, ok }) if self.live.sid == sid => {
                self.app_result(app, ok, cx);
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Update::Fitted(sid, image, fitted, source)
                if self.live.viewing() && self.live.sid == sid =>
            {
                self.install_frame(image, source, cx);
                self.live.fitted = Some(fitted);
            }
            Update::Image(sid, image, source) if self.live.viewing() && self.live.sid == sid => {
                self.install_frame(image, source, cx);
            }
            _ => {}
        }
    }

    fn deliver_input(&mut self, event: Input, cx: &mut Context<Self>) {
        if let Some(host) = &self.live.sharing
            && !host.deliver(event)
        {
            self.stop_live(cx);
            self.notice = "输入通道异常，共享已停止".into();
        }
    }

    fn install_frame(
        &mut self,
        image: Arc<RenderImage>,
        source: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        if self.live.image.is_none()
            && let Some(startup) = self.live.startup.as_mut()
        {
            startup.first_image();
        }
        #[cfg(feature = "office-observer")]
        self.live.office.update(&image, source);
        self.live.source_size = source;
        if let Some(app) = self.live.pending_app.take() {
            self.start_pending_app(app, cx);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(old) = self.live.fitted.take() {
            cx.drop_image(old, None);
        }
        if let Some(old) = self.live.image.replace(image) {
            cx.drop_image(old, None);
        }
    }

    pub(super) fn foreground(&self, cx: &mut Context<Self>) {
        let focus = self.focus.clone();
        let _ = self.window.update(cx, move |_, w, cx| {
            #[cfg(windows)]
            crate::resident::show(w, cx);
            #[cfg(not(windows))]
            {
                cx.activate(true);
                w.activate_window();
            }
            w.focus(&focus, cx);
        });
    }

    pub(super) fn call_live(
        &mut self,
        id: String,
        name: String,
        watch: bool,
        cx: &mut Context<Self>,
    ) {
        if self.live.engaged() || self.task_busy() {
            self.notice = "请先结束当前操作".into();
        } else if !account::valid_id(&id) || self.is_local_id(&id, cx) {
            self.notice = "请检查对方的设备 ID".into();
        } else if !self.live.ready
            || !self
                .live
                .signal(json!({"type":"call","id":id,"watch":watch}))
        {
            self.notice = "实时通道尚未连接，请检查本机连接状态".into();
        } else {
            self.live.phase = Phase::Calling;
            self.live.redial = None;
            self.live.startup = Some(connection::Startup::new());
            self.live.peer = name;
            self.live.target = id;
            self.live.watch = watch;
            self.notice.clear();
        }
        cx.notify();
    }

    fn change_profile(&mut self, profile: Profile, cx: &mut Context<Self>) {
        if !self.live.viewing() || !profile.valid() {
            return;
        }
        let profile = self.live.session_profile(profile);
        if self.live.modern && !self.live.send_profile(profile) {
            self.live.profile_notice = Some("传输设置未送达，请重新连接");
        } else {
            self.live.profile = profile;
            self.persist_profile();
        }
        cx.notify();
    }

    fn accept_live(&mut self) {
        if self.live.phase == Phase::Offered
            && self
                .live
                .signal(json!({"type":"accept","sid":self.live.sid}))
        {
            self.live.phase = Phase::Accepted;
        }
    }

    pub(super) fn stop_live(&mut self, cx: &mut Context<Self>) {
        if self.live.engaged() {
            self.release_live_input();
            if !self.live.sid.is_empty() {
                self.live.signal(json!({"type":"end","sid":self.live.sid}));
            }
            self.notice = match self.live.phase {
                Phase::Calling | Phase::Waiting => "已取消连接请求",
                Phase::Offered => "已拒绝本次连接",
                _ => "已断开远程连接",
            }
            .into();
            self.live.end(cx);
            cx.notify();
        }
    }

    pub(super) fn live_banner(&self, cx: &Context<Self>) -> Div {
        if !self.live.engaged()
            && let Some(target) = &self.live.redial
        {
            return self.redial_banner(target, cx);
        }
        #[cfg(windows)]
        if self.live.mobile.mobile {
            return self.mobile_banner(cx);
        }
        let incoming = self.live.phase == Phase::Offered;
        let mode = if self.live.watch {
            "观看屏幕"
        } else {
            "查看并控制桌面"
        };
        let group = if self.live.same {
            "同一账号"
        } else {
            "其他账号"
        };
        let label = match self.live.phase {
            Phase::Offered => format!("{group} · {} 请求{mode}", self.live.peer),
            Phase::Sharing | Phase::Accepted => format!("正在允许 {} {mode}", self.live.peer),
            Phase::Calling => format!("正在向 {} 发送连接请求…", self.live.peer),
            _ => format!("正在等待 {} 确认…", self.live.peer),
        };
        let sid = self.live.sid.clone();
        h_flex()
            .gap_3()
            .py_2()
            .px_4()
            .bg(rgb(0xffefdc))
            .text_color(rgb(0x813a0b))
            .child(div().flex_1().min_w_0().child(label))
            .when(incoming, |bar| {
                bar.child(
                    Button::new("grant-live")
                        .primary()
                        .label("允许本次连接")
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.live.sid == sid {
                                v.accept_live();
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                Button::new("end-live")
                    .label(match self.live.phase {
                        Phase::Offered => "拒绝",
                        Phase::Calling | Phase::Waiting => "取消",
                        _ => "断开",
                    })
                    .on_click(cx.listener(|v, _, _, cx| v.stop_live(cx))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_bandwidth_requires_negotiation_and_missing_values_restore_automatic_pacing() {
        let (link, actions) = transport::tests::test_link();
        let mut live = Live {
            link: Some(link),
            phase: Phase::Viewing,
            modern: true,
            regions: true,
            sid: "test".into(),
            ..Default::default()
        };
        let manual = Profile {
            mbps: 8,
            ..Profile::default()
        };
        for atlas in [false, true] {
            live.atlas = atlas;
            assert!(live.send_profile(manual));
            let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(msg.get("mbps").is_some(), atlas);
            let Signal::Profile { settings, .. } = serde_json::from_value(msg).unwrap() else {
                panic!()
            };
            assert_eq!(settings.mbps, if atlas { 8 } else { 0 });
        }
        assert!(!live.send_profile(Profile {
            mbps: 101,
            ..manual
        }));
        assert!(actions.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn native_close_ends_only_the_viewer_when_tray_start_fails() {
        use gpui_kit::{TestAppContext, TestDispatcher};
        let mut app = TestAppContext::build_with_text_system(
            TestDispatcher::new(0),
            None,
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        );
        app.skip_drawing();
        app.update(gpui_kit::init);
        let (desktop, window) = app.add_window_view(Desktop::new);
        window.cx.update(|cx| {
            let handle = desktop.read(cx).window;
            crate::resident::attach_with(handle, &desktop, || Err("no tray".into()), cx);
            desktop.update(cx, |v, _| {
                assert_eq!(v.notice, "no tray");
                v.settings.close_to_tray = true;
                v.live.phase = Phase::Viewing;
                v.live.sid = "current".into();
            });
        });
        assert!(!window.simulate_close());
        window
            .cx
            .update(|cx| assert!(!desktop.read(cx).live.engaged()));
        assert!(window.simulate_close());
        window.update(|w, _| w.remove_window());
    }

    #[test]
    fn desktop_flow_resets_authority_and_ignores_stale_signals() {
        use gpui_kit::{AppContext, HeadlessAppContext, px, size};
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        let window = cx
            .open_window(size(px(920.), px(680.)), |w, cx| {
                cx.new(|cx| Desktop::new(w, cx))
            })
            .unwrap();
        window.update(&mut cx,|v,_,cx|{
            let (link,actions)=transport::tests::test_link();
            v.session=Some(account::fixture_session());
            v.live.link=Some(link);
            v.live.ready=true;
            v.live.id="1234567890".into();
            let other="2234567890";
            v.call_live(v.live.id.clone(),"Local".into(),false,cx);
            assert!(actions.is_empty());
            v.call_live(other.into(),"Remote".into(),true,cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="call" && msg["watch"]==true));
            let sid=uuid::Uuid::new_v4().to_string();
            v.receive_live(Update::Message(Signal::Waiting{sid:sid.clone()}),cx);
            v.receive_live(Update::Message(Signal::Started{mobile:Default::default(),avc_recovery:false,avc:false,tailnet:false,feedback:false,atlas:false,regions:false,v:1,same:false,sid:"stale".into()}),cx);
            assert!(!v.live.viewing());
            v.receive_live(Update::Message(Signal::Started{mobile:Default::default(),avc_recovery:false,avc:false,tailnet:false,feedback:false,atlas:false,regions:false,v:1,same:false,sid:sid.clone()}),cx);
            assert!(v.live.viewing());
            v.live.send_input(Input::Move{x:10,y:20});
            assert!(actions.is_empty());
            v.stop_live(cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="end"));
            v.live.allow=true;
            if cfg!(any(windows,target_os="macos")){
                v.receive_live(Update::Message(Signal::Offer{mobile:Default::default(),sid:sid.clone(),id:other.into(),name:"Visitor".into(),same:false,watch:false}),cx);
                assert!(actions.is_empty());
                v.receive_live(Update::Message(Signal::Started{mobile:Default::default(),avc_recovery:false,avc:false,tailnet:false,feedback:false,atlas:false,regions:false,v:1,same:false,sid}),cx);
                assert!(v.live.sharing.is_none());
                v.stop_live(cx);
            }
            v.clear_session(cx);
            assert!(!v.live.ready && !v.live.allow && !v.live.engaged() && v.live.id.is_empty());
            assert!(actions.is_closed());
        }).unwrap();
    }

    #[test]
    fn tools_do_not_share_authority_with_view_only_and_ended_sessions() {
        use gpui_kit::{AppContext, HeadlessAppContext, px, size};
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        let window = cx
            .open_window(size(px(920.), px(680.)), |w, cx| {
                cx.new(|cx| Desktop::new(w, cx))
            })
            .unwrap();
        window.update(&mut cx,|v,_,cx|{
            let (link,actions)=transport::tests::test_link();
            v.session=Some(account::fixture_session());
            v.live.link=Some(link);
            v.live.ready=true;
            v.live.tools=true;
            v.live.catalog=true;
            let app=crate::catalog::AppEntry{id:"a".repeat(32),name:"预览".into(),icon:String::new()};
            v.live.id="1234567890".into();
            let other="2234567890";
            let sid=uuid::Uuid::new_v4().to_string();
            v.power=crate::power::Power::Waiting{sid:Some(sid.clone())};
            v.call_live(other.into(),"Remote".into(),false,cx);
            assert!(actions.is_empty());
            v.receive_live(Update::Message(Signal::Offer{mobile:Default::default(),sid:sid.clone(),id:other.into(),name:"Work".into(),same:true,watch:false}),cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="end"));
            assert!(!v.live.engaged());
            v.reset_tasks();
            v.page=crate::Page::Device;
            let mac="3234567890";
            v.directory.devices=vec![account::fixture(other,"书房电脑","Windows",Some(true)),account::fixture(mac,"笔记本","macOS",Some(true))];
            v.directory.selected=Some(other.into());
            assert!(v.request_catalog(cx));
            let Outbound::Signal(msg)=actions.try_recv().unwrap() else{panic!()};
            assert_eq!(msg["peer"],other);
            let rid=msg["rid"].as_str().unwrap().to_owned();
            v.cancel_catalog(cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="catalog_cancel"));
            v.directory.selected=Some(mac.into());
            assert!(v.request_catalog(cx));
            let Outbound::Signal(msg)=actions.try_recv().unwrap() else{panic!()};
            assert_eq!(msg["peer"],mac);
            v.receive_live(Update::Catalog(crate::catalog::Event::Result{rid,apps:vec![app.clone()]}),cx);
            assert!(v.catalog.waiting());
            v.receive_live(Update::Catalog(crate::catalog::Event::Error{rid:msg["rid"].as_str().unwrap().to_owned()}),cx);
            assert!(!v.task_busy());
            v.open_remote_app(app.clone(),cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="call" && msg["id"]==mac));
            v.receive_live(Update::Message(Signal::Waiting{sid:sid.clone()}),cx);
            v.receive_live(Update::Message(Signal::Started{mobile:Default::default(),avc_recovery:false,avc:false,tailnet:false,feedback:false,atlas:false,regions:false,v:2,same:true,sid:sid.clone()}),cx);
            assert!(actions.is_empty());
            for _ in 0..2 {
                let frame=Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(8,8))]));
                v.receive_live(Update::Image(sid.clone(),frame,None),cx);
            }
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="app" && msg["app"]==app.id));
            assert!(actions.is_empty());
            v.receive_live(Update::Message(Signal::AppResult{sid:sid.clone(),app:app.id.clone(),ok:false}),cx);
            assert!(v.live.app_notice.as_ref().unwrap().1.contains("无法打开"));
            v.stop_live(cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="end"));
            v.live.phase=Phase::Viewing;
            v.live.sid=sid.clone();
            v.live.modern=true;
            v.live.same=true;
            v.live.watch=true;
            v.start_pending_app(app.clone(),cx);
            assert!(actions.is_empty());
            v.live.watch=false;
            v.live.same=false;
            v.start_pending_app(app.clone(),cx);
            assert!(actions.is_empty());
            v.live.same=true;
            v.start_pending_app(crate::catalog::AppEntry{id:"unsupported".into(),..app.clone()},cx);
            assert!(actions.is_empty());
            v.start_pending_app(app.clone(),cx);
            assert!(matches!(actions.try_recv(),Ok(Outbound::Signal(msg)) if msg["type"]=="app" && msg["app"]==app.id && msg["sid"]==sid));
            v.stop_live(cx);
            assert!(v.live.app_notice.is_none() && v.live.launched.is_none());
            v.live.pending_app=Some(app);
            v.receive_live(Update::Failed("closed".into()),cx);
            assert!(v.live.pending_app.is_none() && !v.task_busy() && !v.live.tools);
            v.clear_session(cx);
        }).unwrap();
    }

    #[test]
    fn only_an_explicit_same_account_grant_can_skip_confirmation() {
        let mut live = Live {
            phase: Phase::Offered,
            same: true,
            ..Default::default()
        };
        assert!(!live.auto_accept());
        live.allow = true;
        assert_eq!(live.auto_accept(), cfg!(any(windows, target_os = "macos")));
        live.same = false;
        assert!(!live.auto_accept());
    }
}
