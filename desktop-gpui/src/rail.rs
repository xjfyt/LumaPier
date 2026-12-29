//! Navigation rows share three fixed tracks. A selection must not move the content.
use super::*;
use crate::ui::{BLUE, DIVIDER, INK, MUTED, RAIL, RAIL_WIDTH, device_name, glyph};
use component::{Icon, IconName as Glyph, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit_assets::IconName as Extra;

const GUTTER: f32 = 8.;
const ROW_GAP: f32 = 2.;
const SECTION_HEIGHT: f32 = 34.;

// Compile the five marks once. Painting a device list never constructs SVG strings.
fn platform_mark(platform: &str) -> &'static [u8] {
    let name = platform.to_ascii_lowercase();
    if name.starts_with("win") {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 2h9v9H2zM13 2h9v9h-9zM2 13h9v9H2zM13 13h9v9h-9z"/></svg>"#
    } else if name.starts_with("mac")
        || name.contains("os x")
        || name.starts_with("ios")
        || name.contains("ipad")
        || name.contains("iphone")
    {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M16.9 1c.1 2.9-2 5-4.7 5.2C12.1 3.7 14.4 1.3 16.9 1ZM20.5 8.4c-3.4 2.4-3.1 6.3.4 8.1-1.1 2.9-3.4 6.1-5.2 6.1-1.2 0-2.2-.9-3.7-.9-1.4 0-2.5.9-3.8.9-2.8 0-6.4-6.3-5.9-10.7.4-3.2 2.7-5.5 5.7-5.5 1.6 0 2.9 1.1 4 1.1 1 0 2.5-1.1 4.3-1.1 1.8 0 3.2.6 4.2 2Z"/></svg>"#
    } else if name.contains("android") {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 17a10 10 0 0 1 4.8-8.5L4.4 4.6l1.1-.7 2.5 4a10 10 0 0 1 8 0l2.5-4 1.1.7-2.4 3.9A10 10 0 0 1 22 17Z M8 13a1.15 1.15 0 1 0-2.3 0A1.15 1.15 0 1 0 8 13M18.3 13a1.15 1.15 0 1 0-2.3 0A1.15 1.15 0 1 0 18.3 13" fill-rule="evenodd"/></svg>"#
    } else if name.contains("linux") {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m3 5 7 7-7 7m9 0h9" stroke="black" stroke-width="2.5" fill="none" stroke-linecap="round"/></svg>"#
    } else {
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 4h20v13H2zM7 21h10M12 17v4" fill="none" stroke="black" stroke-width="2" stroke-linejoin="round"/></svg>"#
    }
}

pub(super) fn platform_badge(os: &str, offline: bool, size: f32) -> Div {
    let accent = rgb(BLUE);
    h_flex()
        .flex_none()
        .justify_center()
        .size(px(size))
        .rounded(px(size * 0.28))
        .when(offline, |tile| tile.bg(rgb(0xa1a7b0).alpha(0.35)))
        .when(!offline, |tile| {
            tile.bg(linear_gradient(
                180.,
                linear_color_stop(accent.blend(rgb(0xffffff).alpha(0.18)), 0.),
                linear_color_stop(accent, 1.),
            ))
        })
        .child(
            svg()
                .data(platform_mark(os))
                .size(px(size * 0.74))
                .text_color(white())
                .flex_none(),
        )
}
pub(super) fn platform_icon(os: &str, offline: bool) -> Div {
    platform_badge(os, offline, 24.)
}

fn row(id: impl Into<ElementId>, selected: bool, height: f32) -> Stateful<Div> {
    h_flex()
        .id(id)
        .role(Role::Button)
        .tab_index(0)
        .w_full()
        .flex_none()
        .h(px(height))
        .pr(px(GUTTER))
        .text_size(px(14.))
        .text_color(rgb(INK))
        .rounded(px(8.))
        .cursor_pointer()
        .when(selected, |s| s.aria_selected(true).bg(rgba(0x00000012)))
        .when(!selected, |s| s.hover(|s| s.bg(rgba(0x0000000a))))
        .active(|s| s.bg(rgba(0x00000014)))
        .focus_visible(|s| s.bg(rgb(BLUE).alpha(0.17)))
}

// Clip the group instead of resizing individual rows. At rest collapsed
// children leave the element tree entirely, including their hit targets.
fn group(
    id: &'static str,
    open: bool,
    rows: Vec<AnyElement>,
    row_height: f32,
    reduced: bool,
) -> AnyElement {
    let height = rows.len() as f32 * (row_height + ROW_GAP);
    let body = v_flex()
        .flex_none()
        .py(px(ROW_GAP / 2.))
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
            h_flex().flex_none().w(px(22.)).justify_center().child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .when(online, |s| s.bg(rgb(0x22c55e))),
            ),
        )
        .child(icon)
        .child(
            div()
                .ml(px(12.))
                .flex_1()
                .min_w_0()
                .truncate()
                .child(label.into()),
        )
}

