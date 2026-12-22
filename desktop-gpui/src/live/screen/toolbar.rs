//! The session has one draggable title bar. Interactive regions own clicks so
//! clicking a tool won't move/maximize the window or pass an input to a peer.
use super::*;
use gpui_kit::component::{
    TitleBar,
    button::{Button, ButtonVariants},
};

const SCREEN:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"><rect x="3" y="4" width="18" height="13" rx="2.5"/><path d="M12 17v3m-5 0h10"/></g></svg>"#;
const FULL:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;
const RESTORE:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M10 4v6H4m10-6v6h6M4 14h6v6m4 0v-6h6" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;
const CENTER:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="black" stroke-width="1.75"><rect x="3" y="3" width="18" height="7" rx="3.5"/><rect x="3" y="14" width="18" height="7" rx="3.5"/></g><circle cx="7" cy="6.5" r="1.5"/><circle cx="17" cy="17.5" r="1.5"/></svg>"#;
const END:&[u8]=br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M14 7V4H4v16h10v-3M9 12h12m-4-4 4 4-4 4" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"/></svg>"#;

pub(super) fn route(stats: &Stats) -> &'static str {
    if stats.lan {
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
fn bars(stats: &Stats) -> Div {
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
    pub(super) fn session_bar(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let fullscreen = w.is_fullscreen();
        let width = w.viewport_size().width;
        let narrow = width < px(885.);
        let mode = if self.live.watch {
            "仅观看"
        } else if self.live.controls.paused {
            "控制已暂停"
        } else {
            "远程控制"
        };
        let stats = &self.live.stats;
        let latency = if self.live.modern {
            latency(stats)
        } else {
            "兼容模式".into()
        };
        let menu = self.live.controls.menu;
        let diag = self.live.controls.diagnostics;
        let primary = if menu { 0x2065dc } else { INK };
        let full_label = if fullscreen { "退出全屏" } else { "全屏" };
        let name_width = if narrow { 98. } else { 172. };
        let identity = h_flex()
            .h_full()
            .min_w_0()
            .flex_1()
            .gap_2()
            .overflow_hidden()
            .child(img(self.logo.clone()).size(px(18.)).flex_none())
            .child(
                div()
                    .max_w(px(name_width))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.live.peer.clone()),
            )
            .child(
                h_flex()
                    .flex_none()
                    .mt(px(5.))
                    .h(px(BAR - 5.))
                    .px_3()
                    .gap_2()
                    .rounded_t_lg()
                    .bg(white())
                    .child(svg().data(SCREEN).size(px(16.)).text_color(rgb(INK)))
                    .child("显示屏 1")
                    .when(
                        !narrow || self.live.watch || self.live.controls.paused,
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
                    .h(px(29.))
                    .px_2()
                    .gap(px(6.))
                    .rounded_md()
                    .accessibility_label("显示或隐藏实时连接信息")
                    .when(!menu, |b| b.tooltip("显示或隐藏实时连接信息"))
                    .when(diag, |b| b.bg(rgba(0xffffff8c)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(bars(stats))
                    .when(!narrow, |b| {
                        b.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(MUTED))
                                .child(latency),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(12.))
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
            .child(
                Button::new("live-fullscreen")
                    .ghost()
                    .size(px(30.))
                    .p_0()
                    .rounded_md()
                    .accessibility_label(full_label)
                    .when(!menu, |b| b.tooltip(format!("{full_label}  Ctrl+Alt+F")))
                    .child(
                        svg()
                            .data(if fullscreen { RESTORE } else { FULL })
                            .size(px(17.))
                            .text_color(rgb(INK)),
                    )
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.show_center(false, w, cx);
                        w.toggle_fullscreen();
                    })),
            )
            .child(
                Button::new("live-center")
                    .ghost()
                    .h(px(30.))
                    .px_2()
                    .gap(px(6.))
                    .rounded_md()
                    .accessibility_label("控制中心")
                    .when(menu, |b| b.bg(rgb(0xd6e7ff)))
                    .child(svg().data(CENTER).size(px(17.)).text_color(rgb(primary)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(primary))
                            .child("控制中心"),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| v.show_center(!menu, w, cx))),
            )
            .child(
                Button::new("live-disconnect")
                    .ghost()
                    .h(px(30.))
                    .px_2()
                    .gap_1()
                    .rounded_md()
                    .accessibility_label("断开连接")
                    .when(!menu, |b| b.tooltip("断开连接"))
                    .child(svg().data(END).size(px(17.)).text_color(rgb(0xc63d4b)))
                    .when(!narrow, |b| {
                        b.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(0xbb3847))
                                .child("断开"),
                        )
                    })
                    .on_click(cx.listener(|v, _, _, cx| v.stop_live(cx))),
            )
            .child(div().w(px(1.)).h(px(17.)).ml_1().bg(rgb(0xc8d4e0)));
        TitleBar::new()
            .h(px(BAR))
            .bg(rgb(0xeaf0f6))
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
    pub(super) fn stats_overlay(&self) -> Div {
        let stats = &self.live.stats;
        v_flex()
            .absolute()
            .occlude()
            .bottom_3()
            .right_3()
            .rounded_lg()
            .bg(rgba(0x101822ca))
            .text_size(px(12.))
            .text_color(white())
            .px_3()
            .py_2()
            .gap(px(2.))
            .w(px(136.))
            .child(h_flex().gap_2().child(bars(stats)).child(route(stats)))
            .child(
                div()
                    .text_color(rgb(0xcbddf9))
                    .child(self.frame_size_label()),
            )
            .when_some(stats.region_pct, |r, pct| {
                r.child(
                    h_flex()
                        .justify_between()
                        .child(div().text_color(rgb(0xc0cee0)).child("局部帧占比"))
                        .child(format!("{pct}%")),
                )
            })
            .children(
                [
                    ("时长", elapsed(stats.elapsed)),
                    ("帧率", format!("{:.0} fps", stats.fps)),
                    ("码率", bitrate(stats.kbps)),
                    (
                        "往返",
                        if self.live.modern {
                            latency(stats)
                        } else {
                            "不支持".into()
                        },
                    ),
                    ("解码", format!("{:.1} ms", stats.decode_ms)),
                    ("丢包", loss(stats)),
                ]
                .into_iter()
                .map(|(label, value)| {
                    h_flex()
                        .justify_between()
                        .child(div().text_color(rgb(0xc0cee0)).child(label))
                        .child(value)
                }),
            )
    }
}
