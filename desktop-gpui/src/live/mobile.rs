//! A mobile invitation grants access to exactly one screen and one mode.
//! Only the Windows user chooses an output. No peer-supplied display index
//! or saved account preference can choose or approve it.
use super::*;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct MobileGrant {
    pub(super) mobile: bool,
    pub(super) mobile_lan: bool,
    pub(super) display: bool,
    pub(super) control: bool,
}

impl MobileGrant {
    pub(super) fn permits_offer(self, same: bool, watch: bool) -> bool {
        self == Self::default()
            || (cfg!(windows) && same && self.mobile && !self.control && (!self.display || watch))
    }

    pub(super) fn try_lan(self) -> bool {
        !self.mobile || self.mobile_lan
    }
}

pub(super) fn valid_text(text: &str) -> bool {
    (1..=256).contains(&text.len())
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        })
}

impl Live {
    pub(super) fn android_host(&self) -> bool {
        self.viewing() && self.mobile.mobile
    }

    pub(super) fn input_permitted(&self) -> bool {
        !self.watch
            && (!self.mobile.mobile
                || (self.modern && self.same && self.mobile.control && !self.mobile.display))
    }

    pub(super) fn session_profile(&self, profile: Profile) -> Profile {
        if !self.android_host() {
            return profile;
        }
        Profile {
            height: match profile.height {
                540 | 720 | 900 => profile.height,
                _ => 720,
            },
            fps: profile.fps.min(15),
            mbps: 0,
            ..profile
        }
    }

    pub(super) fn permits_start(&self, started: MobileGrant, same: bool, version: u8) -> bool {
        if self.mobile == MobileGrant::default() && started == MobileGrant::default() {
            return true;
        }
        if !cfg!(windows)
            || !started.mobile
            || !same
            || version != 2
            || started.control == self.watch
        {
            return false;
        }
        match self.phase {
            Phase::Waiting => !started.display && self.pending_app.is_none(),
            Phase::Accepted => {
                #[cfg(windows)]
                if started.display && (!self.watch || self.displays.is_empty()) {
                    return false;
                }
                // Offers specify watch. Only started carries the control bit.
                self.same
                    && started
                        == MobileGrant {
                            control: !self.watch,
                            ..self.mobile
                        }
            }
            _ => false,
        }
    }

    #[cfg(windows)]
    pub(super) fn allows_text(&self, sid: &str) -> bool {
        self.phase == Phase::Sharing
            && self.sid == sid
            && self.mobile.mobile
            && self.input_permitted()
    }

    #[cfg(windows)]
    pub(super) fn prepare_displays(&mut self) -> Result<(), String> {
        let choices = crate::second_display::choices()?;
        if choices.is_empty() {
            return Err("没有可用的副屏，请先在 Windows 显示设置中启用扩展屏".into());
        }
        self.displays = choices;
        Ok(())
    }
}