fn nav_symbol(page: Page, selected: bool) -> Icon {
    match page {
        Page::Assist => chrome::extra_icon(Extra::UsersRound),
        Page::Recent => chrome::extra_icon(Extra::Clock),
        Page::Favorites if selected => Icon::new(Glyph::StarFill),
        Page::Favorites => Icon::new(Glyph::Star),
        Page::Settings => Icon::new(Glyph::Settings),
        _ => chrome::extra_icon(Extra::Monitor),
    }
    .size(px(18.))
    .text_color(rgb(if selected { BLUE } else { MUTED }))
}

impl Desktop {
    fn section(&self, devices: bool, cx: &Context<Self>) -> impl IntoElement {
        let (id, label, expanded, icon) = if devices {
            (
                "section-devices",
                "我的设备",
                self.devices_expanded,
                Extra::Monitor,
            )
        } else {
            (
                "section-assist",
                "远程协助",
                self.assist_expanded,
                Extra::UsersRound,
            )
        };
        row(id, false, SECTION_HEIGHT)
            .aria_label(label)
            .aria_expanded(expanded)
            .pl(px(GUTTER))
            .pt(px(12.))
            .pb(px(4.))
            .gap(px(8.))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(MUTED))
            .child(chrome::extra_icon(icon).size(px(17.)))
            .child(label)
            .child(div().flex_1())
            .child(
                glyph(
                    if expanded {
                        Glyph::ChevronUp
                    } else {
                        Glyph::ChevronDown
                    },
                    MUTED,
                )
                .size(px(18.)),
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
        height: f32,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selected = self.page == page;
        row(id, selected, height)
            .aria_label(label)
            .child(tracks(nav_symbol(page, selected), label, false))
            .on_click(cx.listener(move |v, _, window, cx| {
                if page == Page::Directory {
                    v.show_all_devices(window, cx);
                } else {
                    v.go(page, cx);
                }
            }))
    }
    pub(super) fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let height = if compact { 40. } else { 38. };
        let mut devices = Vec::with_capacity(11);
        devices.push(
            row("local-device", self.page == Page::Local, height)
                .aria_label(self.local_name.clone())
                .aria_description(format!("本机，{}", self.local_status()))
                .child(tracks(
                    platform_icon(account::local_platform(), false),
                    self.local_name.clone(),
                    self.live.ready,
                ))
                .child(
                    div()
                        .flex_none()
                        .ml(px(6.))
                        .text_size(px(11.))
                        .line_height(px(18.))
                        .text_color(rgb(BLUE))
                        .bg(rgb(BLUE).alpha(0.10))
                        .rounded(px(5.))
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
            let label = SharedString::from(device_name(d));
            // Reordering the directory must not move keyboard focus to another device.
            let key = (
                SharedString::from(id.clone()),
                d.row_id.unwrap_or_default() as usize,
            );
            devices.push(
                row(key, selected, height)
                    .aria_label(label.clone())
                    .aria_description(ui::status(d).0)
                    .child(
                        tracks(
                            platform_icon(&d.platform, d.online == Some(false)),
                            label,
                            d.online == Some(true),
                        )
                        .when(d.online == Some(false), |s| s.text_color(rgb(MUTED))),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| v.select_device(id.clone(), cx)))
                    .into_any_element(),
            );
        }
        devices.push(
            self.nav("all", "全部设备", Page::Directory, height, cx)
                .into_any_element(),
        );
        let assist = vec![
            self.nav("assist", "开始协助", Page::Assist, height, cx)
                .into_any_element(),
            self.nav("favorites", "收藏设备", Page::Favorites, height, cx)
                .into_any_element(),
            self.nav("recent", "最近打开", Page::Recent, height, cx)
                .into_any_element(),
        ];
        let reduced = self.settings.reduce_motion;
        let list = v_flex()
            .flex_1()
            .min_h_0()
            .id("device-rail")
            .role(Role::Navigation)
            .aria_label("设备导航")
            .p(px(GUTTER))
            .overflow_y_scroll()
            .child(self.section(true, cx))
            .child(group(
                "device-group",
                self.devices_expanded,
                devices,
                height,
                reduced,
            ))
            .child(self.section(false, cx))
            .child(group(
                "assistance-group",
                self.assist_expanded,
                assist,
                height,
                reduced,
            ));
        v_flex()
            .tab_group()
            .h_full()
            .w(px(RAIL_WIDTH))
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(DIVIDER))
            .flex_none()
            .child(list)
            .child(
                v_flex()
                    .border_t_1()
                    .border_color(rgb(DIVIDER))
                    .flex_none()
                    .p(px(GUTTER))
                    .child(self.nav("rail-settings", "设置", Page::Settings, height, cx)),
            )
    }
}
