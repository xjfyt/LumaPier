use super::{
    toolbar::{bitrate, latency, loss, route},
    *,
};
use gpui_kit::component::{
    Disableable,
    button::{Button, ButtonVariants},
    switch::Switch,
};

fn row(label: &'static str) -> Div {
    h_flex()
        .justify_between()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
}

fn choices<T: Copy + Eq + 'static>(
    name: &'static str,
    options: &[(T, &'static str)],
    selected: T,
    action: impl Fn(&mut Desktop, T, &mut Context<Desktop>) + Copy + 'static,
    cx: &Context<Desktop>,
) -> Div {
    h_flex()
        .w_full()
        .p(px(3.))
        .rounded_md()
        .bg(rgb(0xedf2f8))
        .gap(px(2.))
        .children(
            options
                .iter()
                .copied()
                .enumerate()
                .map(|(i, (value, text))| {
                    Button::new((name, i))
                        .ghost()
                        .flex_1()
                        .min_w_0()
                        .px_0()
                        .h(px(27.))
                        .rounded(px(4.))
                        .accessibility_label(format!("{name} {text}"))
                        .when(value == selected, |b| b.bg(white()).shadow_sm())
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(if value == selected { 0x1662dd } else { INK }))
                                .child(text),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| action(v, value, cx)))
                }),
        )
}

