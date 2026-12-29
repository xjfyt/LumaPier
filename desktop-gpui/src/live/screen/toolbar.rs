//! The session has one draggable title bar. Interactive regions own clicks so
//! clicking a tool won't move/maximize the window or pass an input to a peer.
use super::*;
#[cfg(not(windows))]
use gpui_kit::component::TitleBar;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit_assets::IconName as Glyph;
use std::sync::LazyLock;

// Keep latency, elapsed time and frame counts stationary as digits change.
static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(vec![("tnum".into(), 1)].into()));

pub(super) const SCREEN:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"><rect x="3" y="4" width="18" height="13" rx="2.5"/><path d="M12 17v3m-5 0h10"/></g></svg>"#;
pub(super) const FULL:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;
pub(super) const RESTORE:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M10 4v6H4m10-6v6h6M4 14h6v6m4 0v-6h6" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;
pub(super) const CENTER:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="black" stroke-width="1.75"><rect x="3" y="3" width="18" height="7" rx="3.5"/><rect x="3" y="14" width="18" height="7" rx="3.5"/></g><circle cx="7" cy="6.5" r="1.5"/><circle cx="17" cy="17.5" r="1.5"/></svg>"#;
pub(super) const END:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M14 7V4H4v16h10v-3M9 12h12m-4-4 4 4-4 4" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;

pub(super) fn route(stats: &Stats) -> &'static str {
    if stats.path == crate::live::MediaPath::Tailnet {
        "Tailscale"
    } else if stats.path == crate::live::MediaPath::Lan {
        "局域网直连"
    } else if stats.negotiating {
        "尝试直连"
    } else {
        "服务器中转"
    }
}
pub(super) fn latency(stats: &Stats) -> String {
    stats
        .rtt_ms
        .map_or_else(|| "测量中".to_string(), |ms| format!("{ms} ms"))
}
pub(super) fn elapsed(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}
pub(super) fn bitrate(kbps: f32) -> String {
    if kbps >= 1000. {
        format!("{:.1} Mbps", kbps / 1000.)
    } else {
        format!("{kbps:.0} Kbps")
    }
}
pub(super) fn loss(stats: &Stats) -> String {
    stats
        .loss
        .map_or_else(|| "—".to_owned(), |n| format!("{n:.1}%"))
}
pub(super) fn decode_time(stats: &Stats) -> String {
    if stats.fps > 0. {
        format!("{:.1} ms", stats.decode_ms)
    } else {
        "—".into()
    }
}
fn path_icon(stats: &Stats, phone: bool) -> Div {
    // Android's TLS stream does not have QUIC packet-loss or RTT samples.
    if phone {
        let color = if stats.negotiating {
            0x8796ad
        } else if stats.path == crate::live::MediaPath::Lan {
            0x0ab581
        } else {
            0xe9a13a
        };
        return div().size(px(7.)).rounded_full().bg(rgb(color));
    }
    let (level, color) = match stats.rtt_ms {
        None => (0, 0x95a3b5),
        Some(..=60) if stats.loss.unwrap_or_default() < 1. => (4, 0x06ac77),
        Some(..=120) if stats.loss.unwrap_or_default() < 3. => (3, 0x199d7a),
        Some(..=220) => (2, 0xe69525),
        Some(_) => (1, 0xd84951),
    };
    h_flex().items_end().gap(px(1.5)).children((0..4).map(|i| {
        div()
            .w(px(2.3))
            .h(px(4. + 3. * i as f32))
            .rounded(px(1.))
            .bg(rgb(if i < level { color } else { 0xbecbda }))
    }))
}
impl Desktop {
    pub(super) fn pause_control(&self, cx: &Context<Self>) -> Button {
        let paused = self.live.controls.paused;
        let label = if paused {
            "恢复控制"
        } else {
            "暂停控制"
        };
        let color = if paused { 0x1856b7 } else { INK };
        Button::new("live-pause")
            .ghost()
            .h(px(30.))
            .px_2()
            .gap(px(5.))
            .rounded(px(9.))
            .accessibility_label(label)
            .when(paused, |b| b.bg(rgb(0xdfeeff)))
            .child(
                svg()
                    .path(if paused { Glyph::Play } else { Glyph::Pause }.path())
                    .size(px(15.))
                    .text_color(rgb(color)),
            )
            .child(div().text_size(px(13.)).text_color(rgb(color)).child(label))
            .on_click(cx.listener(|v, event, w, cx| {
                if w.is_fullscreen() && v.live.controls.paused {
                    v.live.controls.remember_dismissal(event);
                }
                v.toggle_input_pause(w, cx);
            }))
    }

