//! Desktop tools stay bound to an online device in this account. An app
//! request is consumed once, after the host has produced its first frame.
use super::*;

use crate::catalog::AppEntry;
impl Desktop {
    pub(crate) fn task_busy(&self) -> bool {
        self.transfer.busy() || self.power.busy() || self.catalog.busy()
    }
    pub(super) fn reset_tasks(&mut self) {
        self.transfer = Default::default();
        self.power = Default::default();
        self.catalog = Default::default();
    }

    pub(crate) fn transfer_send(&self, value: serde_json::Value) -> bool {
        self.live.ready && self.live.tools && self.live.signal(value)
    }

    pub(crate) fn transfer_chunk(&self, packet: Vec<u8>) -> bool {
        self.live.ready
            && self.live.tools
            && !self.live.engaged()
            && !self.power.busy()
            && self
                .live
                .link
                .as_ref()
                .is_some_and(|l| l.tx.try_send(Outbound::Chunk(packet)).is_ok())
    }
    pub(crate) fn selected_for_tool(
        &mut self,
        host: bool,
        cx: &mut Context<Self>,
    ) -> Option<(String, String)> {
        if self.live.engaged() || self.task_busy() || self.busy() {
            self.notice = "请先结束当前操作".into();
        } else if !self.live.ready {
            self.notice = "正在连接服务，请稍后再试".into();
        } else if !self.live.tools {
            self.notice = "请先升级服务端以使用设备工具".into();
        } else if self.page == crate::Page::Device
            && self.session.is_some()
            && let Some(d) = self.directory.selected()
            && d.online == Some(true)
            && d.row_id.is_some()
            && (!host || d.can_host())
            && account::valid_id(&d.id)
            && !self.is_local_id(&d.id, cx)
        {
            self.notice.clear();
            return Some((d.id.clone(), crate::ui::device_name(d)));
        } else {
            self.notice = "请确认对方已上线，并且两端都已升级".into();
        }
        cx.notify();
        None
    }
    pub(crate) fn send_selected_file(&mut self, cx: &mut Context<Self>) {
        if let Some((id, name)) = self.selected_for_tool(false, cx) {
            self.offer_file(id, name, cx)
        }
    }
    pub(crate) fn open_remote_app(&mut self, app: AppEntry, cx: &mut Context<Self>) {
        if !self.live.catalog || !app.valid() {
            self.notice = "无法启动，请检查服务端版本或重新添加应用".into();
            cx.notify();
            return;
        }
        if let Some((id, name)) = self.selected_for_tool(true, cx) {
            self.call_live(id, name, false, cx);
            if self.live.phase == Phase::Calling {
                self.live.pending_app = Some(app);
            }
        }
    }
    pub(super) fn start_pending_app(&mut self, app: AppEntry, cx: &mut Context<Self>) {
        if self.live.viewing()
            && !self.live.mobile.mobile
            && self.live.catalog
            && self.live.modern
            && self.live.same
            && !self.live.watch
            && app.valid()
            && self
                .live
                .signal(json!({"type":"app","sid":self.live.sid,"app":app.id}))
        {
            self.live.launched = Some(app.id.clone());
            self.live.app_title = app.name.clone();
            self.app_message(format!("正在打开{}…", app.name), cx);
            let sid = self.live.sid.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(15))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.live.sid == sid && v.live.launched.as_ref() == Some(&app.id) {
                        v.live.launched = None;
                        v.app_message(format!("未收到{}的启动结果，请查看远程桌面", app.name), cx);
                    }
                });
            })
            .detach();
        } else {
            self.app_message("快速启动不可用，请确认双方已升级并允许控制".into(), cx);
        }
    }
    fn can_launch(&self) -> bool {
        self.live.phase == Phase::Sharing
            && !self.live.mobile.mobile
            && self.live.catalog
            && self.live.same
            && !self.live.watch
            && self.live.modern
            && self.live.sharing.is_some()
    }
    pub(super) fn run_host_app(&mut self, app: String, cx: &mut Context<Self>) {
        if !self.can_launch() || self.live.launched.is_some() {
            return;
        }
        self.live.launched = Some(app.clone());
        let sid = self.live.sid.clone();
        if !self.app_permitted(&self.live.target, &app) {
            self.live
                .signal(json!({"type":"app_result","sid":sid,"app":app,"ok":false}));
            return;
        }
        cx.spawn(async move |this, cx| {
            let key = app.clone();
            let resolved = cx
                .background_executor()
                .spawn(async move { crate::known_apps::resolve(&key) })
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.live.sid != sid || !v.can_launch() || v.live.launched.as_ref() != Some(&app) {
                    return;
                }
                let ok = v.app_permitted(&v.live.target, &app)
                    && resolved.and_then(|a| a.launch()).is_ok();
                v.live
                    .signal(json!({"type":"app_result","sid":sid,"app":app,"ok":ok}));
                if !ok {
                    v.notice = "未能打开分享的应用，请确认应用仍在本机".into();
                    cx.notify();
                }
            });
        })
        .detach();
    }
    pub(super) fn app_result(&mut self, app: String, ok: bool, cx: &mut Context<Self>) {
        if self.live.viewing()
            && self.live.same
            && !self.live.watch
            && self.live.launched.as_ref() == Some(&app)
        {
            self.live.launched = None;
            let name = std::mem::take(&mut self.live.app_title);
            self.app_message(
                if ok {
                    format!("已向系统请求打开{name}")
                } else {
                    format!("无法打开{name}，请检查应用和分享授权")
                },
                cx,
            )
        }
    }
    fn app_message(&mut self, text: String, cx: &mut Context<Self>) {
        let sent = std::time::Instant::now();
        self.live.app_notice = Some((sent, text));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |v, cx| {
                if v.live
                    .app_notice
                    .as_ref()
                    .is_some_and(|(ts, _)| *ts == sent)
                {
                    v.live.app_notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
