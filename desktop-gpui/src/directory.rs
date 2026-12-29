//! Grouped directory. The local installation is never a remote target.
use super::{
    Desktop, Device, Directory, Page, Target, account,
    ui::{self, BLUE, INK, LINE, MUTED, device_name, glyph, hint, platform_badge, status},
};
use component::{
    Disableable, IconName as Glyph, Sizable, VirtualListScrollHandle,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex, v_virtual_list,
};
use gpui_kit::{component, prelude::*, *};

const ROW_HEIGHT: f32 = 52.;
pub(super) const ROW_GAP: f32 = 12.;
pub(super) const ROW_ICON: f32 = 28.;
const EMPTY_HEIGHT: f32 = 288.;

pub(super) fn list_card(key: SharedString) -> Stateful<Div> {
    h_flex()
        .id(key)
        .w_full()
        .flex_none()
        .pr(px(16.))
        .gap(px(4.))
        .border(px(0.8))
        .border_color(rgb(LINE))
        .rounded(px(14.))
        .shadow(vec![
            BoxShadow::new(px(0.), px(2.), rgba(0x1118270a).into()).blur_radius(px(12.)),
        ])
        .bg(white())
        .hover(|s| s.border_color(rgb(0xb6cffc)).bg(rgb(0xf9fbff)))
}

