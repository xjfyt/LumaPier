use super::{
    toolbar::{bitrate, latency, loss, route},
    *,
};
use gpui_kit::component::{
    Disableable, Sizable,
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
            if (v.live.modern || v.live.controls.preset)
                && v.live.controls.menu
                && v.live.profile != profile
            {
                v.change_profile(profile, cx);
                cx.notify();
            }
        };
        let height = [
            (540, "540p"),
            (720, "720p"),
            (900, "900p"),
            (1080, "1080p"),
            (1440, "1440p"),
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
                row(if self.live.modern {
                    "分辨率上限"
                } else {
                    "下次连接的分辨率上限"
                })
                .child(div().text_color(rgb(MUTED)).text_size(px(12.)).child(
                    if self.live.modern {
                        match self.live.source_size {
                            Some((w, h)) => {
                                format!("原屏 {w}×{h}  ·  实收 {}", self.frame_size_label())
                            }
                            None => format!("实收 {}", self.frame_size_label()),
                        }
                    } else {
                        String::new()
                    },
                )),
            )
            .child(choices(
                "传输分辨率",
                &height,
                profile.height,
                // Even reselecting the current cap must turn off adaptive
                // resizing on a 0.1.2 host.
                move |v, height, cx| {
                    action(
                        v,
                        Profile {
                            height,
                            auto: false,
                            ..profile
                        },
                        cx,
                    )
                },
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
                    .child(self.profile_hint(profile)),
            )
    }

    fn profile_hint(&self, profile: Profile) -> &'static str {
        if let Some(note) = self.live.profile_notice {
            return note;
        }
        if !self.live.modern {
            return "仅保存到本机，对方升级并重连后生效。";
        }
        if let Some((sw, sh)) = self.live.source_size
            && let Some(image) = &self.live.image
        {
            let size = image.size(0);
            let cap = u32::from(profile.height);
            let max_w = cap * 16 / 9;
            if sw <= max_w && sh < cap && size.height.0 == sh as i32 {
                return "已收到原屏画面，传输分辨率不会超过对方屏幕。";
            }
            let scale = (cap as f64 / sh as f64)
                .min(max_w as f64 / sw as f64)
                .min(1.);
            if (size.height.0 as f64 + 1.) < scale * sh as f64 {
                return "实收低于目标，正在切换或单帧数据量过大。";
            }
        }
        if profile.auto {
            "网络繁忙时自动调节画质和帧率。"
        } else {
            "手动模式 · 已关闭自适应，不改变对方屏幕设置。"
        }
    }

    fn compatibility_card(&self, cx: &Context<Self>) -> Div {
        let ctl = &self.live.controls;
        let description = if self.live.tools {
            format!(
                "「{}」未启用新版传输。请在对方电脑退出托盘中的旧版，升级或重启 LumaPier 后重新连接。",
                self.live.peer.chars().take(20).collect::<String>()
            )
        } else {
            "当前站点未启用新版传输，请联系管理员检查服务端版本和代理设置。".into()
        };
        v_flex()
            .gap_2()
            .child(row("实际接收画面").child(self.frame_size_label()))
            .child(
                div()
                    .rounded_md()
                    .p_3()
                    .bg(rgb(0xfff5e7))
                    .text_size(px(12.))
                    .text_color(rgb(0x794619))
                    .line_height(px(19.))
                    .child(description)
                    .child(div().child("当前只能调整本地显示和控制，无法改变对方画质。")),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("live-preset")
                            .small()
                            .flex_1()
                            .label("预设下次画质")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.live.controls.preset = !v.live.controls.preset;
                                cx.notify();
                            })),
                    )
                    .when(self.live.tools, |buttons| {
                        buttons.child(
                            Button::new("live-download")
                                .small()
                                .flex_1()
                                .label(if ctl.copied {
                                    "下载链接已复制"
                                } else {
                                    "复制下载链接"
                                })
                                .on_click(cx.listener(|v, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(format!(
                                        "{}/latest",
                                        crate::chrome::RELEASES_URL
                                    )));
                                    v.live.controls.copied = true;
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    pub(super) fn center_panel(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let full_hd = Profile {
            height: 1080,
            quality: 85,
            fps: 30,
            auto: false,
            mbps: 0,
        };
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
                    (
                        route(stats),
                        if self.live.modern {
                            latency(stats)
                        } else {
                            "兼容模式".into()
                        },
                    ),
                    ("接收帧率", format!("{:.0} fps", stats.fps)),
                    ("接收码率", bitrate(stats.kbps)),
                    if stats.lan {
                        ("丢包率", loss(stats))
                    } else {
                        ("解码耗时", format!("{:.1} ms", stats.decode_ms))
                    },
                ]
                .into_iter()
                .map(|(label, value)| {
                    v_flex()
                        .gap_1()
                        .child(div().text_size(px(11.)).text_color(rgb(MUTED)).child(label))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
                }),
            );
        let compact = w.viewport_size().height < px(620.);
        let preset = !self.live.modern && controls.preset;
        let body = v_flex()
            .gap(px(if compact { 5. } else { 10. }))
            .px(px(16.))
            .py(px(if compact { 8. } else { 16. }))
            .w_full()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(17.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if preset {
                                "下次画质"
                            } else {
                                "控制中心"
                            }),
                    )
                    .when(self.live.modern || controls.preset, |r| {
                        r.child(
                            Button::new("live-hd")
                                .ghost()
                                .h(px(25.))
                                .px_2()
                                .bg(rgb(0xeaf2ff))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(0x1662dd))
                                        .child("1080p 清晰"),
                                )
                                .accessibility_label("清晰画质，1080p 上限，30 帧，关闭自适应")
                                .disabled(self.live.profile == full_hd)
                                .on_click(
                                    cx.listener(move |v, _, _, cx| v.change_profile(full_hd, cx)),
                                ),
                        )
                        .child(
                            Button::new("live-reset")
                                .ghost()
                                .h(px(25.))
                                .px_2()
                                .label("重置")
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
            .when_some(stats.relay_reason, |p, note| {
                p.child(div().text_size(px(12.)).text_color(rgb(MUTED)).child(note))
            })
            .when(!self.live.modern && !preset, |p| {
                p.child(self.compatibility_card(cx))
            })
            .when(self.live.modern || controls.preset, |p| {
                p.child(self.profile_section(cx))
            })
            .child(div().h(px(1.)).bg(rgb(LINE)));
        let body = if preset {
            body.child(
                Button::new("live-back")
                    .small()
                    .label("返回控制中心")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.live.controls.preset = false;
                        cx.notify();
                    })),
            )
        } else {
            body.child(row("显示比例"))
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
                .when(!self.live.watch, |p| {
                    p.child(
                        row("允许本机键鼠控制").child(
                            Switch::new("live-input")
                                .accessibility_label("允许本机键鼠控制")
                                .checked(!controls.paused)
                                .color(rgb(0x347cff))
                                .on_click(cx.listener(|v, enabled: &bool, w, cx| {
                                    if !v.live.viewing() || v.live.watch {
                                        return;
                                    }
                                    v.live.controls.paused = !*enabled;
                                    v.show_center(false, w, cx);
                                })),
                        ),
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
                )
        };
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
