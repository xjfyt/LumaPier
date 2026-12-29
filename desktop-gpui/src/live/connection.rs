//! Registration can recover on its own. A new desktop invitation always
//! requires a fresh user action and goes through the usual grant flow.
use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Retry {
    failures: u8,
    online: Option<Instant>,
}

impl Retry {
    pub(super) fn ready(&mut self, now: Instant) {
        self.online = Some(now);
    }

    pub(super) fn delay(&mut self, now: Instant) -> Duration {
        // A site that keeps accepting and immediately closing the socket
        // should not reset every client to the shortest retry interval.
        if self
            .online
            .take()
            .is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_secs(20))
        {
            self.failures = 0;
        }
        let base = 500_u64 << self.failures.min(4);
        self.failures = self.failures.saturating_add(1);
        // Spread clients registering with the same site across a small
        // window. Keep the old eight-second ceiling during long outages.
        let jitter = u64::from(uuid::Uuid::new_v4().as_bytes()[0]) * (base / 5) / 255;
        Duration::from_millis(base - jitter)
    }
}

// Viewer-side monotonic timestamps only. The first image is installed by
// GPUI, not a claim about a screen refresh or a physical input round trip.
pub(super) struct Startup {
    call: Instant,
    waiting: Option<Duration>,
    accepted: Option<Duration>,
    negotiated: bool,
    route: Option<Duration>,
    image: Option<Duration>,
    row: Option<i32>,
}

impl Startup {
    pub(super) fn new() -> Self {
        Self {
            call: Instant::now(),
            waiting: None,
            accepted: None,
            negotiated: false,
            route: None,
            image: None,
            row: None,
        }
    }

    pub(super) fn waiting(&mut self) {
        self.waiting = Some(self.call.elapsed());
    }

    pub(super) fn accepted(&mut self, row: Option<i32>, negotiating: bool) {
        self.accepted = Some(self.call.elapsed());
        self.row = row;
        self.negotiated = negotiating;
    }

    pub(super) fn routed(&mut self) {
        // Route notices are coalesced with statistics. A late sample after
        // the first image cannot measure the initial path selection.
        if self.negotiated && self.route.is_none() && self.image.is_none() {
            self.route = Some(self.call.elapsed());
        }
    }

    pub(super) fn first_image(&mut self) {
        self.image.get_or_insert_with(|| self.call.elapsed());
    }

    fn summary(&self) -> Option<String> {
        let accepted = self.accepted?;
        let mut parts = Vec::new();
        if let Some(waiting) = self.waiting {
            parts.push(format!("请求受理 {} ms", waiting.as_millis()));
            parts.push(format!(
                "等待确认 {} ms",
                accepted.saturating_sub(waiting).as_millis()
            ));
        }
        if let Some(route) = self.route {
            parts.push(format!(
                "选路 {} ms",
                route.saturating_sub(accepted).as_millis()
            ));
        }
        if let Some(image) = self.image {
            parts.push(format!("发起至首图 {} ms", image.as_millis()));
        }
        (!parts.is_empty()).then(|| format!("连接用时　{}", parts.join(" · ")))
    }
}

// Store no grant, pending app, previous image, or input queue. Both the
// public number and the owned directory row must still match on click.
#[derive(Clone, PartialEq)]
pub(super) struct Redial {
    id: String,
    row: i32,
    watch: bool,
}

impl Live {
    pub(crate) fn banner_visible(&self) -> bool {
        self.engaged() || self.redial.is_some()
    }

    pub(super) fn remember_interruption(&mut self) {
        if self.viewing() && self.modern && self.same && !self.mobile.mobile {
            self.redial = self.startup.as_ref().and_then(|s| s.row).map(|row| Redial {
                id: self.target.clone(),
                row,
                watch: self.watch,
            });
        }
    }

    pub(super) fn startup_summary(&self) -> Option<String> {
        self.startup.as_ref()?.summary()
    }

    pub(super) fn startup_label(&self) -> &'static str {
        if self.stats.negotiating {
            "正在尝试直连…"
        } else if self.stats.received_any {
            "已收到画面，正在解码…"
        } else {
            match self.stats.path {
                MediaPath::Lan => "局域网已直连，正在等待首张画面…",
                MediaPath::Tailnet => "已通过 Tailscale 连接，正在等待首张画面…",
                MediaPath::Relay => "正在通过中转等待首张画面…",
            }
        }
    }
}

