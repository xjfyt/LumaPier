use super::{
    toolbar::{bitrate, decode_time, latency, loss, route},
    *,
};
use gpui_kit::component::{
    Disableable, IconName as Glyph, Sizable,
    button::{Button, ButtonVariants},
};

fn row(label: &'static str) -> Div {
    h_flex()
        .justify_between()
        .child(div().font_weight(FontWeight::MEDIUM).child(label))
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
            "已关闭自适应，不改变对方屏幕设置。"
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
}

// Menus sit on the stage so their pointer events never reach the peer.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Section {
    Display,
    Quality,
    Sizing,
    Bandwidth,
    Tools,
    More,
}
use Section::*;

const MENU: f32 = 278.;
const ROW: f32 = 32.;
fn separator() -> Div {
    div()
        .flex_none()
        .w_full()
        .h(px(1.))
        .my(px(4.))
        .bg(rgb(0xe4e7eb))
}
fn note(text: impl Into<SharedString>) -> Div {
    div()
        .px_3()
        .py_1()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn item(
    id: impl Into<ElementId>,
    cx: &Context<Desktop>,
    action: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(px(ROW))
        .flex_none()
        .w_full()
        .px(px(11.))
        .gap(px(12.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|r| r.bg(rgb(0xeef1f4)))
        .on_click(cx.listener(move |v, _, w, cx| action(v, w, cx)))
}
fn label(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().truncate().child(text.into())
}
fn option(
    id: (&'static str, usize),
    title: impl Into<SharedString>,
    selected: bool,
    cx: &Context<Desktop>,
    action: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    item(id, cx, action)
        .child(h_flex().w(px(16.)).justify_center().when(selected, |d| {
            d.child(div().size(px(6.)).rounded_full().bg(rgb(0x2276ee)))
        }))
        .child(label(title))
}
fn panel(id: &'static str, right: f32, top: f32, max_height: Pixels) -> Stateful<Div> {
    v_flex()
        .id(id)
        .absolute()
        .right(px(right))
        .top(px(top))
        .occlude()
        .overflow_y_scroll()
        .w(px(MENU))
        .max_h(max_height)
        .p(px(4.))
        .text_size(px(14.))
        .text_color(rgb(0x171c25))
        .rounded(px(7.))
        .bg(rgb(0xfdfdfe))
        .shadow_lg()
        .border_1()
        .border_color(rgb(0xe1e4e9))
}
fn icon(data: &'static [u8], color: u32) -> impl IntoElement {
    svg().data(data).size(px(16.)).text_color(rgb(color))
}
fn set_profile(v: &mut Desktop, p: Profile, cx: &mut Context<Desktop>) {
    if v.live.controls.menu && (v.live.modern || v.live.controls.preset) && p != v.live.profile {
        v.change_profile(p, cx);
        cx.notify();
    }
}
impl Desktop {
    // Let the pointer cross neighboring rows diagonally on the way into
    // the left flyout. Clicks and the first hover still open immediately.
    fn hover_section(&mut self, section: Section, entered: bool, cx: &mut Context<Self>) {
        let c = &mut self.live.controls;
        if !entered {
            if c.hover.as_ref().is_some_and(|(s, _)| *s == section) {
                c.hover = None;
            }
            return;
        }
        c.hover = None;
        if c.section.is_none() {
            c.section = Some(section);
            cx.notify();
        } else if c.section != Some(section) {
            c.hover = Some((
                section,
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(135))
                        .await;
                    let _ = this.update(cx, |v, cx| {
                        let c = &mut v.live.controls;
                        if c.menu && c.hover.as_ref().is_some_and(|(s, _)| *s == section) {
                            c.section = Some(section);
                            cx.notify();
                        }
                    });
                }),
            ));
        }
    }

    // Only allowlisted local metrics, no peer names, addresses, session
    // identifiers or server-provided text. Copy only on explicit click.
    pub(super) fn diagnostics_summary(&self, cx: &App) -> String {
        let l = &self.live;
        let s = &l.stats;
        let (prepaint, zoom) = l.controls.prepaint.report(cx);
        let mut lines = vec![
            format!(
                "LumaPier {} · {}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS
            ),
            format!("连接方式　{}", route(s)),
            format!("实收画面　{}", self.frame_size_label()),
            format!(
                "传输格式　{}",
                if s.avc {
                    s.frame_format()
                } else if l.atlas {
                    "JPEG · 多区域与滚动"
                } else if l.regions {
                    "JPEG · 单区域"
                } else {
                    "JPEG · 完整画面"
                }
            ),
            format!(
                "接收 {:.1} fps · 解码 {:.1} fps · {}",
                s.received_fps,
                s.fps,
                bitrate(s.kbps)
            ),
            format!("窗口预绘 {prepaint} fps · 显示缩放 {zoom}"),
            format!(
                "往返 {} · 最近解码 {} · 本端 QUIC 丢包 {}",
                latency(s),
                decode_time(s),
                loss(s)
            ),
        ];
        if let Some(status) = s.video_status() {
            lines.push(format!("视频状态　{status}"));
        }
        if let Some(reason) = s.safe_relay_reason() {
            lines.push(format!("中转原因　{reason}"));
        }
        if let Some((w, h)) = l.source_size {
            lines.push(format!("原屏　{w} × {h}"));
        }
        if l.modern {
            let p = l.profile;
            let rate = if l.atlas && p.mbps > 0 {
                format!("{} Mbps", p.mbps)
            } else {
                "自动".to_owned()
            };
            lines.push(format!(
                "上限 {}p / {} fps · 画质 {} · 带宽 {rate}",
                p.height,
                p.fps,
                if p.auto {
                    "自动".into()
                } else {
                    format!("Q{}", p.quality)
                }
            ));
        }
        if let Some(n) = s.region_pct {
            lines.push(format!("局部帧占比　{n}%"));
        }
        if let Some(note) = self.quiet_note() {
            lines.push(note.to_owned());
        }
        lines.join("\n")
    }

    fn flyout(&self, section: Section, cx: &Context<Self>) -> Div {
        let live = &self.live;
        let c = &live.controls;
        let p = live.profile;
        let stats = &live.stats;
        let body = v_flex().flex_none().w_full();
        if !live.modern && !c.preset && matches!(section, Display | Quality | Bandwidth) {
            return body.child(div().p_2().child(self.compatibility_card(cx)));
        }
        match section {
            Display => body
                .when_some(live.source_size, |b, (w, h)| {
                    b.child(note(format!("对方屏幕　{w} × {h}")))
                })
                .child(note(format!("当前画面　{}", self.frame_size_label())))
                .child(separator())
                .child(note(if live.modern {
                    "传输分辨率上限"
                } else {
                    "下次连接的分辨率上限"
                }))
                .children(
                    [
                        (2160, "3840 × 2160　4K"),
                        (1440, "2560 × 1440　2K"),
                        (1080, "1920 × 1080　1080p"),
                        (900, "1600 × 900"),
                        (720, "1280 × 720　720p"),
                        (540, "960 × 540"),
                    ]
                    .into_iter()
                    .map(|(height, name)| {
                        option(
                            ("resolution", height as usize),
                            name,
                            p.height == height,
                            cx,
                            move |v, _, cx| {
                                set_profile(
                                    v,
                                    Profile {
                                        height,
                                        ..v.live.profile
                                    },
                                    cx,
                                )
                            },
                        )
                    }),
                )
                .child(separator())
                .child(note(self.profile_hint(p))),
            Quality => body
                .children(
                    [
                        (0, "自动", 0),
                        (95, "精细", 30),
                        (85, "超清", 14),
                        (72, "高清", 8),
                        (56, "流畅", 4),
                        (40, "省流", 2),
                    ]
                    .into_iter()
                    .map(|(quality, name, target)| {
                        let auto = quality == 0;
                        let selected = if auto {
                            p.auto
                        } else {
                            !p.auto && p.quality == quality
                        };
                        let mbps = if live.atlas { target } else { 0 };
                        option(
                            ("quality", quality as usize),
                            name,
                            selected,
                            cx,
                            move |v, _, cx| {
                                set_profile(
                                    v,
                                    Profile {
                                        quality: if auto { 72 } else { quality },
                                        auto,
                                        mbps,
                                        ..v.live.profile
                                    },
                                    cx,
                                )
                            },
                        )
                        .when(mbps > 0, |r| {
                            r.child(div().text_color(rgb(MUTED)).text_size(px(12.)).child(
                                if selected && p.mbps != mbps {
                                    "自定义".into()
                                } else {
                                    format!("{mbps} Mbps")
                                },
                            ))
                        })
                    }),
                )
                .child(separator())
                .children([60, 45, 30, 24, 15, 10].into_iter().map(|fps| {
                    option(
                        ("fps", fps as usize),
                        format!("{fps} 帧"),
                        p.fps == fps,
                        cx,
                        move |v, _, cx| {
                            set_profile(
                                v,
                                Profile {
                                    fps,
                                    ..v.live.profile
                                },
                                cx,
                            )
                        },
                    )
                }))
                .child(separator())
                .child(
                    item("live-reset", cx, |v, _, cx| {
                        set_profile(v, Profile::default(), cx)
                    })
                    .child(crate::ui::glyph(Glyph::RefreshCw, INK))
                    .child("恢复默认画质"),
                )
                .child(note(self.profile_hint(p))),
            Sizing => body
                .children(
                    [
                        (Scale::Fit, "自适应窗口"),
                        (Scale::Pixels(100), "实际大小　1:1"),
                        (Scale::Pixels(125), "缩放　125%"),
                        (Scale::Pixels(150), "缩放　150%"),
                        (Scale::Pixels(175), "缩放　175%"),
                        (Scale::Stretch, "铺满窗口"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (scale, name))| {
                        option(("scale", i), name, c.scale == scale, cx, move |v, w, cx| {
                            v.live.controls.scale = scale;
                            v.live.controls.pan = point(0.5, 0.5);
                            v.show_center(false, w, cx);
                        })
                    }),
                )
                .child(separator())
                .child(note({
                    let zoom = c.prepaint.report(cx).1;
                    match c.scale {
                        Scale::Pixels(100) => {
                            format!("当前显示 {zoom}。画面超出窗口时，拖动左下角导航框可移动视野。")
                        }
                        _ => format!("当前显示 {zoom}。选“实际大小”可按 1:1 查看收到的画面。"),
                    }
                })),
            Bandwidth if !live.atlas => body.child(note(
                "当前连接使用自动带宽。两台电脑和服务端升级后，可手动设置目标码率。",
            )),
            Bandwidth => body
                .child(note("视频目标码率"))
                .children([0, 1, 2, 4, 8, 14, 30, 50, 100].into_iter().map(|mbps| {
                    option(
                        ("mbps", mbps as usize),
                        if mbps == 0 {
                            "自动".into()
                        } else {
                            format!("{mbps} Mbps")
                        },
                        p.mbps == mbps,
                        cx,
                        move |v, _, cx| {
                            set_profile(
                                v,
                                Profile {
                                    mbps,
                                    ..v.live.profile
                                },
                                cx,
                            )
                        },
                    )
                }))
                .child(separator())
                .child(note(
                    live.profile_notice
                        .unwrap_or("码率越低越省流量。画面变化较大时，帧率可能降低。"),
                )),
            Tools => body
                .when(!live.watch, |b| {
                    b.child(option(
                        ("pause", 0),
                        "暂停键鼠控制",
                        c.paused,
                        cx,
                        |v, w, cx| {
                            if v.live.viewing() && !v.live.watch {
                                v.live.controls.paused = !v.live.controls.paused;
                                v.show_center(false, w, cx);
                            }
                        },
                    ))
                })
                .child(option(
                    ("hud", 0),
                    "显示网络状态",
                    c.diagnostics,
                    cx,
                    |v, w, cx| {
                        v.live.controls.diagnostics = !v.live.controls.diagnostics;
                        v.show_center(false, w, cx);
                    },
                )),
            More => body
                .child(
                    div().p_3().child(
                        v_flex()
                            .gap(px(5.))
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .children({
                                let (prepaint, zoom) = c.prepaint.report(cx);
                                [
                                    ("连接方式", route(stats).to_owned()),
                                    (
                                        "画面",
                                        format!(
                                            "{} · {}",
                                            self.frame_size_label(),
                                            stats.frame_format()
                                        ),
                                    ),
                                    ("接收帧率", format!("{:.0} fps", stats.received_fps)),
                                    ("解码帧率", format!("{:.0} fps", stats.fps)),
                                    ("窗口预绘", format!("{prepaint} fps")),
                                    ("显示缩放", zoom),
                                    ("接收码率", bitrate(stats.kbps)),
                                    (
                                        "往返延迟",
                                        if live.modern {
                                            latency(stats)
                                        } else {
                                            "—".into()
                                        },
                                    ),
                                    ("解码用时", decode_time(stats)),
                                    ("本端丢包率", loss(stats)),
                                ]
                                .into_iter()
                                .map(|(k, v)| row(k).child(v))
                            })
                            .when_some(stats.video_status(), |b, status| {
                                b.child(row("视频状态").child(status))
                            })
                            .when_some(stats.region_pct, |b, n| {
                                b.child(row("局部帧占比").child(format!("{n}%")))
                            })
                            .when_some(self.quiet_note(), |b, text| {
                                b.child(div().text_color(rgb(MUTED)).child(text))
                            }),
                    ),
                )
                .when(stats.path == crate::live::MediaPath::Tailnet, |b| {
                    b.child(note(
                        "画面通过 Tailscale 传输。底层可能直连或经 Tailscale 中继。",
                    ))
                })
                .when_some(stats.safe_relay_reason(), |b, text| {
                    b.child(note(format!("中转原因　{text}")))
                })
                .child(separator())
                .child(
                    item("copy-diagnostics", cx, |v, _, cx| {
                        let text = v.diagnostics_summary(cx);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        v.live.controls.stats_copied = true;
                        cx.notify();
                    })
                    .child(crate::ui::glyph(Glyph::Copy, INK))
                    .child(if c.stats_copied {
                        "已复制连接信息"
                    } else {
                        "复制连接信息"
                    }),
                ),
        }
    }

    pub(super) fn center_panel(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = &self.live.controls;
        let full = w.is_fullscreen();
        let right = if cfg!(target_os = "macos") || (full && !cfg!(windows)) {
            8.
        } else {
            110.
        };
        let available = (w.viewport_size().height - px(BAR + 8.)).max(px(80.));
        let root = panel("center-menu", right, 0., available)
            .children(
                [
                    (Display, "显示屏 1", Glyph::LayoutDashboard),
                    (Quality, "画质", Glyph::Eye),
                    (Sizing, "窗口", Glyph::LayoutDashboard),
                    (Bandwidth, "带宽", Glyph::Network),
                    (Tools, "工具", Glyph::Settings),
                    (More, "更多", Glyph::Info),
                ]
                .into_iter()
                .map(|(section, name, g)| {
                    v_flex()
                        .flex_none()
                        .child(
                            item(("menu", section as usize), cx, move |v, _, cx| {
                                v.live.controls.hover = None;
                                v.live.controls.section = Some(section);
                                cx.notify();
                            })
                            .on_hover(cx.listener(move |v, entered: &bool, _, cx| {
                                v.hover_section(section, *entered, cx)
                            }))
                            .when(c.section == Some(section), |r| r.bg(rgb(0xeff2f5)))
                            .child(if section == Display {
                                icon(toolbar::SCREEN, INK).into_any_element()
                            } else {
                                crate::ui::glyph(g, INK).into_any_element()
                            })
                            .child(label(if section == Display {
                                format!("{name}（{}）", self.frame_size_label())
                            } else {
                                name.to_owned()
                            }))
                            .child(crate::ui::glyph(Glyph::ChevronRight, MUTED)),
                        )
                        .when(section == Display, |b| b.child(separator()))
                }),
            )
            .child(separator())
            .child(
                item("live-fullscreen", cx, |v, w, cx| {
                    v.show_center(false, w, cx);
                    w.toggle_fullscreen();
                })
                .child(icon(
                    if full {
                        toolbar::RESTORE
                    } else {
                        toolbar::FULL
                    },
                    INK,
                ))
                .child(label(if full { "退出全屏" } else { "全屏" }))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(MUTED))
                        .child("Ctrl+Alt+F"),
                ),
            )
            .child(separator())
            .child(
                item("live-disconnect", cx, |v, w, cx| {
                    v.stop_live(cx);
                    if !cfg!(windows) && w.is_fullscreen() {
                        w.toggle_fullscreen();
                    }
                })
                .text_color(rgb(0xd63c44))
                .child(icon(toolbar::END, 0xd63c44))
                .child(if self.live.watch {
                    "退出观看"
                } else {
                    "退出远控"
                }),
            );
        let root = if self.settings.reduce_motion {
            root.into_any_element()
        } else {
            root.with_animation(
                "control-center-enter",
                crate::ui::entrance(115),
                |card, t| card.opacity(0.60 + 0.40 * t),
            )
            .into_any_element()
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(div().absolute().top_0().left_0().size_full().on_mouse_down(
                MouseButton::Left,
                cx.listener(|v, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    v.show_center(false, w, cx);
                }),
            ))
            .child(root)
            .when_some(c.section, |overlay, s| {
                let top = match s {
                    Display => 0.,
                    Quality => 9.,
                    More => (f32::from(available) - 392.).clamp(0., 169.),
                    _ => 9. + s as usize as f32 * ROW,
                };
                overlay.child(
                    panel(
                        "center-submenu",
                        right + MENU - 1.,
                        top,
                        available - px(top),
                    )
                    .child(self.flyout(s, cx)),
                )
            })
    }
}