    pub(super) fn session_bar(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let fullscreen = w.is_fullscreen();
        let width = w.viewport_size().width;
        let narrow = width < px(760.);
        let phone = self.live.android_host();
        let mode = if !self.live.input_permitted() {
            "仅观看"
        } else if self.live.controls.paused {
            "控制已暂停"
        } else {
            "远程控制"
        };
        let stats = &self.live.stats;
        let network = if phone {
            route(stats).to_owned()
        } else if self.live.modern {
            format!("{} · {}", route(stats), latency(stats))
        } else {
            format!("{} · 兼容模式", route(stats))
        };
        let menu = self.live.controls.menu;
        let diag = self.live.controls.diagnostics;
        let identity = h_flex()
            .h_full()
            .min_w_0()
            .flex_1()
            .gap_2()
            .overflow_hidden()
            .child(img(self.logo.clone()).size(px(18.)).flex_none())
            .child(
                div()
                    .min_w_0()
                    .max_w(px(160.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.live.peer.clone()),
            )
            .child(
                h_flex()
                    .flex_none()
                    .h(px(32.))
                    .px_3()
                    .gap(px(7.))
                    .rounded(px(8.))
                    .bg(rgba(0xffffffe6))
                    .font_weight(FontWeight::MEDIUM)
                    .child(
                        svg()
                            .data(if phone { phone::PHONE } else { SCREEN })
                            .size(px(16.))
                            .text_color(rgb(INK)),
                    )
                    .child(if phone {
                        self.phone_orientation()
                    } else {
                        "主屏"
                    })
                    .when(
                        !narrow && (!phone || width >= px(860.)) && self.live.image.is_some(),
                        |row| {
                            row.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .child(self.frame_size_label()),
                            )
                        },
                    )
                    .when(
                        !self.live.input_permitted() || self.live.controls.paused,
                        |row| {
                            row.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(0x2363ca))
                                    .child(mode),
                            )
                        },
                    ),
            )
            .child(
                Button::new("live-info")
                    .ghost()
                    .flex_none()
                    .h(px(30.))
                    .px_2()
                    .gap(px(6.))
                    .rounded(px(8.))
                    .accessibility_label("显示或隐藏实时连接信息")
                    .when(diag, |b| b.bg(rgba(0xffffff8c)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(path_icon(stats, phone))
                    .when(width >= px(900.) || phone, |b| {
                        b.child(
                            div()
                                .text_size(px(12.))
                                .font_features(TABULAR.clone())
                                .text_color(rgb(MUTED))
                                .child(network),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_features(TABULAR.clone())
                            .text_color(rgb(0x34506b))
                            .child(elapsed(stats.elapsed)),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.live.controls.diagnostics = !v.live.controls.diagnostics;
                        v.show_center(false, w, cx);
                    })),
            );
        let tools = h_flex()
            .flex_none()
            .gap_1()
            .pr_2()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(
                self.live.input_permitted() && self.live.image.is_some(),
                |row| row.child(self.pause_control(cx)),
            )
            .child(
                Button::new("live-center")
                    .ghost()
                    .h(px(30.))
                    .px(px(12.))
                    .gap(px(6.))
                    .rounded(px(10.))
                    .accessibility_label("控制中心")
                    .when(menu, |b| b.bg(rgb(0xdfe7f1)))
                    .child(svg().data(CENTER).size(px(16.)).text_color(rgb(INK)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(INK))
                            .child("控制中心"),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.show_center(!menu, w, cx))),
            );
        #[cfg(windows)]
        {
            let close = if self.live.watch {
                "退出观看"
            } else {
                "退出远控"
            };
            h_flex()
                .flex_none()
                .h(px(BAR))
                .pl(px(14.))
                .bg(rgb(0xf1f3f6))
                .border_b_1()
                .border_color(rgb(0xdbe4ec))
                .text_size(px(13.))
                .text_color(rgb(INK))
                .child(
                    h_flex()
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .when(!fullscreen, |bar| {
                            bar.window_control_area(WindowControlArea::Drag)
                        })
                        .child(identity)
                        .child(tools),
                )
                .child(self.caption_controls(w, cx, Some(close)))
                .into_any_element()
        }
        #[cfg(not(windows))]
        TitleBar::new()
            .h(px(BAR))
            .bg(rgb(0xf1f3f6))
            .border_color(rgb(0xdbe4ec))
            .text_size(px(13.))
            .text_color(rgb(INK))
            .pl(px(if cfg!(target_os = "macos") && !fullscreen {
                82.
            } else {
                14.
            }))
            .child(identity)
            .child(tools)
            .into_any_element()
    }

    pub(super) fn frame_size_label(&self) -> String {
        self.live.image.as_ref().map_or_else(
            || "等待画面".to_owned(),
            |image| {
                let s = image.size(0);
                format!("{} × {}", s.width.0, s.height.0)
            },
        )
    }

    // Use one label for the floating readout and the control center. A
    // default Stats before the first frame is not evidence of JPEG output.
    pub(super) fn frame_summary(&self) -> String {
        if self.live.image.is_none() || !self.live.stats.received_any {
            return self.frame_size_label();
        }
        format!(
            "{} · {}",
            self.frame_size_label(),
            self.live.stats.frame_format()
        )
    }

    // An empty sample can be normal. The viewer cannot tell whether the
    // desktop is stationary or the next picture is delayed in transit.
    pub(super) fn quiet_note(&self) -> Option<&'static str> {
        let stats = &self.live.stats;
        (self.live.image.is_some()
            && !stats.negotiating
            && !stats.waiting_for_still()
            && stats.elapsed > 0
            && stats.received_fps == 0.
            && stats.fps == 0.)
            .then_some("画面静止时可能没有新帧")
    }

    pub(super) fn stats_overlay(&self, cx: &Context<Self>) -> Div {
        let stats = &self.live.stats;
        let phone = self.live.android_host();
        let collapsed = self.live.controls.diagnostics_collapsed;
        let action = |id: &'static str, label: &'static str, icon: Glyph| {
            h_flex()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .size(px(24.))
                .flex_none()
                .justify_center()
                .cursor_pointer()
                .rounded(px(5.))
                .hover(|b| b.bg(rgba(0xffffff22)))
                .active(|b| b.bg(rgba(0xffffff44)))
                .child(svg().path(icon.path()).size(px(14.)).text_color(white()))
        };
        let (label, icon) = if collapsed {
            ("展开网络状态", Glyph::ChevronUp)
        } else {
            ("收起网络状态", Glyph::ChevronDown)
        };
        let summary = if collapsed {
            let path = if phone || !self.live.modern {
                route(stats).to_owned()
            } else {
                latency(stats)
            };
            format!("{path} · {:.0} fps", stats.fps)
        } else {
            format!("{}  {}", route(stats), elapsed(stats.elapsed))
        };
        // Keep both actions anchored to the corner when the details change
        // height, so a second click stays local after collapsing the panel.
        let footer = h_flex()
            .gap(px(3.))
            .when(collapsed, |row| row.child(path_icon(stats, phone)))
            .child(div().flex_1().min_w_0().truncate().child(summary))
            .child(
                action("live-hud-fold", label, icon).on_click(cx.listener(|v, _, w, cx| {
                    v.live.controls.diagnostics_collapsed = !v.live.controls.diagnostics_collapsed;
                    v.show_center(false, w, cx);
                })),
            )
            .child(
                action("live-hud-close", "关闭网络状态", Glyph::Close).on_click(cx.listener(
                    |v, event, w, cx| {
                        v.live.controls.remember_dismissal(event);
                        v.live.controls.diagnostics = false;
                        v.show_center(false, w, cx);
                    },
                )),
            );
        let overlay = v_flex()
            .absolute()
            .occlude()
            .bottom(px(12.))
            .right(px(12.))
            .rounded(px(8.))
            .bg(rgba(0x101822df))
            .text_size(px(11.))
            .font_features(TABULAR.clone())
            .line_height(px(15.))
            .text_color(white())
            .px(px(6.))
            .py(px(4.))
            .w(px(184.));
        if collapsed {
            return overlay.child(footer);
        }
        let (prepaint, zoom) = self.live.controls.prepaint.report(cx);
        let reason = stats.safe_relay_reason();
        let path_metrics = (!phone).then(|| {
            let rtt = if self.live.modern {
                latency(stats)
            } else {
                "不支持".into()
            };
            let delayed = self.live.modern && stats.rtt_ms.is_some_and(|ms| ms > 120);
            let drops = stats.loss.is_some_and(|pct| pct >= 3.);
            [("往返延迟", rtt, delayed), ("丢包率", loss(stats), drops)]
        });
        overlay
            .when_some(reason, |overlay, text| {
                overlay.child(div().text_color(rgb(0xffdfa3)).child(text))
            })
            .child(div().text_color(rgb(0xcbddf9)).child(self.frame_summary()))
            .when_some(stats.video_status(), |r, status| {
                let color = if stats.video_decoder == crate::live::VideoDecoder::Stopped {
                    0xffdfa3
                } else {
                    0xcbddf9
                };
                r.child(div().text_color(rgb(color)).child(status))
            })
            .when_some(stats.region_pct, |r, pct| {
                r.child(
                    h_flex()
                        .justify_between()
                        .child(div().text_color(rgb(0xc0cee0)).child("局部帧占比"))
                        .child(format!("{pct}%")),
                )
            })
            .when_some(self.quiet_note(), |r, note| {
                r.child(div().text_color(rgb(0xcbddf9)).child(note))
            })
            .children(
                [
                    (
                        "接收 / 解码",
                        format!("{:.0} / {:.0} fps", stats.received_fps, stats.fps),
                        false,
                    ),
                    ("预绘 / 缩放", format!("{prepaint} fps / {zoom}"), false),
                    ("码率", bitrate(stats.kbps), false),
                    ("解码用时", decode_time(stats), false),
                ]
                .into_iter()
                .chain(path_metrics.into_iter().flatten())
                .map(|(label, value, warning)| {
                    h_flex()
                        .justify_between()
                        .child(div().text_color(rgb(0xc0cee0)).child(label))
                        .child(
                            div()
                                .when(warning, |v| {
                                    v.text_color(rgb(0xffcf83))
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .child(value),
                        )
                }),
            )
            .child(div().h(px(1.)).my(px(3.)).bg(rgba(0xffffff26)))
            .child(footer)
    }
}
