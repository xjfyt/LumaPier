//! Grouped directory. The local installation is never a remote target.
use super::{Desktop, Device, Directory, Page, account};
use crate::ui::{self, BLUE, INK, MUTED, device_name, glyph, hint, platform_badge, status};
use component::{
    Disableable, IconName as Glyph, Sizable, VirtualListScrollHandle,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex, v_virtual_list,
};
use gpui_kit::{component, prelude::*, *};

const EDGE: u32 = 0xe3e7eb;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Guide,
    Group(Group, usize),
    Local,
    Remote(usize),
    Empty,
}

impl Row {
    fn height(self, guide: Guide) -> f32 {
        match self {
            Self::Guide if guide == Guide::Steps => 182.,
            Self::Guide => 100.,
            Self::Group(..) => 48.,
            Self::Local | Self::Remote(_) => 60.,
            Self::Empty => 146.,
        }
    }
}

pub(super) struct DirectoryView {
    guide: Guide,
    collapsed: [[bool; 3]; 2],
    searching: bool,
    scroll: [VirtualListScrollHandle; 2],
}

impl Default for DirectoryView {
    fn default() -> Self {
        Self {
            guide: Guide::Intro,
            collapsed: [[false; 3]; 2],
            searching: false,
            scroll: std::array::from_fn(|_| VirtualListScrollHandle::new()),
        }
    }
}

impl DirectoryView {
    fn rows(
        &self,
        directory: &Directory,
        local_name: &str,
        query: &str,
        favorites: bool,
        only_online: bool,
        show_offline: bool,
    ) -> Vec<Row> {
        let q = query.trim().to_lowercase();
        let mut groups: [Vec<Row>; 3] = Default::default();
        if !favorites
            && [local_name, account::local_platform(), "本机"]
                .iter()
                .any(|value| value.to_lowercase().contains(&q))
        {
            groups[Group::Computer as usize].push(Row::Local);
        }
        for i in directory.matching(&q, favorites) {
            let device = &directory.devices[i];
            if (only_online && device.online != Some(true))
                || (!show_offline && device.online == Some(false))
            {
                continue;
            }
            groups[Group::for_platform(&device.platform) as usize].push(Row::Remote(i));
        }
        let mut rows = Vec::new();
        if !favorites && self.guide != Guide::Hidden && q.is_empty() && !only_online {
            rows.push(Row::Guide);
        }
        for (group, mut matches) in Group::ORDER.into_iter().zip(groups) {
            if !matches.is_empty() {
                rows.push(Row::Group(group, matches.len()));
                if !self.collapsed[usize::from(favorites)][group as usize] {
                    rows.append(&mut matches);
                }
            }
        }
        if rows.is_empty() {
            rows.push(Row::Empty);
        }
        rows
    }

    pub(super) fn reset_scroll(&mut self) {
        // A new search should reveal matches hidden by a previously collapsed section.
        self.collapsed = [[false; 3]; 2];
        for handle in &self.scroll {
            handle.set_offset(point(px(0.), px(0.)));
        }
    }
}