impl Desktop {
    fn redial_device(&self, target: &Redial) -> Option<&account::Device> {
        self.directory
            .devices
            .iter()
            .find(|d| d.id == target.id && d.row_id == Some(target.row) && d.can_host())
    }

    fn redial_live(&mut self, target: &Redial, cx: &mut Context<Self>) {
        if self.live.redial.as_ref() != Some(target)
            || self.session.is_none()
            || self.live.engaged()
        {
            return;
        }
        if !self.live.ready || self.busy() || self.task_busy() {
            self.notice = "请等待连接恢复和当前操作完成".into();
        } else if let Some(d) = self
            .redial_device(target)
            .filter(|d| d.online == Some(true))
        {
            self.call_live(d.id.clone(), crate::ui::device_name(d), target.watch, cx);
            return;
        } else {
            self.notice = "设备状态已变化，请刷新后重新选择".into();
        }
        cx.notify();
    }

    pub(super) fn redial_banner(&self, target: &Redial, cx: &Context<Self>) -> Div {
        let device = self.redial_device(target);
        let label = if !self.live.ready {
            "连接中断，原会话已结束。正在恢复在线状态…".to_owned()
        } else if self.busy() {
            "原会话已结束，正在核对设备状态…".to_owned()
        } else if let Some(d) = device {
            let name: String = crate::ui::device_name(d).chars().take(24).collect();
            match d.online {
                Some(true) => format!("已恢复在线，可重新连接 {name}"),
                Some(false) => format!("{name} 目前离线，原会话已结束"),
                None => format!("原会话已结束，正在确认 {name} 是否在线…"),
            }
        } else {
            "原设备记录已变化，请重新选择设备".to_owned()
        };
        let can_call = self.live.ready
            && !self.busy()
            && !self.task_busy()
            && device.is_some_and(|d| d.online == Some(true));
        let target = target.clone();
        h_flex()
            .gap_3()
            .py_2()
            .px_4()
            .bg(rgb(0xe9f2ff))
            .text_color(rgb(0x244c7d))
            .child(div().flex_1().min_w_0().child(label))
            .when(can_call, |bar| {
                bar.child(
                    Button::new("redial-live")
                        .primary()
                        .label(if target.watch {
                            "重新观看"
                        } else {
                            "重新控制"
                        })
                        .on_click(cx.listener(move |v, _, _, cx| v.redial_live(&target, cx))),
                )
            })
            .child(
                Button::new("dismiss-redial")
                    .ghost()
                    .label("忽略")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.live.redial = None;
                        cx.notify();
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn registration_backoff_survives_flapping_then_resets_after_stability() {
        let now = Instant::now();
        let mut retry = Retry::default();
        for upper in [500, 1000, 2000, 4000, 8000, 8000] {
            retry.ready(now);
            let delay = retry.delay(now + Duration::from_secs(1)).as_millis();
            assert!((upper * 4 / 5..=upper).contains(&delay));
        }
        for _ in 0..300 {
            assert!((6400..=8000).contains(&retry.delay(now).as_millis()));
        }
        retry.ready(now);
        let short = retry.delay(now + Duration::from_secs(20)).as_millis();
        assert!((400..=500).contains(&short));
    }

    #[test]
    fn startup_distinguishes_total_time_from_segments_and_skips_late_route_samples() {
        let mut timing = Startup::new();
        assert!(timing.summary().is_none());
        timing.waiting = Some(Duration::from_millis(12));
        timing.accepted = Some(Duration::from_millis(19));
        timing.negotiated = true;
        timing.route = Some(Duration::from_millis(95));
        timing.image = Some(Duration::from_millis(180));
        timing.routed();
        timing.first_image();
        assert_eq!(
            timing.summary().as_deref(),
            Some("连接用时　请求受理 12 ms · 等待确认 7 ms · 选路 76 ms · 发起至首图 180 ms")
        );
        timing.route = None;
        timing.routed();
        assert!(!timing.summary().unwrap().contains("选路"));
        timing.image = None;
        timing.negotiated = false;
        timing.routed();
        assert!(timing.route.is_none());
        timing.negotiated = true;
        timing.routed();
        assert!(timing.route.is_some());
    }

    #[test]
    fn no_redial_offer_for_assistance_a_host_pending_or_legacy_grants() {
        for (phase, modern, same, row) in [
            (Phase::Viewing, true, false, Some(1)),
            (Phase::Sharing, true, true, Some(1)),
            (Phase::Waiting, true, true, Some(1)),
            (Phase::Viewing, false, true, Some(1)),
            (Phase::Viewing, true, true, None),
        ] {
            let mut startup = Startup::new();
            startup.accepted(row, modern && same);
            let mut live = Live {
                phase,
                modern,
                same,
                startup: Some(startup),
                ..Default::default()
            };
            live.remember_interruption();
            assert!(live.redial.is_none());
        }
    }

    #[test]
    fn registration_does_not_replay_a_call_and_manual_redial_rechecks_the_row_and_mode() {
        use gpui_kit::{AppContext, HeadlessAppContext, px, size};
        let mut app = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        app.allow_parking();
        app.update(gpui_kit::init);
        let window = app
            .open_window(size(px(920.), px(680.)), |w, cx| {
                cx.new(|cx| Desktop::new(w, cx))
            })
            .unwrap();
        window
            .update(&mut app, |v, _, cx| {
                let (link, old) = transport::tests::test_link();
                v.live.link = Some(link);
                v.live.ready = true;
                v.live.id = "1234567890".into();
                let id = "2234567890";
                v.directory.devices = vec![account::fixture(id, "书房", "Windows", Some(true))];
                v.call_live(id.into(), "书房".into(), true, cx);
                assert!(matches!(old.try_recv(), Ok(Outbound::Signal(_))));
                v.receive_live(Update::Message(Signal::Waiting { sid: "old".into() }), cx);
                v.receive_live(
                    Update::Message(Signal::Started {
                        mobile: Default::default(),
                        sid: "old".into(),
                        v: 2,
                        same: true,
                        avc: false,
                        avc_recovery: false,
                        feedback: false,
                        tailnet: false,
                        atlas: false,
                        regions: false,
                    }),
                    cx,
                );
                assert!(v.live.startup_summary().unwrap().contains("等待确认"));
                assert!(v.live.startup_label().contains("直连"));
                v.live.input_epoch = 7;
                v.receive_live(Update::Failed("offline".into()), cx);
                assert!(old.is_closed() && v.live.banner_visible() && !v.live.engaged());
                assert!(v.live.sid.is_empty() && v.live.startup_summary().is_none());
                assert_eq!(v.live.input_epoch, 0);
                let target = v.live.redial.clone().unwrap();
                v.receive_live(Update::Failed("retry".into()), cx);
                let (new, outgoing) = transport::tests::test_link();
                v.live.link = Some(new);
                // With no session installed the ready event cannot start an HTTP refresh.
                v.receive_live(
                    Update::Message(Signal::Ready {
                        id: v.live.id.clone(),
                        tools: true,
                        catalog: true,
                    }),
                    cx,
                );
                v.session = Some(account::fixture_session());
                assert!(outgoing.is_empty() && v.live.redial.is_some());
                v.redial_live(&target, cx);
                assert!(outgoing.is_empty());
                v.directory.devices[0].online = Some(true);
                v.directory.devices[0].row_id = Some(2);
                v.redial_live(&target, cx);
                assert!(outgoing.is_empty());
                v.directory.devices[0].row_id = Some(1);
                v.redial_live(&target, cx);
                assert!(matches!(outgoing.try_recv(), Ok(Outbound::Signal(msg))
                if msg == json!({"type":"call","id":id,"watch":true})));
                assert!(v.live.redial.is_none() && v.live.sid.is_empty());
                v.redial_live(&target, cx);
                assert!(outgoing.is_empty());
                v.stop_live(cx);
                assert!(!v.live.banner_visible());
                assert_eq!(v.notice, "已取消连接请求");
                v.live.redial = Some(target);
                v.clear_session(cx);
                assert!(!v.live.banner_visible());
            })
            .unwrap();
    }
}
