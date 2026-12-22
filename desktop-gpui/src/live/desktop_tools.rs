//! Desktop tools stay bound to an online device in this account. An app
//! request is consumed once, after the host has produced its first frame.
use super::*;

fn app_name(key: &str) -> Option<&'static str> {
    match key {
        "calculator" => Some("计算器"),
        "notes" => Some("文本编辑器"),
        "files" => Some("文件管理器"),
        "monitor" => Some("系统监视器"),
        _ => None,
    }
}

impl Desktop {
    pub(crate) fn task_busy(&self) -> bool {
        self.transfer.busy() || self.power.busy()
    }
    pub(super) fn reset_tasks(&mut self) {
        self.transfer = Default::default();
        self.power = Default::default();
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
    pub(crate) fn open_remote_app(&mut self, app: &'static str, cx: &mut Context<Self>) {
        if app_name(app).is_some()
            && let Some((id, name)) = self.selected_for_tool(true, cx)
        {
            self.call_live(id, name, false, cx);
            if self.live.phase == Phase::Calling {
                self.live.pending_app = Some(app);
            }
        }
    }

    pub(super) fn start_pending_app(&mut self, app: &'static str, cx: &mut Context<Self>) {
        if self.live.viewing()
            && self.live.modern
            && self.live.same
            && !self.live.watch
            && let Some(name) = app_name(app)
            && self
                .live
                .signal(json!({"type":"app","sid":self.live.sid,"app":app}))
        {
            self.live.launched = Some(app.into());
            self.app_message(format!("正在打开{name}…"), cx);
        } else {
            self.app_message("对方版本不支持快速启动，请升级后再试".into(), cx);
        }
    }

    pub(super) fn run_host_app(&mut self, app: String, cx: &mut Context<Self>) {
        if self.live.phase != Phase::Sharing
            || !self.live.same
            || self.live.watch
            || !self.live.modern
            || self.live.sharing.is_none()
            || self.live.launched.is_some()
            || app_name(&app).is_none()
        {
            return;
        }
        self.live.launched = Some(app.clone());
        let sid = self.live.sid.clone();
        let ok = crate::known_apps::launch(&app).is_ok();
        self.live
            .signal(json!({"type":"app_result","sid":sid,"app":app,"ok":ok}));
        if !ok {
            self.notice = "无法打开所选应用".into();
            cx.notify();
        }
    }

    pub(super) fn app_result(&mut self, app: String, ok: bool, cx: &mut Context<Self>) {
        if self.live.viewing()
            && self.live.same
            && !self.live.watch
            && self.live.launched.as_deref() == Some(app.as_str())
            && let Some(name) = app_name(&app)
        {
            self.live.launched = None;
            self.app_message(
                if ok {
                    format!("已请求打开{name}")
                } else {
                    format!("无法打开{name}，请在远程桌面中检查")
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