impl Desktop {
    pub(super) fn show_all_devices(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Directory, cx);
        self.online_only = false;
        self.listing.searching = false;
        self.listing.reset_scroll();
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    pub(super) fn add_device_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.listing.guide = Guide::Steps;
        self.show_all_devices(window, cx);
    }

    fn directory_heading(&self, favorites: bool, cx: &Context<Self>) -> Div {
        let search = self.listing.searching || !self.search.read(cx).value().is_empty();
        let mut header = h_flex()
            .flex_none()
            .h(px(36.))
            .gap_1()
            .child(
                ui::title(if favorites {
                    "收藏设备"
                } else {
                    "全部设备"
                })
                .text_size(px(24.)),
            )
            .child(div().flex_1());
        if search {
            header = header.child(
                div().w(px(202.)).min_w_0().child(
                    Input::new(&self.search)
                        .prefix(glyph(Glyph::Search, MUTED))
                        .cleanable(false),
                ),
            );
        }
        header = header
            .child(
                Button::new("search-devices")
                    .ghost()
                    .icon(if search { Glyph::Close } else { Glyph::Search })
                    .tooltip(if search {
                        "清空并关闭搜索"
                    } else {
                        "搜索设备"
                    })
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.listing.searching = !search;
                        v.search.update(cx, |s, cx| {
                            if search {
                                s.set_value("", w, cx)
                            } else {
                                s.focus(w, cx)
                            }
                        });
                        v.listing.reset_scroll();
                        cx.notify();
                    })),
            )
            .child(
                Button::new("directory-online")
                    .ghost()
                    .when(self.online_only, |b| b.primary())
                    .icon(Glyph::CircleCheck)
                    .tooltip(if self.online_only {
                        "显示全部状态"
                    } else {
                        "仅显示在线设备"
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.online_only = !v.online_only;
                        v.listing.reset_scroll();
                        cx.notify();
                    })),
            );
        if !favorites && self.listing.guide == Guide::Hidden {
            header = header.child(
                Button::new("directory-add")
                    .ghost()
                    .icon(Glyph::Plus)
                    .tooltip("如何添加设备")
                    .on_click(cx.listener(|v, _, w, cx| v.add_device_guide(w, cx))),
            );
        }
        header
    }

    fn directory_guide(&self, cx: &Context<Self>) -> Div {
        let steps = self.listing.guide == Guide::Steps;
        let mut text = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .text_size(px(13.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("添加你的其他设备"),
            );
        if steps {
            text = text
                .child("1. 在另一台 Windows 或 Mac 电脑打开新版 LumaPier。")
                .child("2. 在「设置 → 网络」核对站点，登录同一账号。")
                .child("3. 等待自动同步或点击刷新，再点「进入桌面」。")
                .child(hint("对方可在「设置 → 安全」中管理同账号免确认连接。"));
        } else {
            text = text.child("在同一站点登录同一账号，其他电脑就会自动出现在这里。");
        }
        let mut actions = h_flex().mt(px(6.)).gap_2().child(
            Button::new("how-to-add")
                .small()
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
                    .small()
                    .primary()
                    .label("刷新设备")
                    .disabled(self.busy())
                    .on_click(cx.listener(|v, _, _, cx| v.refresh(cx))),
            );
        }
        h_flex()
            .w_full()
            .h_full()
            .items_start()
            .pt(px(12.))
            .pl(px(15.))
            .pr_2()
            .gap(px(10.))
            .bg(rgb(0xf6f8fa))
            .border_1()
            .border_color(rgb(EDGE))
            .rounded(px(4.))
            .child(
                div()
                    .mt(px(2.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(rgb(0x4280ff))
                    .text_color(white())
                    .text_center()
                    .line_height(px(16.))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(12.))
                    .child("i"),
            )
            .child(text.child(actions))
            .child(
                Button::new("hide-add-guide")
                    .small()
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
        let closed = self.listing.collapsed[tab][index];
        div().pt(px(9.)).child(
            h_flex()
                .id(("directory-section", index))
                .tab_index(0)
                .focus_visible(|s| s.bg(rgb(0xe7f0ff)))
                .w_full()
                .h(px(36.))
                .pl(px(6.))
                .gap_2()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xeff3f8)))
                .child(glyph(
                    if closed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    },
                    INK,
                ))
                .child(format!("{} {count}", group.label()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.listing.collapsed[tab][index] = !closed;
                    cx.notify();
                })),
        )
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
                    .icon(Glyph::Info)
                    .tooltip(format!("{os_text}  ·  {state}")),
            )
            .child(details);

        let badge = platform_badge(os, device.is_some_and(|d| d.online == Some(false)), 32.);
        let mut label = h_flex()
            .id("open-item")
            .tab_index(0)
            .focus_visible(|s| s.bg(rgb(0xe7f0ff)))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(15.))
            .gap(px(12.))
            .cursor_pointer()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(32.))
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
            .child(div().min_w_0().truncate().child(name))
            .on_click(cx.listener(move |v, _, _, cx| {
                if let Some(id) = &id {
                    v.select_device(id.clone(), cx)
                } else {
                    v.go(Page::Local, cx)
                }
            }));
        if let Some(d) = device {
            if self.directory.star(d) {
                label = label.child(glyph(Glyph::StarFill, 0xf3ad2d));
            }
        } else {
            label = label.child(
                div()
                    .flex_none()
                    .px_1()
                    .text_size(px(11.))
                    .rounded(px(2.))
                    .bg(rgb(0xe7f0ff))
                    .text_color(rgb(BLUE))
                    .child("本机"),
            );
        }
        let mut card = h_flex()
            .id(SharedString::from(format!("directory-{key}")))
            .h(px(56.))
            .w_full()
            .pr_2()
            .gap_3()
            .border_1()
            .border_color(rgb(EDGE))
            .rounded(px(4.))
            .bg(white())
            .hover(|el| el.border_color(rgb(0xa4c8ff)).bg(rgb(0xfafdff)))
            .child(label);
        if device.is_none() {
            card = card.child(self.access_button("directory-access", cx));
        } else if device.is_some_and(|d| !d.can_host()) {
            card = card.child(hint("仅可主控").flex_none());
        } else if let Some(device) = device.filter(|d| d.online == Some(true)) {
            let target = device.id.clone();
            card = card.child(
                Button::new("directory-connect")
                    .small()
                    .label("进入桌面")
                    .disabled(self.busy())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.select_device(target.clone(), cx);
                        v.launch(crate::Target::Web, cx);
                    })),
            );
        }
        card = card.child(info);
        if let Some(d) = device {
            let id = d.id.clone();
            card = card.child(
                Button::new("open-details")
                    .ghost()
                    .icon(Glyph::ChevronRight)
                    .tooltip("查看设备")
                    .on_click(cx.listener(move |v, _, _, cx| v.select_device(id.clone(), cx))),
            );
        } else {
            card = card.child(div().w(px(32.)).flex_none());
        }
        div().child(card)
    }

    fn directory_empty(&self, cx: &Context<Self>) -> Div {
        let text = if self.busy() {
            "正在同步设备…"
        } else if !self.search.read(cx).value().is_empty() {
            "未找到匹配的设备"
        } else if self.online_only {
            "当前没有在线设备"
        } else if self.page == Page::Favorites {
            "打开设备详情，点击「收藏设备」即可在这里快速找到它。"
        } else {
            "暂无符合条件的设备"
        };
        v_flex()
            .h_full()
            .items_center()
            .justify_center()
            .gap_2()
            .child(glyph(Glyph::Inbox, MUTED))
            .child(hint(text))
            .child(
                Button::new("reset-directory")
                    .small()
                    .label("查看全部设备")
                    .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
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
            self.online_only,
            self.settings.show_offline,
        );
        let sizes = rows
            .iter()
            .map(|row| size(px(0.), px(row.height(self.listing.guide))))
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
                            Row::Guide => v.directory_guide(cx),
                            Row::Group(group, count) => v.directory_section(group, count, cx),
                            Row::Local => v.directory_entry(None, cx),
                            Row::Remote(index) => v
                                .directory
                                .devices
                                .get(index)
                                .map_or_else(div, |d| v.directory_entry(Some(d), cx)),
                            Row::Empty => v.directory_empty(cx),
                        };
                        div()
                            .h(px(row.height(v.listing.guide)))
                            .w_full()
                            .child(content)
                    })
                    .collect::<Vec<_>>()
            },
        )
        .track_scroll(scroll);
        v_flex()
            .flex_1()
            .min_h_0()
            .gap(px(20.))
            .child(self.directory_heading(favorites, cx))
            .child(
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
    use super::{Directory, DirectoryView, Group, Guide, Row};
    use crate::account::fixture;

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
            view.rows(&directory(), "本机同名", "", false, false, true),
            [
                Row::Guide,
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
            view.rows(&Directory::default(), "电脑", "", false, false, true),
            [Row::Guide, Row::Group(Group::Computer, 1), Row::Local]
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
            view.rows(&d, "本机同名", "", false, true, true),
            [
                Row::Group(Group::Computer, 2),
                Row::Group(Group::Mobile, 1),
                Row::Remote(0)
            ]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "", true, false, true),
            [
                Row::Group(Group::Computer, 1),
                Row::Remote(3),
                Row::Group(Group::Mobile, 1),
                Row::Remote(0)
            ]
        );
        assert_eq!(
            view.rows(&d, "本机同名", " Linux ", true, false, false),
            [Row::Empty]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "Linux", true, true, true),
            [Row::Empty]
        );
        assert_eq!(
            view.rows(&d, "本机同名", "平板", true, true, true),
            [Row::Group(Group::Mobile, 1), Row::Remote(0)]
        );
    }
}