impl Desktop {
    pub(super) fn zoom_tools(&self, cx: &Context<Self>) -> Div {
        let scale = self.live.controls.scale;
        let current = match scale {
            Scale::Fit | Scale::Stretch => 0,
            Scale::Pixels(percent) => percent,
        };
        let choose = |v: &mut Self, scale: Scale, w: &mut Window, cx: &mut Context<Self>| {
            let controls = &mut v.live.controls;
            if !matches!(controls.scale, Scale::Pixels(_)) {
                controls.pan = point(0.5, 0.5);
            }
            controls.scale = scale;
            v.show_center(false, w, cx);
        };
        let label = match scale {
            Scale::Fit => "适应".to_owned(),
            Scale::Stretch => "铺满".to_owned(),
            Scale::Pixels(p) => format!("{p}%"),
        };
        let tool = |id: &'static str, text: &'static str| {
            Button::new(id)
                .ghost()
                .size(px(26.))
                .p_0()
                .rounded_md()
                .child(div().text_color(white()).text_size(px(16.)).child(text))
        };
        h_flex()
            .absolute()
            .w_full()
            .bottom_3()
            .justify_center()
            .child(
                h_flex()
                    .bg(rgba(0x101822d8))
                    .rounded_lg()
                    .px_2()
                    .py_1()
                    .gap_2()
                    .occlude()
                    .child(
                        tool("zoom-out", "−")
                            .accessibility_label("缩小")
                            .disabled(current == 0)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                choose(
                                    v,
                                    if current <= 100 {
                                        Scale::Fit
                                    } else {
                                        Scale::Pixels(current - 25)
                                    },
                                    w,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        div()
                            .w(px(40.))
                            .text_center()
                            .text_size(px(12.))
                            .text_color(white())
                            .child(label),
                    )
                    .child(
                        tool("zoom-in", "+")
                            .accessibility_label("放大")
                            .disabled(current >= 175)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                choose(v, Scale::Pixels((current + 25).max(100)), w, cx)
                            })),
                    )
                    .child(div().h(px(15.)).w(px(1.)).bg(rgba(0xffffff44)))
                    .child(
                        Button::new("zoom-fit")
                            .ghost()
                            .h(px(26.))
                            .px_1()
                            .accessibility_label("适应窗口")
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(white())
                                    .child("适应窗口"),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| choose(v, Scale::Fit, w, cx))),
                    ),
            )
    }

    fn profile_section(&self, cx: &Context<Self>) -> Div {
        let profile = self.live.profile;
        let action = |v: &mut Self, profile: Profile, cx: &mut Context<Self>| {
            if v.live.modern && v.live.controls.menu && v.live.profile != profile {
                v.change_profile(profile, cx);
                cx.notify();
            }
        };
        let height = [
            (540, "540p"),
            (720, "720p"),
            (900, "900p"),
            (1080, "1080p"),
            (1440, "2K"),
            (2160, "4K"),
        ];
        let quality = [
            (40, "省流"),
            (56, "流畅"),
            (72, "均衡"),
            (85, "清晰"),
            (95, "精细"),
        ];
        let rate = [
            (10, "10"),
            (15, "15"),
            (24, "24"),
            (30, "30"),
            (45, "45"),
            (60, "60"),
        ];
        v_flex()
            .gap(px(7.))
            .child(
                row("传输分辨率").child(
                    div()
                        .text_color(rgb(MUTED))
                        .text_size(px(12.))
                        .child(self.frame_size_label()),
                ),
            )
            .child(choices(
                "传输分辨率",
                &height,
                profile.height,
                move |v, height, cx| action(v, Profile { height, ..profile }, cx),
                cx,
            ))
            .child(row("画质"))
            .child(choices(
                "画质",
                &quality,
                profile.quality,
                move |v, quality, cx| action(v, Profile { quality, ..profile }, cx),
                cx,
            ))
            .child(
                row("帧率上限").child(div().text_color(rgb(MUTED)).text_size(px(12.)).child("FPS")),
            )
            .child(choices(
                "帧率上限",
                &rate,
                profile.fps,
                move |v, fps, cx| action(v, Profile { fps, ..profile }, cx),
                cx,
            ))
            .child(
                row("网络自适应").child(
                    Switch::new("live-auto")
                        .accessibility_label("网络自适应")
                        .checked(profile.auto)
                        .color(rgb(0x347cff))
                        .on_click(cx.listener(move |v, on: &bool, _, cx| {
                            action(
                                v,
                                Profile {
                                    auto: *on,
                                    ..profile
                                },
                                cx,
                            )
                        })),
                ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(MUTED))
                    .child(if profile.auto {
                        "网络拥堵时自动降档，不改变对方的系统分辨率。"
                    } else {
                        "按所选上限传输，静止画面自动减少发帧。"
                    }),
            )
    }

    pub(super) fn center_panel(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let stats = &self.live.stats;
        let controls = &self.live.controls;
        let summary = h_flex()
            .justify_between()
            .rounded_md()
            .bg(rgb(0xf0f6ff))
            .p(px(10.))
            .gap_2()
            .children(
                [
                    (route(stats), latency(stats)),
                    ("接收帧率", format!("{:.0} fps", stats.fps)),
                    ("接收码率", bitrate(stats.kbps)),
                    ("丢包率", loss(stats)),
                ]
                .into_iter()
                .map(|(label, value)| {
                    v_flex()
                        .gap_1()
                        .child(div().text_size(px(11.)).text_color(rgb(MUTED)).child(label))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
                }),
            );
        let body = v_flex()
            .gap(px(10.))
            .p(px(16.))
            .w_full()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("控制中心"),
                    )
                    .when(self.live.modern, |r| {
                        r.child(
                            Button::new("live-reset")
                                .ghost()
                                .h(px(25.))
                                .px_2()
                                .label("重置传输")
                                .disabled(self.live.profile == Profile::default())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.change_profile(Profile::default(), cx)
                                })),
                        )
                    })
                    .child(
                        Button::new("live-close-panel")
                            .ghost()
                            .size(px(24.))
                            .p_0()
                            .accessibility_label("关闭控制中心")
                            .child(div().text_size(px(19.)).text_color(rgb(MUTED)).child("×"))
                            .on_click(cx.listener(|v, _, w, cx| v.show_center(false, w, cx))),
                    ),
            )
            .child(summary)
            .when_else(
                self.live.modern,
                |p| p.child(self.profile_section(cx)),
                |p| {
                    p.child(
                        div()
                            .text_color(rgb(MUTED))
                            .child("当前连接未启用画质调节，请将两端和服务端更新到最新版本。"),
                    )
                },
            )
            .child(div().h(px(1.)).bg(rgb(LINE)))
            .child(row("显示比例"))
            .child(choices(
                "显示比例",
                &[
                    (Scale::Fit, "等比适应"),
                    (Scale::Pixels(100), "1:1"),
                    (Scale::Pixels(125), "125%"),
                    (Scale::Pixels(150), "150%"),
                    (Scale::Pixels(175), "175%"),
                    (Scale::Stretch, "铺满窗口"),
                ],
                controls.scale,
                |v, scale, cx| {
                    v.live.controls.scale = scale;
                    v.live.controls.pan = point(0.5, 0.5);
                    cx.notify();
                },
                cx,
            ))
            .when(matches!(controls.scale, Scale::Pixels(_)), |p| {
                p.child(
                    div()
                        .text_color(rgb(MUTED))
                        .text_size(px(12.))
                        .child("画面超出窗口时，拖动左下角的导航框查看其他区域。"),
                )
            })
            .child(
                row("显示实时连接信息").child(
                    Switch::new("live-diagnostics")
                        .accessibility_label("显示实时连接信息")
                        .checked(controls.diagnostics)
                        .color(rgb(0x347cff))
                        .on_click(cx.listener(|v, checked: &bool, _, cx| {
                            v.live.controls.diagnostics = *checked;
                            cx.notify();
                        })),
                ),
            );
        // Animate only the overlay, not the stage or its hit-test coordinates.
        // A stable key survives incoming frames and in-place quality changes.
        let card = div()
            .id("live-panel")
            .absolute()
            .right_3()
            .top_2()
            .occlude()
            .overflow_y_scroll()
            .w(px(368.))
            .max_h((w.viewport_size().height - px(BAR + 16.)).max(px(80.)))
            .text_size(px(13.))
            .text_color(rgb(INK))
            .rounded_lg()
            .bg(white())
            .shadow_lg()
            .border_1()
            .border_color(rgb(LINE))
            .child(body);
        let card = if self.settings.reduce_motion {
            card.into_any_element()
        } else {
            card.with_animation(
                "control-center-enter",
                crate::ui::entrance(155),
                |card, t| card.top(px(8. * t)).opacity(0.45 + 0.55 * t),
            )
            .into_any_element()
        };
        // A dedicated backdrop consumes the dismissing click. The picture
        // doesn't register any remote pointer handlers while the panel is open.
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .bg(rgba(0x081d340e))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|v, _, w, cx| {
                            w.prevent_default();
                            cx.stop_propagation();
                            v.show_center(false, w, cx);
                        }),
                    ),
            )
            .child(card)
    }
}
