//! Navigation rows share three fixed tracks. A selection must not move the content.
use super::*;
use crate::ui::{BLUE, INK, LINE, MUTED, device_name, glyph};
use component::{IconName as Glyph, h_flex, v_flex};
use gpui_kit::prelude::*;

const ICON_X: f32 = 42.;
const LABEL_X: f32 = 74.;
const ROW_HEIGHT: f32 = 36.;
const ROW_GAP: f32 = 4.;
const GUTTER: f32 = 4.;

fn symbol(body: &'static str, size: f32, color: u32) -> impl IntoElement {
    let markup =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{body}</svg>"#);
    svg()
        .data(markup.as_bytes())
        .size(px(size))
        .text_color(rgb(color))
        .flex_none()
}

fn platform_mark(platform: &str) -> &'static str {
    let name = platform.to_ascii_lowercase();
    if name.starts_with("win") {
        r#"<path d="M2 2h9v9H2zM13 2h9v9h-9zM2 13h9v9H2zM13 13h9v9h-9z"/>"#
    } else if name.starts_with("mac")
        || name.contains("os x")
        || name.starts_with("ios")
        || name.contains("ipad")
        || name.contains("iphone")
    {
        r#"<path d="M16.9 1c.1 2.9-2 5-4.7 5.2C12.1 3.7 14.4 1.3 16.9 1ZM20.5 8.4c-3.4 2.4-3.1 6.3.4 8.1-1.1 2.9-3.4 6.1-5.2 6.1-1.2 0-2.2-.9-3.7-.9-1.4 0-2.5.9-3.8.9-2.8 0-6.4-6.3-5.9-10.7.4-3.2 2.7-5.5 5.7-5.5 1.6 0 2.9 1.1 4 1.1 1 0 2.5-1.1 4.3-1.1 1.8 0 3.2.6 4.2 2Z"/>"#
    } else if name.contains("android") {
        r#"<path d="M2 17a10 10 0 0 1 4.8-8.5L4.4 4.6l1.1-.7 2.5 4a10 10 0 0 1 8 0l2.5-4 1.1.7-2.4 3.9A10 10 0 0 1 22 17Z M8 13a1.15 1.15 0 1 0-2.3 0A1.15 1.15 0 1 0 8 13M18.3 13a1.15 1.15 0 1 0-2.3 0A1.15 1.15 0 1 0 18.3 13" fill-rule="evenodd"/>"#
    } else if name.contains("linux") {
        r#"<path d="m3 5 7 7-7 7m9 0h9" stroke="black" stroke-width="2.5" fill="none" stroke-linecap="round"/>"#
    } else {
        r#"<path d="M2 4h20v13H2zM7 21h10M12 17v4" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"/>"#
    }
}

pub(super) fn platform_badge(os: &str, offline: bool, size: f32) -> Div {
    h_flex()
        .flex_none()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.19))
        .bg(rgb(if offline { 0xaeb5c0 } else { 0x3783ff }))
        .child(symbol(platform_mark(os), size * 0.82, 0xffffff))
}
pub(super) fn platform_icon(os: &str, offline: bool) -> Div {
    platform_badge(os, offline, 24.)
}

fn row(active: bool) -> Div {
    h_flex()
        .relative()
        .w_full()
        .flex_none()
        .h(px(ROW_HEIGHT))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0xe6edf3)))
        .when(active, |s| {
            s.bg(rgb(0xe2e9ee)).child(
                div()
                    .absolute()
                    .left_0()
                    .w(px(4.))
                    .rounded_full()
                    .bg(rgb(0x417eff))
                    .with_animation("selection-marker", ui::entrance(140), |bar, t| {
                        let height = 6. + t * 10.;
                        bar.h(px(height)).top(px((ROW_HEIGHT - height) / 2.))
                    }),
            )
        })
}

// Clip the group instead of resizing individual rows. At rest collapsed
// children leave the element tree entirely, including their hit targets.
fn group(id: &'static str, open: bool, rows: Vec<AnyElement>, reduced: bool) -> AnyElement {
    let height = rows.len() as f32 * (ROW_HEIGHT + ROW_GAP);
    let body = v_flex()
        .flex_none()
        .pt(px(ROW_GAP))
        .gap(px(ROW_GAP))
        .children(rows);
    let clip = v_flex().flex_none().overflow_hidden();
    let layout = move |clip: Div, t: f32| {
        let t = t.clamp(0., 1.);
        clip.h(px(t * height))
            .when(t > 0., |d| d.child(body.opacity(t.sqrt())))
    };
    let target = if open { 1. } else { 0. };
    if reduced {
        layout(clip, target).into_any_element()
    } else {
        clip.with_spring(id, ui::move_to(target), layout)
            .into_any_element()
    }
}

fn tracks(icon: impl IntoElement, label: impl Into<SharedString>, online: bool) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .child(
            h_flex()
                .flex_none()
                .w(px(ICON_X - GUTTER))
                .justify_end()
                .pr(px(9.))
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .when(online, |s| s.bg(rgb(0x26d65b))),
                ),
        )
        .child(h_flex().flex_none().w(px(LABEL_X - ICON_X)).child(icon))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}