pub(super) fn list_empty(
    icon: Glyph,
    title: &'static str,
    detail: &'static str,
    action: Button,
) -> Div {
    v_flex()
        .h(px(EMPTY_HEIGHT))
        .flex_none()
        .items_center()
        .justify_center()
        .text_center()
        .child(
            h_flex()
                .size(px(72.))
                .justify_center()
                .bg(rgb(ui::WASH))
                .rounded_full()
                .child(glyph(icon, MUTED).size(px(34.))),
        )
        .child(ui::title(title).text_size(px(16.)).mt(px(16.)))
        .child(hint(detail).mt(px(8.)))
        .child(
            div()
                .mt(px(24.))
                .child(action.primary().h(px(38.)).px(px(16.)).rounded(px(19.))),
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Computer,
    Mobile,
    Other,
}

impl Group {
    const ORDER: [Self; 3] = [Self::Computer, Self::Mobile, Self::Other];

    fn for_platform(platform: &str) -> Self {
        let os = platform.trim();
        let starts_with = |prefix: &str| {
            os.get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
        };
        if ["android", "ios", "iphone", "ipad", "harmonyos"]
            .into_iter()
            .any(starts_with)
        {
            Self::Mobile
        } else if [
            "windows",
            "win32",
            "win64",
            "mac",
            "os x",
            "linux",
            "darwin",
            "ubuntu",
            "debian",
            "fedora",
            "arch linux",
            "freebsd",
            "chromeos",
        ]
        .into_iter()
        .any(starts_with)
            || os.eq_ignore_ascii_case("win")
        {
            Self::Computer
        } else {
            Self::Other
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Computer => "电脑",
            Self::Mobile => "手机和平板",
            Self::Other => "其他设备",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Guide {
    #[default]
    Intro,
    Steps,
    Hidden,
}

impl Guide {
    fn visible(self, directory: &Directory, query: &str, only_online: bool) -> bool {
        query.trim().is_empty()
            && !only_online
            && (self == Self::Steps || self == Self::Intro && directory.devices.is_empty())
    }
}

#[derive(Clone, Copy)]
struct Visibility {
    only_online: bool,
    show_offline: bool,
    local_online: bool,
    pending: bool,
}

impl Visibility {
    fn show(self, online: Option<bool>) -> bool {
        if self.only_online {
            online == Some(true)
        } else {
            self.show_offline || online != Some(false)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Guide,
    Group(Group, usize),
    Local,
    Remote(usize),
    HiddenOffline,
    Empty,
}

impl Row {
    fn height(self, guide: Guide) -> f32 {
        match self {
            Self::Guide if guide == Guide::Steps => 164. + ROW_GAP,
            Self::Guide => 120. + ROW_GAP,
            Self::Group(..) => 44.,
            Self::Local | Self::Remote(_) => ROW_HEIGHT + ROW_GAP,
            Self::Empty | Self::HiddenOffline => EMPTY_HEIGHT,
        }
    }
}

pub(super) struct DirectoryView {
    guide: Guide,
    collapsed: [[bool; 3]; 2],
    filtered_collapsed: [[bool; 3]; 2],
    searching: bool,
    scroll: [VirtualListScrollHandle; 2],
}

impl Default for DirectoryView {
    fn default() -> Self {
        Self {
            guide: Guide::Intro,
            collapsed: [[false; 3]; 2],
            filtered_collapsed: [[false; 3]; 2],
            searching: false,
            scroll: std::array::from_fn(|_| VirtualListScrollHandle::new()),
        }
    }
}

// Keep the original query for literal labels such as "2026-12".
pub(super) fn id_fragment(q: &str) -> Option<String> {
    if !q.contains([' ', '-'])
        || !q
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b' ' | b'-'))
    {
        return None;
    }
    let digits = q.replace([' ', '-'], "");
    (1..=10).contains(&digits.len()).then_some(digits)
}

impl DirectoryView {
    fn rows(
        &self,
        directory: &Directory,
        local_name: &str,
        query: &str,
        favorites: bool,
        visibility: Visibility,
    ) -> Vec<Row> {
        if visibility.pending && directory.devices.is_empty() {
            return vec![Row::Empty];
        }
        let q = query.trim().to_lowercase();
        let mut groups: [Vec<Row>; 3] = Default::default();
        if !favorites
            && (!visibility.only_online || visibility.local_online)
            && (id_fragment(&q).is_some_and(|id| local_name.contains(&id))
                || [local_name, account::local_platform(), "本机"]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&q)))
        {
            groups[Group::Computer as usize].push(Row::Local);
        }
        let mut hidden_offline = false;
        for i in directory.matching(&q, favorites) {
            let device = &directory.devices[i];
            if !visibility.show(device.online) {
                hidden_offline |=
                    !visibility.only_online && !visibility.pending && device.online == Some(false);
                continue;
            }
            groups[Group::for_platform(&device.platform) as usize].push(Row::Remote(i));
        }
        let mut rows = Vec::new();
        if !favorites
            && !visibility.pending
            && self.guide.visible(directory, &q, visibility.only_online)
        {
            rows.push(Row::Guide);
        }
        for (group, mut matches) in Group::ORDER.into_iter().zip(groups) {
            if !matches.is_empty() {
                rows.push(Row::Group(group, matches.len()));
                if !self.is_collapsed(usize::from(favorites), group as usize, !q.is_empty()) {
                    rows.append(&mut matches);
                }
            }
        }
        if rows.is_empty() {
            rows.push(if hidden_offline {
                Row::HiddenOffline
            } else {
                Row::Empty
            });
        }
        rows
    }

    fn is_collapsed(&self, tab: usize, index: usize, filtered: bool) -> bool {
        if filtered {
            self.filtered_collapsed[tab][index]
        } else {
            self.collapsed[tab][index]
        }
    }

    pub(super) fn reset_scroll(&mut self) {
        // Reveal fresh matches without losing the user's normal grouping.
        self.filtered_collapsed = [[false; 3]; 2];
        for handle in &self.scroll {
            handle.set_offset(point(px(0.), px(0.)));
        }
    }
}

impl Desktop {
    pub(super) fn show_all_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Directory, cx);
        self.clear_directory_filters(window, cx);
    }

    fn clear_directory_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.online_only = false;
        self.close_directory_search(window, cx);
    }

    fn close_directory_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.listing.searching = false;
        self.listing.reset_scroll();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn focus_directory_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.listing.searching = true;
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub(super) fn add_device_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.listing.guide = Guide::Steps;
        self.show_all_devices(window, cx);
    }

    pub(super) fn directory_heading(&self, cx: &Context<Self>) -> Div {
        let favorites = self.page == Page::Favorites;
        let query = self.search.read(cx).value();
        let search = self.listing.searching || !query.is_empty();
        let mut header = h_flex()
            .w_full()
            .gap_1()
            .child(
                ui::title(if favorites {
                    "收藏设备"
                } else {
                    "全部设备"
                })
                .text_size(px(16.))
                .flex_none(),
            )
            .child(div().flex_1());
        if self.awaiting_directory() && !search && !self.online_only {
            return header;
        }
        if search {
            header = header.child(
                div()
                    .w(px(202.))
                    .min_w_0()
                    .capture_key_down(cx.listener(|v, event: &KeyDownEvent, w, cx| {
                        if event.keystroke.key == "escape" && !v.chrome.menu_open() {
                            v.close_directory_search(w, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        Input::new(&self.search)
                            .prefix(glyph(Glyph::Search, MUTED))
                            .cleanable(false),
                    ),
            );
        }
        let search_label = if search {
            "清空并关闭搜索"
        } else {
            "搜索设备"
        };
        let online_label = if self.online_only {
            "显示全部状态"
        } else {
            "仅显示在线设备"
        };
        header = header
            .child(
                Button::new("search-devices")
                    .ghost()
                    .size(px(36.))
                    .rounded(px(8.))
                    .icon(if search { Glyph::Close } else { Glyph::Search })
                    .accessibility_label(search_label)
                    .tooltip(if search || !self.settings.shortcuts_enabled() {
                        search_label
                    } else if cfg!(target_os = "macos") {
                        "搜索设备  ⌘F"
                    } else {
                        "搜索设备  Ctrl+F"
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if search {
                            v.close_directory_search(w, cx);
                        } else {
                            v.focus_directory_search(w, cx);
                        }
                    })),
            )
            .child(
                Button::new("directory-online")
                    .ghost()
                    .size(px(36.))
                    .rounded(px(8.))
                    .when(self.online_only, |b| b.primary())
                    .icon(Glyph::CircleCheck)
                    .accessibility_label(online_label)
                    .tooltip(online_label)
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.online_only = !v.online_only;
                        v.listing.reset_scroll();
                        cx.notify();
                    })),
            );
        if !favorites
            && !self.directory_pending
            && !self
                .listing
                .guide
                .visible(&self.directory, &query, self.online_only)
        {
            header = header.child(
                Button::new("directory-add")
                    .ghost()
                    .size(px(36.))
                    .rounded(px(8.))
                    .icon(Glyph::Plus)
                    .accessibility_label("如何添加设备")
                    .tooltip("如何添加设备")
                    .on_click(cx.listener(|v, _, w, cx| v.add_device_guide(w, cx))),
            );
        }
        header
    }

    fn directory_guide(&self, guide: Guide, cx: &Context<Self>) -> Div {
        let steps = guide == Guide::Steps;
        let mut text = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(rgb(MUTED))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(rgb(INK))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("添加你的其他设备"),
            );
        if steps {
            text = text
                .child("1. 在另一台 Windows 或 Mac 电脑打开 LumaPier。")
                .child("2. 在「设置 → 网络」核对站点，登录同一账号。")
                .child("3. 选择在线电脑，点击「进入桌面」。");
        } else {
            text = text.child("在同一站点登录同一账号，其他电脑就会显示在这里。");
        }
        let mut actions = h_flex().mt(px(6.)).gap_2().child(
            Button::new("how-to-add")
                .h(px(30.))
                .px(px(12.))
                .rounded(px(15.))
                .label(if steps {
                    "收起说明"
                } else {
                    "如何添加设备"
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.listing.guide = if steps { Guide::Intro } else { Guide::Steps };
                    v.listing.reset_scroll();
                    cx.notify();
                })),
        );
        if steps {
            actions = actions.child(
                Button::new("sync-devices")
                    .h(px(30.))
                    .px(px(12.))
                    .rounded(px(15.))
                    .primary()
                    .label("刷新设备")
                    .disabled(self.busy() || self.refreshing)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.refreshing && !v.busy() && !v.directory_pending {
                            v.refresh(cx);
                        }
                    })),
            );
        }
        h_flex()
            .w_full()
            .h(px(Row::Guide.height(guide) - ROW_GAP))
            .items_start()
            .pt(px(16.))
            .pl(px(16.))
            .pr(px(12.))
            .gap(px(12.))
            .bg(white())
            .border_1()
            .border_color(rgb(LINE))
            .rounded(px(14.))
            .child(glyph(Glyph::Info, BLUE).size(px(20.)))
            .child(text.child(actions))
            .child(
                Button::new("hide-add-guide")
                    .ghost()
                    .icon(Glyph::Close)
                    .tooltip("关闭提示，可从标题栏的加号重新打开")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.listing.guide = Guide::Hidden;
                        cx.notify();
                    })),
            )
    }

    fn directory_section(&self, group: Group, count: usize, cx: &Context<Self>) -> Div {
        let tab = usize::from(self.page == Page::Favorites);
        let index = group as usize;
        let filtered = !self.search.read(cx).value().trim().is_empty();
        let closed = self.listing.is_collapsed(tab, index, filtered);
        div().child(
            h_flex()
                .id(("directory-section", index))
                .role(Role::Button)
                .aria_expanded(!closed)
                .aria_label(format!("{}，{count} 台", group.label()))
                .tab_index(0)
                .focus_visible(|s| s.bg(rgb(0xe7f0ff)))
                .w_full()
                .h(px(36.))
                .pl(px(4.))
                .gap_2()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(ui::WASH)))
                .active(|s| s.bg(rgb(LINE)))
                .child(glyph(
                    if closed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    },
                    INK,
                ))
                .child(ui::title(group.label()).text_size(px(16.)))
                .child(hint(count.to_string()).font_weight(FontWeight::MEDIUM))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if filtered {
                        v.listing.filtered_collapsed[tab][index] = !closed;
                    } else {
                        v.listing.collapsed[tab][index] = !closed;
                    }
                    cx.notify();
                })),
        )
    }

    fn directory_star(&self, d: &Device, cx: &Context<Self>) -> Button {
        let starred = self.directory.star(d);
        let (icon, label) = if starred {
            (glyph(Glyph::StarFill, 0xf3ad2d), "取消收藏")
        } else {
            (glyph(Glyph::Star, MUTED), "收藏设备")
        };
        let id = d.id.clone();
        let row = d.row_id;
        Button::new("directory-star")
            .ghost()
            .size(px(36.))
            .rounded(px(8.))
            .icon(icon)
            .accessibility_label(format!("{label}，{}", device_name(d)))
            .tooltip(label)
            .disabled(self.busy() || self.directory_pending || self.is_local_id(&id, cx))
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.directory_pending || !matches!(v.page, Page::Directory | Page::Favorites) {
                    return;
                }
                // A directory refresh may have replaced the row or changed its star.
                let Some(current) = v
                    .directory
                    .devices
                    .iter()
                    .find(|d| d.id == id && d.row_id == row && v.directory.star(d) == starred)
                else {
                    v.notice = "设备记录已变化，请重新选择".into();
                    cx.notify();
                    return;
                };
                v.toggle_favorite(current.clone(), cx);
            }))
    }

    fn list_connection_blocked(&self, d: &Device, cx: &Context<Self>) -> Option<&'static str> {
        if self.directory_pending || d.row_id.is_none() || d.online.is_none() {
            Some("设备状态待确认，请刷新列表")
        } else if self.is_local_id(&d.id, cx) {
            Some("请选择其他设备")
        } else if !d.can_host() {
            Some("此设备暂不支持该操作")
        } else if d.online == Some(false) {
            Some("设备上线后可用")
        } else {
            self.connection_blocked()
        }
    }

    pub(super) fn list_connection(&self, d: &Device, target: Target, cx: &Context<Self>) -> Button {
        let page = self.page;
        let recent = page == Page::Recent;
        let blocked = if recent && !self.recent.can_reopen(d, target) {
            Some("请先确认或取消清空记录")
        } else {
            self.list_connection_blocked(d, cx)
        };
        let (key, label, tooltip) = match target {
            Target::Web => ("directory-connect", "进入桌面", "查看并操作对方电脑"),
            Target::Watch => (
                "directory-watch",
                if recent { "再次观看" } else { "观看" },
                "仅观看画面，不操作对方电脑",
            ),
        };
        let id = d.id.clone();
        let row = d.row_id;
        Button::new(key)
            .h(px(30.))
            .px(px(12.))
            .rounded(px(15.))
            .when(target == Target::Watch, |b| b.icon(Glyph::Eye))
            .when(target == Target::Watch && !recent, |b| b.ghost())
            .label(label)
            .accessibility_label(format!("{label}，{}，{}", device_name(d), d.id))
            .disabled(blocked.is_some())
            .when(blocked.is_none(), |b| {
                b.tooltip(format!("{tooltip} · {}", d.id))
            })
            .when_some(blocked, |b, reason| b.tooltip(reason))
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.session.is_none() || v.page != page {
                    return;
                }
                let Some(current) = v
                    .directory
                    .devices
                    .iter()
                    .find(|d| d.id == id && d.row_id == row)
                else {
                    v.notice = "设备记录已变化，请重新选择".into();
                    cx.notify();
                    return;
                };
                if recent && !v.recent.can_reopen(current, target) {
                    return;
                }
                if let Some(reason) = v.list_connection_blocked(current, cx) {
                    v.notice = reason.into();
                    cx.notify();
                    return;
                }
                v.select_device(id.clone(), cx);
                v.launch(target, cx);
            }))
    }

    fn directory_entry(&self, device: Option<&Device>, cx: &Context<Self>) -> Div {
        let (name, os, state, color, key) = if let Some(d) = device {
            let (state, color) = status(d);
            (
                device_name(d),
                d.platform.as_str(),
                state,
                color,
                format!("peer-{}", d.id),
            )
        } else {
            (
                self.local_name.clone(),
                account::local_platform(),
                self.local_status(),
                BLUE,
                "local".to_owned(),
            )
        };
        let os_text = if os.is_empty() { "未知系统" } else { os };
        let mut details = v_flex()
            .gap_2()
            .w(px(220.))
            .p_1()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(name.clone()),
            )
            .child(hint(format!("{os_text}  ·  {state}")).truncate());
        let id = device.map(|d| d.id.clone());
        if let Some(d) = device {
            let value = d.id.clone();
            details = details.child(hint(format!("设备 ID  {}", d.id))).child(
                Button::new("copy-device-number")
                    .small()
                    .icon(Glyph::Copy)
                    .label("复制设备 ID")
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                        v.notice = "已复制设备 ID".into();
                        cx.notify();
                    })),
            );
        } else {
            details = details
                .child(hint(format!(
                    "本机 ID  {}",
                    self.local_device_id().unwrap_or("等待分配")
                )))
                .child(self.copy_local_button("directory-copy-local", cx));
        }
        let info = Popover::new(SharedString::from(format!("directory-info-{key}")))
            .anchor(Anchor::TopRight)
            .trigger(
                Button::new("device-details")
                    .ghost()
                    .size(px(36.))
                    .rounded(px(8.))
                    .icon(Glyph::Info)
                    .accessibility_label(format!("查看 {name} 的设备信息"))
                    .tooltip(format!("{os_text}  ·  {state}")),
            )
            .child(details);

        let badge = platform_badge(os, device.is_some_and(|d| d.online != Some(true)), ROW_ICON);
        let mut label = h_flex()
            .id("open-item")
            .role(Role::Button)
            .aria_label(format!("打开设备详情，{name}，{state}"))
            .tab_index(0)
            .focus_visible(|s| s.bg(rgb(0xe7f0ff)))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(16.))
            .gap(px(12.))
            .rounded(px(13.))
            .active(|s| s.bg(rgb(0xe7f0ff)))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(ROW_ICON))
                    .child(badge)
                    .when(device.is_some(), |el| {
                        el.child(
                            div()
                                .absolute()
                                .right(px(-2.))
                                .bottom(px(-2.))
                                .size(px(10.))
                                .rounded_full()
                                .border_2()
                                .border_color(white())
                                .bg(rgb(color)),
                        )
                    }),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(id) = &id {
                    v.select_device(id.clone(), cx)
                } else {
                    v.go(Page::Local, cx)
                }
            }));
        if device.is_none() {
            label = label.child(
                div()
                    .flex_none()
                    .px(px(6.))
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .rounded(px(6.))
                    .bg(rgb(0xe7f0ff))
                    .text_color(rgb(BLUE))
                    .child("本机"),
            );
        }
        let mut card = list_card(format!("directory-{key}").into())
            .h(px(ROW_HEIGHT))
            .child(label);
        if let Some(device) =
            device.filter(|d| d.online == Some(true) && d.can_host() && d.row_id.is_some())
        {
            card = card
                .child(self.list_connection(device, Target::Watch, cx))
                .child(self.list_connection(device, Target::Web, cx));
        } else if let Some(d) = device {
            let availability = if d.online != Some(true) {
                state
            } else if d.can_host() {
                "记录待确认"
            } else {
                "仅可主控"
            };
            card = card.child(hint(availability).flex_none().pr(px(8.)));
        } else {
            card = card.child(self.access_button("directory-access", cx));
        }
        div().child(
            card.when_some(device, |card, d| card.child(self.directory_star(d, cx)))
                .child(info),
        )
    }

    pub(super) fn awaiting_directory(&self) -> bool {
        self.directory_pending && self.directory.devices.is_empty()
    }

    pub(super) fn pending_devices(&self, cx: &Context<Self>) -> Div {
        if !self.awaiting_directory() {
            // The shared notice already offers a retry while cached rows exist.
            return list_empty(
                Glyph::RefreshCw,
                "设备状态待确认",
                "同步完成前，可以查看上次同步的设备。",
                Button::new("cached-devices")
                    .label("查看全部设备")
                    .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
            );
        }
        let loading = self.requests.label == Some("正在同步设备") || self.refreshing;
        list_empty(
            Glyph::RefreshCw,
            if loading {
                "正在同步设备"
            } else {
                "设备列表待同步"
            },
            if loading {
                "同步完成后会自动显示设备。"
            } else {
                "请检查网络连接后重试。"
            },
            Button::new("retry-empty-directory")
                .label("重新同步")
                .disabled(self.busy() || self.refreshing)
                .on_click(cx.listener(|v, _, _, cx| {
                    if !v.refreshing && !v.busy() {
                        v.refresh(cx);
                    }
                })),
        )
    }

    fn directory_empty(&self, cx: &Context<Self>) -> Div {
        let searched = !self.search.read(cx).value().trim().is_empty();
        if self.awaiting_directory() || self.directory_pending && !searched && !self.online_only {
            return self.pending_devices(cx);
        }
        if searched || self.online_only {
            return list_empty(
                Glyph::Search,
                if self.directory_pending {
                    "设备状态待确认"
                } else if searched {
                    "未找到匹配的设备"
                } else {
                    "当前没有在线设备"
                },
                if self.directory_pending {
                    "清除筛选后，可以查看上次同步的设备。"
                } else if searched {
                    "请核对设备名称、编号或系统，也可以清除筛选。"
                } else {
                    "清除筛选后可查看其他状态的设备。"
                },
                Button::new("reset-directory")
                    .label("清除筛选")
                    .on_click(cx.listener(|v, _, w, cx| v.clear_directory_filters(w, cx))),
            );
        }
        list_empty(
            Glyph::Star,
            "还没有收藏设备",
            "在全部设备中点击设备右侧的星标，即可在这里快速找到它。",
            Button::new("browse-favorites")
                .label("查看全部设备")
                .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
        )
    }

    pub(super) fn hidden_offline_devices(&self, cx: &Context<Self>) -> Div {
        let (icon, title) = match self.page {
            Page::Recent => (Glyph::Inbox, "最近打开的设备均已离线"),
            Page::Favorites if self.search.read(cx).value().trim().is_empty() => {
                (Glyph::Star, "收藏的设备均已离线")
            }
            _ => (Glyph::Search, "匹配的离线设备已隐藏"),
        };
        list_empty(
            icon,
            title,
            "可在「设置 → 常规」中开启显示离线设备。",
            Button::new("show-offline-settings")
                .label("打开常规设置")
                .on_click(cx.listener(|v, _, _, cx| v.open_general(cx))),
        )
    }

    pub(super) fn directory(&self, cx: &Context<Self>) -> Div {
        let favorites = self.page == Page::Favorites;
        let rows = self.listing.rows(
            &self.directory,
            &format!(
                "{} {}",
                self.local_name,
                self.local_device_id().unwrap_or_default()
            ),
            &self.search.read(cx).value(),
            favorites,
            Visibility {
                only_online: self.online_only,
                show_offline: self.settings.show_offline,
                local_online: self.live.ready,
                pending: self.directory_pending,
            },
        );
        let guide = self.listing.guide;
        let sizes = rows
            .iter()
            .map(|row| size(px(0.), px(row.height(guide))))
            .collect::<Vec<_>>();
        let scroll = &self.listing.scroll[usize::from(favorites)];
        let list = v_virtual_list(
            cx.entity(),
            if favorites {
                "starred-devices"
            } else {
                "all-devices"
            },
            std::rc::Rc::new(sizes),
            move |v, range, _, cx| {
                range
                    .map(|i| {
                        let row = rows[i];
                        let content = match row {
                            Row::Guide => v.directory_guide(guide, cx),
                            Row::Group(group, count) => v.directory_section(group, count, cx),
                            Row::Local => v.directory_entry(None, cx),
                            Row::Remote(index) => v
                                .directory
                                .devices
                                .get(index)
                                .map_or_else(div, |d| v.directory_entry(Some(d), cx)),
                            Row::HiddenOffline => v.hidden_offline_devices(cx),
                            Row::Empty => v.directory_empty(cx),
                        };
                        div().h(px(row.height(guide))).w_full().child(content)
                    })
                    .collect::<Vec<_>>()
            },
        )
        .track_scroll(scroll);
        v_flex().flex_1().min_h_0().child(
            div()
                .tab_group()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(list),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, DirectoryView, Group, Guide, Row, Visibility};
    use crate::account::fixture;

    const ALL: Visibility = Visibility {
        only_online: false,
        show_offline: true,
        local_online: true,
        pending: false,
    };
    const ONLINE: Visibility = Visibility {
        only_online: true,
        ..ALL
    };

    fn directory() -> Directory {
        let mut d = Directory::default();
        d.replace(vec![
            fixture("1", "平板", "iPadOS 18", Some(true)),
            fixture("2", "本机同名", "Windows 11", Some(true)),
            fixture("3", "家用", "", None),
            fixture("4", "实验机", "Linux", Some(false)),
        ]);
        d.local_stars.extend(["1".to_string(), "4".to_string()]);
        d
    }

    #[test]
    fn local_first_without_conflating_same_names_or_unknown_platforms() {
        let view = DirectoryView::default();
        assert_eq!(
            view.rows(&directory(), "本机同名", "", false, ALL),
            [
                Row::Group(Group::Computer, 3),
                Row::Local,
                Row::Remote(1),
                Row::Remote(3),
                Row::Group(Group::Mobile, 1),
                Row::Remote(0),
                Row::Group(Group::Other, 1),
                Row::Remote(2)
            ]
        );
        assert_eq!(
            view.rows(&Directory::default(), "电脑", "", false, ALL),
            [Row::Guide, Row::Group(Group::Computer, 1), Row::Local]
        );
    }

    #[test]
    fn requested_guide_is_available_with_existing_devices_and_respects_filters() {
        let view = DirectoryView {
            guide: Guide::Steps,
            ..Default::default()
        };
        let devices = directory();
        assert_eq!(view.rows(&devices, "本机", "", false, ALL)[0], Row::Guide);
        for (query, favorites, filter) in
            [("平板", false, ALL), ("", true, ALL), ("", false, ONLINE)]
        {
            assert!(
                !view
                    .rows(&devices, "本机", query, favorites, filter)
                    .contains(&Row::Guide)
            );
        }
    }

    #[test]
    fn failed_sync_hides_the_guide_and_never_counts_unknown_or_disconnected_as_online() {
        let view = DirectoryView {
            guide: Guide::Steps,
            ..Default::default()
        };
        let stale = Visibility {
            pending: true,
            local_online: false,
            ..ALL
        };
        let mut devices = Directory::default();
        assert_eq!(view.rows(&devices, "本机", "", false, stale), [Row::Empty]);
        devices.replace(vec![fixture("1234567890", "电脑", "Windows", None)]);
        assert_eq!(
            view.rows(&devices, "本机", "", false, stale),
            [Row::Group(Group::Computer, 2), Row::Local, Row::Remote(0)]
        );
        assert_eq!(
            view.rows(
                &devices,
                "本机",
                "",
                false,
                Visibility {
                    only_online: true,
                    ..stale
                }
            ),
            [Row::Empty]
        );
    }

    #[test]
    fn search_accepts_grouped_device_ids_and_keeps_names_intact() {
        let view = DirectoryView::default();
        let mut devices = Directory::default();
        devices.replace(vec![fixture(
            "1234567890",
            "Lab-Mac-Book",
            "macOS",
            Some(true),
        )]);
        for query in [
            "123 456 7890",
            "123-456-7890",
            "123 4",
            "456-78",
            "Lab-Mac-Book",
        ] {
            assert_eq!(
                view.rows(&devices, "本机", query, false, ALL),
                [Row::Group(Group::Computer, 1), Row::Remote(0)]
            );
        }
        assert_eq!(
            view.rows(&devices, "本机 9876543210", "987 654 3210", false, ALL),
            [Row::Group(Group::Computer, 1), Row::Local]
        );
        assert_eq!(
            view.rows(&devices, "本机", "Lab-123", false, ALL),
            [Row::Empty]
        );
        devices.devices[0].name = "2026-12".into();
        assert_eq!(devices.matching("2026-12", false), [0]);
    }

    #[test]
    fn temporary_search_groups_leave_both_directory_tabs_unchanged() {
        let mut view = DirectoryView::default();
        view.collapsed[0][0] = true;
        view.collapsed[1][1] = true;
        let before = view.collapsed;
        let devices = directory();
        view.reset_scroll();
        assert!(
            view.rows(&devices, "本机", "实验", false, ALL)
                .contains(&Row::Remote(3))
        );
        assert!(
            view.rows(&devices, "本机", "平板", true, ALL)
                .contains(&Row::Remote(0))
        );
        view.filtered_collapsed[0][0] = true;
        assert!(
            !view
                .rows(&devices, "本机", "实验", false, ALL)
                .contains(&Row::Remote(3))
        );
        view.reset_scroll();
        assert!(
            view.rows(&devices, "本机", "Linux", false, ALL)
                .contains(&Row::Remote(3))
        );
        assert_eq!(view.collapsed, before);
        assert!(
            !view
                .rows(&devices, "本机", "", false, ALL)
                .contains(&Row::Remote(3))
        );
        assert!(
            !view
                .rows(&devices, "本机", "", true, ALL)
                .contains(&Row::Remote(0))
        );
    }

    #[test]
    fn favorites_filters_and_collapsed_sections_are_independent() {
        let mut view = DirectoryView {
            guide: Guide::Hidden,
            ..Default::default()
        };
        view.collapsed[0][0] = true;
        let d = directory();
        assert_eq!(
            view.rows(&d, "本机同名", "", false, ONLINE),
            [
                Row::Group(Group::Computer, 2),
                Row::Group(Group::Mobile, 1),
                Row::Remote(0)
            ]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "", true, ALL),
            [
                Row::Group(Group::Computer, 1),
                Row::Remote(3),
                Row::Group(Group::Mobile, 1),
                Row::Remote(0)
            ]
        );
        assert_eq!(
            view.rows(
                &d,
                "本机同名",
                " Linux ",
                true,
                Visibility {
                    show_offline: false,
                    ..ALL
                }
            ),
            [Row::HiddenOffline]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "Linux", true, ONLINE),
            [Row::Empty]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "平板", true, ONLINE),
            [Row::Group(Group::Mobile, 1), Row::Remote(0)]
        );
    }
}