#[cfg(windows)]
impl Desktop {
    pub(super) fn mobile_banner(&self, cx: &Context<Self>) -> Div {
        use gpui_kit::component::v_flex;

        let live = &self.live;
        let incoming = live.phase == Phase::Offered;
        let action = if incoming { "请求" } else { "已获准" };
        let permission = if live.mobile.display {
            "仅观看副屏"
        } else if live.watch {
            "仅观看本机主屏"
        } else {
            "查看主屏并控制本机键鼠、输入文字"
        };
        let name = live.peer.rsplit_once(" · ").map_or("", |(name, _)| name);
        let mut details = v_flex()
            .flex_1()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .child(format!("同账号手机 · {}", live.target)),
                    )
                    .child(div().min_w_0().truncate().child(name.to_owned())),
            )
            .child(
                div()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(format!("{action}{permission}")),
            )
            .when(incoming && live.mobile.mobile_lan, |details| {
                details.child("直连未就绪时，画面可经站点中转。")
            });
        let selected = live.displays.first().cloned();
        if let Some(display) = &selected {
            let sid = live.sid.clone();
            details = details.child(
                h_flex()
                    .gap_2()
                    .child(display.label())
                    .when(incoming && live.displays.len() > 1, |row| {
                        row.child(Button::new("next-display").label("切换副屏").on_click(
                            cx.listener(move |v, _, _, cx| {
                                if v.live.sid == sid
                                    && v.live.phase == Phase::Offered
                                    && v.live.displays.len() > 1
                                {
                                    v.live.displays.rotate_left(1);
                                    cx.notify();
                                }
                            }),
                        ))
                    })
                    .when(incoming, |row| {
                        row.child(
                            Button::new("open-display-settings")
                                .ghost()
                                .label("显示设置")
                                .on_click(|_, _, cx| cx.open_url("ms-settings:display")),
                        )
                    }),
            );
            if matches!(display, crate::second_display::Selection::Virtual) {
                details = details.child("连接结束后将移除本次新建的虚拟副屏。");
            }
        }
        let sid = live.sid.clone();
        let end_sid = live.sid.clone();
        h_flex()
            .gap_3()
            .py_2()
            .px_4()
            .bg(rgb(0xffefdc))
            .text_color(rgb(0x813a0b))
            .child(details)
            .when(incoming, |bar| {
                bar.child(
                    Button::new("grant-live")
                        .primary()
                        .label("仅允许本次")
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.live.sid == sid && v.live.displays.first() == selected.as_ref() {
                                v.accept_live();
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                Button::new("end-live")
                    .label(if incoming { "拒绝" } else { "断开" })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.live.sid == end_sid {
                            v.stop_live(cx);
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn mobile_text_has_a_separate_bounded_wire_message() {
        assert!(matches!(
            serde_json::from_value(json!({"type":"text","sid":"s","text":"输入中文"})),
            Ok(Signal::Text { text, .. }) if valid_text(&text)
        ));
        assert!(serde_json::from_value::<Input>(json!({"kind":"text","text":"文字"})).is_err());
        assert!(valid_text(&"🙂".repeat(64)));
        assert!(!valid_text(&"🙂".repeat(65)));
        for text in [
            "", "a\n", "\0", "\u{061c}", "\u{200f}", "\u{202d}", "\u{2068}",
        ] {
            assert!(!valid_text(text));
        }
    }

    #[cfg(windows)]
    #[test]
    fn display_requires_an_approved_independent_screen_and_matching_grant() {
        let mobile = MobileGrant {
            mobile: true,
            display: true,
            mobile_lan: true,
            control: false,
        };
        assert!(mobile.permits_offer(true, true));
        assert!(!mobile.permits_offer(true, false));
        assert!(!mobile.permits_offer(false, true));
        let mut live = Live {
            phase: Phase::Accepted,
            same: true,
            watch: true,
            mobile,
            ..Default::default()
        };
        assert!(!live.permits_start(mobile, true, 2));
        live.displays
            .push(crate::second_display::Selection::Virtual);
        assert!(live.permits_start(mobile, true, 2));
        assert!(!live.permits_start(MobileGrant::default(), true, 2));
        assert!(!live.permits_start(
            MobileGrant {
                display: false,
                ..mobile
            },
            true,
            2
        ));
        assert!(!live.permits_start(
            MobileGrant {
                control: true,
                ..mobile
            },
            true,
            2
        ));
        assert!(!live.permits_start(mobile, true, 1));
        assert!(!live.permits_start(mobile, false, 2));
    }

    #[cfg(windows)]
    #[test]
    fn phone_control_requires_fresh_approval_and_cannot_be_downgraded() {
        let mut live = Live {
            phase: Phase::Offered,
            sid: "current".into(),
            same: true,
            modern: true,
            allow: true,
            mobile: MobileGrant {
                mobile: true,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(!live.auto_accept());
        assert!(!live.allows_text("current"));
        live.phase = Phase::Accepted;
        assert!(!live.permits_start(live.mobile, true, 2));
        let started = MobileGrant {
            control: true,
            ..live.mobile
        };
        assert!(live.permits_start(started, true, 2));
        live.phase = Phase::Sharing;
        live.mobile = started;
        assert!(live.allows_text("current"));
        assert!(!live.allows_text("stale"));
        live.watch = true;
        assert!(!live.allows_text("current"));
        live.watch = false;
        live.same = false;
        assert!(!live.allows_text("current"));
        live.same = true;
        live.mobile = Default::default();
        assert!(!live.allows_text("current"));
    }

    #[cfg(windows)]
    #[test]
    fn phone_invites_never_auto_accept_and_assist_keeps_the_requested_mode() {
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
            .update(&mut app, |v, w, cx| {
                let (link, outgoing) = transport::tests::test_link();
                v.live.link = Some(link);
                v.live.ready = true;
                v.live.id = "1234567890".into();
                v.session = Some(account::fixture_session());
                v.live.allow = true;
                let offer = json!({"type":"offer","sid":"incoming","id":"2234567890",
                    "same":true,"watch":false,"name":"Phone","mobile":true});
                v.receive_live(Update::Message(serde_json::from_value(offer).unwrap()), cx);
                assert!(outgoing.is_empty() && v.live.phase == Phase::Offered);
                v.accept_live();
                assert!(matches!(outgoing.try_recv(), Ok(Outbound::Signal(m))
                    if m == json!({"type":"accept","sid":"incoming"})));
                let mismatched = json!({"type":"started","sid":"incoming","v":2,"same":true});
                v.receive_live(
                    Update::Message(serde_json::from_value(mismatched).unwrap()),
                    cx,
                );
                assert!(!v.live.engaged() && v.live.sharing.is_none());
                assert!(matches!(outgoing.try_recv(), Ok(Outbound::Signal(m))
                    if m == json!({"type":"end","sid":"incoming"})));
                v.page = crate::Page::Assist;
                v.remote
                    .update(cx, |input, cx| input.set_value("223 456 7890", w, cx));
                for (watch, control, lan) in [
                    (true, true, false),
                    (true, false, false),
                    (false, true, true),
                ] {
                    v.launch(if watch { Target::Watch } else { Target::Web }, cx);
                    assert!(matches!(outgoing.try_recv(), Ok(Outbound::Signal(m))
                    if m == json!({"type":"call","id":"2234567890","watch":watch})));
                    v.receive_live(
                        Update::Message(Signal::Waiting {
                            sid: "android".into(),
                        }),
                        cx,
                    );
                    let start = json!({"type":"started","sid":"android","same":true,"v":2,
                    "mobile":true,"control":control,"mobile_lan":lan});
                    v.receive_live(Update::Message(serde_json::from_value(start).unwrap()), cx);
                    if watch == control {
                        assert!(!v.live.engaged());
                    } else {
                        assert!(v.live.android_host());
                        assert_eq!(v.live.stats.negotiating, lan);
                        assert_eq!((v.live.profile.height, v.live.profile.fps), (720, 15));
                        v.live.send_input(Input::Release);
                        if control {
                            assert!(matches!(outgoing.try_recv(), Ok(Outbound::Input { .. })));
                        }
                        assert!(outgoing.is_empty());
                        v.stop_live(cx);
                    }
                    assert!(
                        matches!(outgoing.try_recv(), Ok(Outbound::Signal(m)) if m["type"]=="end")
                    );
                    assert!(!v.live.android_host());
                }
            })
            .unwrap();
    }
}