fn nav_symbol(page: Page) -> impl IntoElement {
    let art = match page {
        Page::Assist => {
            r#"<rect x="2" y="11" width="10" height="10" rx="2.5"/><rect x="12" y="2" width="10" height="10" rx="2.5"/><path d="M4 9V7q0-3 3-3h3v2H7q-1 0-1 1v2zm16 5v3q0 3-3 3h-3v-2h3q1 0 1-1v-3z"/>"#
        }
        Page::Recent => {
            r#"<path fill-rule="evenodd" d="M1 12a11 11 0 1 0 22 0a11 11 0 1 0-22 0M11 5h2v6.5l4.6 3.2-1.2 1.8-5.4-4z"/>"#
        }
        Page::Favorites => {
            r#"<path fill-rule="evenodd" d="M4 2h16q2 0 2 2v19l-10-5-10 5V4q0-2 2-2M12 5l-1.7 3.6L6.5 9l2.8 2.8-.7 3.8L12 14l3.4 1.6-.7-3.8L17.5 9l-3.8-.4z"/>"#
        }
        _ => {
            r#"<circle cx="6.5" cy="6.5" r="5"/><circle cx="17.5" cy="6.5" r="5"/><circle cx="6.5" cy="17.5" r="5"/><circle cx="17.5" cy="17.5" r="5"/>"#
        }
    };
    symbol(art, 20., 0x438cff)
}

impl Desktop {
    fn section(&self, devices: bool, cx: &Context<Self>) -> impl IntoElement {
        let (id, label, expanded, art) = if devices {
            (
                "section-devices",
                "我的设备",
                self.devices_expanded,
                r#"<g stroke="black" fill="none" stroke-width="1.5" stroke-linejoin="round"><rect x="1" y="4" width="14" height="11" rx="2"/><path d="M4 19h5"/><rect x="11" y="9" width="12" height="11" rx="1.5"/></g>"#,
            )
        } else {
            (
                "section-assist",
                "远程协助",
                self.assist_expanded,
                r#"<g stroke="black" fill="none" stroke-width="1.5"><rect x="2" y="12" width="10" height="8" rx="2"/><rect x="12" y="4" width="10" height="8" rx="2"/><path d="M2 9V7q0-3 3-3h4m13 11v2q0 3-3 3h-4"/></g>"#,
            )
        };
        row(false)
            .id(id)
            .px_3()
            .gap_2()
            .child(symbol(art, 18., INK))
            .child(label)
            .child(div().flex_1())
            .child(
                glyph(
                    if expanded {
                        Glyph::ChevronUp
                    } else {
                        Glyph::ChevronDown
                    },
                    INK,
                )
                .size(px(14.)),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if devices {
                    v.devices_expanded = !v.devices_expanded;
                } else {
                    v.assist_expanded = !v.assist_expanded;
                }
                cx.notify();
            }))
    }
    fn nav(
        &self,
        id: &'static str,
        label: &'static str,
        page: Page,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        row(self.page == page)
            .id(id)
            .child(tracks(nav_symbol(page), label, false))
            .on_click(cx.listener(move |v, _, window, cx| {
                if page == Page::Directory {
                    v.show_all_devices(window, cx);
                } else {
                    v.go(page, cx);
                }
            }))
    }
    pub(super) fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mut devices = Vec::with_capacity(11);
        devices.push(
            row(self.page == Page::Local)
                .id("local-device")
                .pr_3()
                .child(tracks(
                    platform_badge(account::local_platform(), false, 20.),
                    self.local_name.clone(),
                    true,
                ))
                .child(
                    div()
                        .ml_1()
                        .text_size(px(11.))
                        .text_color(rgb(BLUE))
                        .bg(rgb(0xe1edff))
                        .rounded(px(3.))
                        .px_1()
                        .child("本机"),
                )
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Local, cx)))
                .into_any_element(),
        );
        let mut find_selected = self.page == Page::Device && self.directory.selected.is_some();
        for (ix, d) in self
            .directory
            .devices
            .iter()
            .filter(|d| self.settings.show_offline || d.online != Some(false))
            .enumerate()
        {
            if ix >= 8 && !find_selected {
                break;
            }
            let selected = find_selected && self.directory.selected.as_ref() == Some(&d.id);
            if selected {
                find_selected = false;
            } else if ix >= 8 {
                continue;
            }
            let id = d.id.clone();
            devices.push(
                row(selected)
                    .id(("peer", ix))
                    .pr_3()
                    .child(
                        tracks(
                            platform_badge(&d.platform, d.online == Some(false), 20.),
                            device_name(d),
                            d.online == Some(true),
                        )
                        .when(d.online == Some(false), |s| s.text_color(rgb(MUTED))),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.select_device(id.clone(), cx)))
                    .into_any_element(),
            );
        }
        devices.push(
            self.nav("all", "全部设备", Page::Directory, cx)
                .into_any_element(),
        );
        let assist = vec![
            self.nav("assist", "开始协助", Page::Assist, cx)
                .into_any_element(),
            self.nav("favorites", "收藏设备", Page::Favorites, cx)
                .into_any_element(),
            self.nav("recent", "最近打开", Page::Recent, cx)
                .into_any_element(),
        ];
        let reduced = self.settings.reduce_motion;
        let list = v_flex()
            .flex_1()
            .min_h_0()
            .id("device-rail")
            .px(px(GUTTER))
            .pt(px(8.))
            .overflow_y_scroll()
            .child(self.section(true, cx))
            .child(group(
                "device-group",
                self.devices_expanded,
                devices,
                reduced,
            ))
            .child(
                div()
                    .flex_none()
                    .pt(px(ROW_GAP))
                    .child(self.section(false, cx)),
            )
            .child(group(
                "assistance-group",
                self.assist_expanded,
                assist,
                reduced,
            ));
        v_flex()
            .h_full()
            .w(px(if compact { 204. } else { 240. }))
            .flex_none()
            .child(list)
            .child(
                v_flex()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .flex_none()
                    .px(px(GUTTER))
                    .py(px(10.))
                    .child(
                        row(self.page == Page::Settings)
                            .id("rail-settings")
                            .px_3()
                            .gap_2()
                            .child(glyph(Glyph::Settings, INK))
                            .child("设置")
                            .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
                    ),
            )
    }
}
