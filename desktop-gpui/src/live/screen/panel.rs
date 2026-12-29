use super::{
    toolbar::{bitrate, decode_time, latency, loss, route},
    *,
};
use gpui_kit::component::{
    Disableable, Sizable,
    button::{Button, ButtonVariants},
};
use gpui_kit_assets::IconName as Glyph;

#[path = "phone_profile.rs"]
mod phone_profile;

fn metric(label: &'static str, value: impl Into<SharedString>) -> Div {
    h_flex()
        .items_start()
        .gap_2()
        .child(div().flex_none().text_color(rgb(MUTED)).child(label))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_normal()
                .text_right()
                .font_weight(FontWeight::MEDIUM)
                .child(value.into()),
        )
}

impl Desktop {
    pub(super) fn zoom_tools(&self, fullscreen: bool, cx: &Context<Self>) -> Div {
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
                    .when(fullscreen, |tools| {
                        tools
                            .child(div().text_size(px(12.)).text_color(rgb(0xc3d4ec)).child(
                                if !self.live.input_permitted() {
                                    "仅观看"
                                } else {
                                    "控制已暂停"
                                },
                            ))
                            .child(div().h(px(15.)).w(px(1.)).bg(rgba(0xffffff44)))
                    })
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
            .child(metric("实际接收画面", self.frame_size_label()))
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

const MENU: f32 = 260.;
const FLYOUT: f32 = 330.;
const GAP: f32 = 2.;
const EDGE: f32 = 8.;
const ROW: f32 = 32.;
const DANGER: u32 = 0xd63c44;

// The minimal asset bundle does not ship every named outline icon.
// Keep all six section icons available in the standalone client.
const QUALITY: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" stroke-linecap="round" fill="none"><path d="M3 7h4m5 0h9M3 17h9m5 0h4"/><circle cx="9.5" cy="7" r="2.5"/><circle cx="14.5" cy="17" r="2.5"/></g></svg>"#;
const WINDOW: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" stroke-linecap="round" fill="none"><rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 9h18M7 6.5h.1m3 0h.1"/></g></svg>"#;
const BANDWIDTH: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" stroke-linecap="round" fill="none"><path d="M4.5 18a9 9 0 1 1 15 0M13 13l4-4M5 13h1m1-5 1 1m4-3v1m6 6h1"/><circle cx="12" cy="14" r="1.6"/></g></svg>"#;
const TOOLS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M20.5 6.6a6 6 0 0 1-7.4 7.7l-6 6a2.5 2.5 0 0 1-3.5-3.5l6-6a6 6 0 0 1 7.7-7.4l-3.9 3.9.7 2.5 2.5.7z" stroke="black" stroke-width="1.8" stroke-linejoin="round" fill="none"/></svg>"#;
const MORE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" fill="none"><rect x="3" y="3" width="7" height="7" rx="1.5"/><rect x="14" y="3" width="7" height="7" rx="1.5"/><rect x="3" y="14" width="7" height="7" rx="1.5"/><rect x="14" y="14" width="7" height="7" rx="1.5"/></g></svg>"#;

struct MenuLayout {
    right: f32,
    top: f32,
    available: f32,
    width: f32,
    single: bool,
}

impl MenuLayout {
    fn new(width: f32, height: f32, bar: f32, anchor: f32) -> Self {
        // First move the pair away from the caption buttons. If even that
        // would clip a column, navigate within a single panel instead.
        let inner = (width - 2. * EDGE).max(0.);
        let single = inner < MENU + GAP + FLYOUT;
        let width = if single { FLYOUT.min(inner) } else { MENU };
        let footprint = if single { width } else { MENU + GAP + FLYOUT };
        let top = if bar == 0. { 58. } else { 4. };
        Self {
            right: anchor.min(EDGE + inner - footprint).max(EDGE),
            top,
            available: (height - bar - top - EDGE).max(0.),
            width,
            single,
        }
    }

    fn offset(&self, section: Section) -> f32 {
        if self.single {
            return 0.;
        }
        let (preferred, space): (f32, f32) = match section {
            Display => return 0.,
            Quality => (9., 510.),
            Sizing => (9. + 2. * ROW, 285.),
            Bandwidth => (9. + 3. * ROW, 380.),
            Tools => (9. + 4. * ROW, 2. * ROW + 10.),
            More => (9. + 5. * ROW, 450.),
        };
        preferred.min((self.available - space).max(0.))
    }
}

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
        .whitespace_normal()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(rgb(MUTED))
        .child(text.into())
}
fn item(
    id: impl Into<ElementId>,
    highlight: u32,
    cx: &Context<Desktop>,
    action: impl Fn(&mut Desktop, &mut Window, &mut Context<Desktop>) + 'static,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .group("control-item")
        .h(px(ROW))
        .flex_none()
        .w_full()
        .px(px(8.))
        .gap(px(8.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|r| r.bg(rgb(highlight)).text_color(white()))
        .active(|r| r.opacity(0.85))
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
    item(id, crate::ui::BLUE, cx, action)
        .gap_0()
        .child(h_flex().w(px(20.)).flex_none().when(selected, |d| {
            d.child(menu_glyph(Glyph::Check, 16., crate::ui::BLUE))
        }))
        .child(label(title))
}
fn panel(
    id: impl Into<ElementId>,
    right: f32,
    top: f32,
    width: f32,
    max_height: f32,
) -> Stateful<Div> {
    v_flex()
        .id(id)
        .absolute()
        .right(px(right))
        .top(px(top))
        .occlude()
        .overflow_y_scroll()
        .w(px(width))
        .max_h(px(max_height))
        .p(px(4.))
        .text_size(px(14.))
        .text_color(rgb(INK))
        .rounded(px(10.))
        .bg(rgba(0xfafbfdf7))
        .shadow_lg()
        .border_1()
        .border_color(rgb(0xe1e4e9))
}
fn menu_glyph(name: Glyph, size: f32, color: u32) -> impl IntoElement {
    svg()
        .path(name.path())
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
        .group_hover("control-item", |i| i.text_color(white()))
}
fn icon(data: &'static [u8], color: u32) -> impl IntoElement {
    svg()
        .data(data)
        .size(px(17.))
        .flex_none()
        .text_color(rgb(color))
        .group_hover("control-item", |i| i.text_color(white()))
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
                if !s.received_any {
                    if l.image.is_none() {
                        "等待画面"
                    } else {
                        "等待统计"
                    }
                } else if s.avc {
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
            if l.android_host() {
                format!("最近解码 {}", decode_time(s))
            } else {
                format!(
                    "往返 {} · 最近解码 {} · 本端 QUIC 丢包 {}",
                    latency(s),
                    decode_time(s),
                    loss(s)
                )
            },
        ];
        if let Some(summary) = l.startup_summary() {
            lines.push(summary);
        }
        if let Some(status) = s.video_status() {
            lines.push(format!("视频状态　{status}"));
        }
        if let Some(reason) = s.safe_relay_reason() {
            lines.push(format!("中转原因　{reason}"));
        }
        if let Some((w, h)) = l.source_size {
            lines.push(format!("原屏　{w} × {h}"));
        }
        if l.android_host() {
            let p = l.profile;
            lines.push(format!(
                "Android · {} · {}",
                self.phone_orientation(),
                if !self.live.input_permitted() {
                    "仅观看"
                } else if l.controls.paused {
                    "控制已暂停"
                } else {
                    "触控"
                }
            ));
            lines.push(format!(
                "短边上限 {} px · {} fps · JPEG Q{} · 拥堵降帧 {}",
                p.height,
                p.fps,
                p.quality,
                if p.auto { "开启" } else { "关闭" }
            ));
            if let Some(note) = self.phone_route_note() {
                lines.push(note.to_owned());
            }
        } else if l.modern {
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
        if live.android_host() && matches!(section, Display | Quality) {
            return phone_profile::body(self, section, cx);
        }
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
                            r.child(
                                div()
                                    .text_color(rgb(MUTED))
                                    .group_hover("control-item", |d| d.text_color(white()))
                                    .text_size(px(12.))
                                    .child(if selected && p.mbps != mbps {
                                        "自定义".into()
                                    } else {
                                        format!("{mbps} Mbps")
                                    }),
                            )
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
                    item("live-reset", crate::ui::BLUE, cx, |v, _, cx| {
                        set_profile(v, Profile::default(), cx)
                    })
                    .child(menu_glyph(Glyph::RefreshCw, 17., INK))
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
                    .filter(|(_, (scale, _))| !live.android_host() || *scale != Scale::Stretch)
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
                            format!("当前显示 {zoom}。拖动左下角导航框可移动视野。")
                        }
                        _ => format!("当前显示 {zoom}。选择“实际大小”可按 1:1 查看。"),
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
                .when(
                    live.android_host()
                        && self.live.input_permitted()
                        && !c.paused
                        && live.image.is_some(),
                    |b| {
                        b.children(phone::ACTIONS.into_iter().enumerate().map(|(i, action)| {
                            item(("phone-action", i), crate::ui::BLUE, cx, move |v, w, cx| {
                                v.phone_action(action, w, cx)
                            })
                            .child(icon(action.icon, INK))
                            .child(label(action.label))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(MUTED))
                                    .group_hover("control-item", |d| d.text_color(white()))
                                    .child(action.shortcut),
                            )
                        }))
                        .child(separator())
                        .child(note("左键点击或拖动，右键长按，中键返回，滚轮滑动。"))
                        .child(separator())
                    },
                )
                .when(self.live.input_permitted(), |b| {
                    b.child(option(
                        ("pause", 0),
                        if live.android_host() {
                            "暂停手机控制"
                        } else {
                            "暂停键鼠控制"
                        },
                        c.paused,
                        cx,
                        |v, w, cx| {
                            if v.live.viewing() && v.live.input_permitted() {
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
                    item("copy-diagnostics", crate::ui::BLUE, cx, |v, _, cx| {
                        let text = v.diagnostics_summary(cx);
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        v.live.controls.stats_copied = true;
                        cx.notify();
                    })
                    .child(menu_glyph(
                        if c.stats_copied {
                            Glyph::Check
                        } else {
                            Glyph::Copy
                        },
                        17.,
                        INK,
                    ))
                    .child(if c.stats_copied {
                        "已复制连接信息"
                    } else {
                        "复制连接信息"
                    }),
                )
                .child(separator())
                .when_some(live.startup_summary(), |b, summary| {
                    b.child(note(summary)).child(separator())
                })
                .child(
                    div().px_2().py_1().child(
                        v_flex()
                            .gap(px(6.))
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .children({
                                let (prepaint, zoom) = c.prepaint.report(cx);
                                [
                                    ("连接方式", route(stats).to_owned()),
                                    ("实收画面", self.frame_summary()),
                                    ("接收帧率", format!("{:.0} fps", stats.received_fps)),
                                    ("解码帧率", format!("{:.0} fps", stats.fps)),
                                    ("窗口预绘", format!("{prepaint} fps")),
                                    ("显示缩放", zoom),
                                    ("接收码率", bitrate(stats.kbps)),
                                    ("解码用时", decode_time(stats)),
                                ]
                                .into_iter()
                                .map(|(k, v)| metric(k, v))
                            })
                            .when(!live.android_host(), |b| {
                                let rtt = if live.modern {
                                    latency(stats)
                                } else {
                                    "—".into()
                                };
                                b.child(metric("往返延迟", rtt))
                                    .child(metric("本端丢包率", loss(stats)))
                            })
                            .when_some(stats.video_status(), |b, status| {
                                b.child(metric("视频状态", status))
                            })
                            .when_some(stats.region_pct, |b, n| {
                                b.child(metric("局部帧占比", format!("{n}%")))
                            })
                            .when_some(self.quiet_note(), |b, text| {
                                b.child(
                                    div().whitespace_normal().text_color(rgb(MUTED)).child(text),
                                )
                            }),
                    ),
                )
                .when(stats.path == crate::live::MediaPath::Tailnet, |b| {
                    b.child(note("Tailscale 可能通过直连或中继传输画面。"))
                })
                .when_some(stats.safe_relay_reason(), |b, text| {
                    b.child(note(format!("中转原因　{text}")))
                })
                .when_some(self.phone_route_note(), |b, text| b.child(note(text))),
        }
    }

    pub(super) fn center_panel(&self, w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = &self.live.controls;
        let full = w.is_fullscreen();
        let bar = super::toolbar_height(w, self.live.image.is_some());
        let anchor = if cfg!(target_os = "macos") || bar == 0. || (full && !cfg!(windows)) {
            EDGE
        } else {
            110.
        };
        let viewport = w.viewport_size();
        let phone = self.live.android_host();
        let layout = MenuLayout::new(viewport.width.into(), viewport.height.into(), bar, anchor);
        let root = panel(
            "center-menu",
            layout.right,
            layout.top,
            layout.width,
            layout.available,
        )
        .children(
            [
                if phone {
                    (Display, "手机 · 传输分辨率", phone::PHONE)
                } else {
                    (Display, "主屏 · 传输分辨率", toolbar::SCREEN)
                },
                (Quality, "画质", QUALITY),
                (Sizing, "窗口", WINDOW),
                (Bandwidth, "带宽", BANDWIDTH),
                (Tools, if phone { "手机工具" } else { "工具" }, TOOLS),
                (More, if phone { "连接诊断" } else { "更多" }, MORE),
            ]
            .into_iter()
            .filter(|(section, _, _)| !phone || *section != Bandwidth)
            .map(|(section, name, g)| {
                let selected = c.section == Some(section);
                v_flex()
                    .flex_none()
                    .child(
                        item(
                            ("menu", section as usize),
                            crate::ui::BLUE,
                            cx,
                            move |v, _, cx| {
                                v.live.controls.hover = None;
                                v.live.controls.section = Some(section);
                                cx.notify();
                            },
                        )
                        .when(!layout.single, |r| {
                            r.on_hover(cx.listener(move |v, entered: &bool, _, cx| {
                                v.hover_section(section, *entered, cx)
                            }))
                        })
                        .when(selected, |r| r.bg(rgb(crate::ui::BLUE)).text_color(white()))
                        .child(icon(g, if selected { 0xffffff } else { INK }))
                        .child(label(name))
                        .child(menu_glyph(
                            Glyph::ChevronRight,
                            18.,
                            if selected { 0xffffff } else { MUTED },
                        )),
                    )
                    .when(section == Display, |b| b.child(separator()))
            }),
        )
        .child(separator())
        .child(
            item("live-fullscreen", crate::ui::BLUE, cx, |v, w, cx| {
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
                    .group_hover("control-item", |d| d.text_color(white()))
                    .child("Ctrl+Alt+F"),
            ),
        )
        .child(separator())
        .child(
            item("live-disconnect", DANGER, cx, |v, w, cx| {
                v.stop_live(cx);
                if !cfg!(windows) && w.is_fullscreen() {
                    w.toggle_fullscreen();
                }
            })
            .text_color(rgb(DANGER))
            .child(icon(toolbar::END, DANGER))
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
                crate::ui::entrance(120),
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
            .when(!layout.single || c.section.is_none(), |overlay| {
                overlay.child(root)
            })
            .when_some(c.section, |overlay, s| {
                let offset = if phone {
                    // Touch actions need more vertical space and there is no bitrate row.
                    match s {
                        Tools => (9. + 3. * ROW).min((layout.available - 270.).max(0.)),
                        More => (9. + 4. * ROW).min((layout.available - 460.).max(0.)),
                        _ => layout.offset(s),
                    }
                } else {
                    layout.offset(s)
                };
                let right = if layout.single {
                    layout.right
                } else {
                    layout.right + MENU + GAP
                };
                overlay.child(
                    panel(
                        ("center-submenu", s as usize),
                        right,
                        layout.top + offset,
                        if layout.single { layout.width } else { FLYOUT },
                        layout.available - offset,
                    )
                    .when(layout.single, |b| {
                        b.child(
                            item("control-back", crate::ui::BLUE, cx, |v, _, cx| {
                                v.live.controls.section = None;
                                v.live.controls.hover = None;
                                cx.notify();
                            })
                            .child(menu_glyph(Glyph::ChevronLeft, 17., INK))
                            .child("返回控制中心"),
                        )
                        .child(separator())
                    })
                    .child(self.flyout(s, cx)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{EDGE, FLYOUT, GAP, MenuLayout, More, Tools};

    #[test]
    fn menu_fits_the_stage_below_the_bar_or_floating_handle() {
        for (bar, anchor, top) in [(46., 110., 4.), (0., 8., 58.)] {
            let layout = MenuLayout::new(740., 560., bar, anchor);
            assert!(!layout.single);
            assert_eq!(
                (layout.right, layout.top, layout.width),
                (anchor, top, 260.)
            );
            assert_eq!(bar + layout.top + layout.available, 552.);
            assert!(740. - layout.right - layout.width - GAP - FLYOUT >= EDGE);
        }
    }

    #[test]
    fn narrow_menu_keeps_the_edges_clear_and_switches_to_one_page() {
        let pair = MenuLayout::new(608., 420., 46., 110.);
        assert!(!pair.single);
        assert_eq!(pair.right, 8.);
        assert_eq!(pair.offset(More), 0.);
        let single = MenuLayout::new(320., 420., 46., 110.);
        assert!(single.single);
        assert_eq!((single.width, single.right), (304., 8.));
        assert_eq!(single.offset(Tools), 0.);
    }
}
