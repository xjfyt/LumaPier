//! Remote device detail. A shortcut launches one named app on the selected computer.
use super::*;
use crate::catalog::AppEntry;
use crate::ui::{BLUE, INK, LINE, MUTED, WASH, device_name, glyph, hint, status};
use component::{
    Disableable, Icon, IconName as Glyph,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex,
};
use gpui_kit::prelude::*;
use layout::Layout;
use palette::Mode;
use std::{cell::RefCell, collections::HashMap};

mod apps;
mod cover;
mod layout;
mod palette;

pub(super) use apps::{columns as shortcut_columns, shortcut_tile};
pub(super) use cover::banner_action;
pub(crate) use layout::{app_badge, app_icon};

// Keep the two device pages aligned without sharing any remote actions with the host.
pub(super) fn device_badge(text: &'static str, online: bool) -> Div {
    h_flex()
        .gap(px(6.))
        .px(px(10.))
        .h(px(28.))
        .flex_none()
        .rounded_full()
        .bg(rgb(if online { INK } else { 0xf6f7f9 }))
        .when(!online, |badge| badge.border_1().border_color(rgb(LINE)))
        .text_color(rgb(if online { 0xffffff } else { MUTED }))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            div()
                .size(px(7.))
                .rounded_full()
                .bg(rgb(if online { 0x22c55e } else { 0xa1a7b0 })),
        )
        .child(text)
}

fn separator() -> Div {
    div().flex_none().w(px(1.)).h(px(24.)).bg(rgb(LINE))
}

// Four labels of up to four CJK characters, plus the fixed 64px menu.
// Preserve an 8px gutter on each side at the minimum window width.
fn tool_metrics(width: Pixels) -> (Pixels, Pixels, Pixels) {
    if width < px(502.) {
        (px(18.), px(6.), px(13.))
    } else {
        (px(20.), px(8.), px(14.))
    }
}

pub(super) fn device_toolbar(buttons: impl IntoIterator<Item = Button>) -> Div {
    let mut bar = h_flex()
        .h(px(48.))
        .flex_none()
        .rounded_b(px(13.))
        .bg(rgb(0xfafbfc));
    for (i, button) in buttons.into_iter().enumerate() {
        if i > 0 {
            bar = bar.child(separator());
        }
        bar = bar.child(button.flex_1().min_w_0().p_0().h_full());
    }
    bar
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Tool {
    Transfer,
    Restart,
    Shutdown,
    Desktop,
    Watch,
    Copy,
    Favorite,
    Rename,
    Refresh,
    Settings,
}

impl Device {
    // The native registry reports canonical platform names. Online presence
    // alone does not imply this version can share a desktop on that platform.
    pub(super) fn can_host(&self) -> bool {
        matches!(self.platform.as_str(), "Windows" | "macOS")
    }
}

impl Tool {
    const ORDER: [Self; 7] = [
        Self::Transfer,
        Self::Watch,
        Self::Favorite,
        Self::Copy,
        Self::Rename,
        Self::Restart,
        Self::Shutdown,
    ];

    fn info(self, favorite: bool) -> (&'static str, &'static str, Icon) {
        match self {
            Self::Transfer => (
                "transfer",
                "文件传输",
                layout::icon(gpui_kit_assets::IconName::FolderSync),
            ),
            Self::Restart => (
                "restart",
                "重启",
                layout::icon(gpui_kit_assets::IconName::RotateCw),
            ),
            Self::Shutdown => (
                "shutdown",
                "关机",
                layout::icon(gpui_kit_assets::IconName::Power),
            ),
            Self::Desktop => ("desktop", "进入桌面", Glyph::Globe.into()),
            Self::Watch => ("watch", "观看模式", Glyph::Eye.into()),
            Self::Copy => ("copy", "复制 ID", Glyph::Copy.into()),
            Self::Favorite if favorite => ("favorite", "取消收藏", Glyph::StarFill.into()),
            Self::Favorite => ("favorite", "收藏设备", Glyph::Star.into()),
            Self::Rename => ("rename", "修改备注", Glyph::FileText.into()),
            Self::Refresh => ("refresh", "刷新状态", Glyph::RefreshCw.into()),
            Self::Settings => ("settings", "设置", Glyph::Settings.into()),
        }
    }

    fn banner_target(online: Option<bool>) -> Self {
        if online != Some(true) {
            Self::Refresh
        } else {
            Self::Desktop
        }
    }

    fn disabled_reason(self, d: &Device, busy: bool) -> Option<&'static str> {
        match self {
            Self::Copy | Self::Settings => None,
            _ if busy => Some("请等待当前操作完成"),
            Self::Rename if d.favorite.is_none() || d.row_id.is_none() => {
                Some("此设备暂不支持修改备注")
            }
            Self::Rename | Self::Favorite | Self::Refresh => None,
            Self::Transfer if !matches!(d.platform.as_str(), "Windows" | "macOS" | "Linux") => {
                Some("此设备暂不支持文件传输")
            }
            Self::Desktop | Self::Watch | Self::Restart | Self::Shutdown if !d.can_host() => {
                Some("此设备暂不支持该操作")
            }
            _ if d.online != Some(true) => Some("设备上线后可用"),
            _ if d.row_id.is_none() => Some("设备记录待确认，请刷新列表"),
            _ => None,
        }
    }
}

pub(super) struct DetailState {
    pub(super) content_width: Pixels,
    cover: cover::Cover,
    menu: bool,
    edit: Option<Device>,
    alias: Entity<InputState>,
    picker: Option<WeakEntity<apps::Picker>>,
    layouts: RefCell<HashMap<String, Layout>>,
}

impl DetailState {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Desktop>) -> Self {
        let alias = cx.new(|cx| InputState::new(window, cx).placeholder("清空备注后恢复设备名称"));
        cx.subscribe(&alias, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && view.page == Page::Device {
                view.save_alias(cx);
            }
        })
        .detach();
        cx.subscribe_in(&cx.entity(), window, |view, _, _: &ResetInputs, w, cx| {
            view.details
                .alias
                .update(cx, |state, cx| state.set_value("", w, cx));
        })
        .detach();
        Self {
            content_width: px(623.),
            cover: cover::Cover::default(),
            menu: false,
            edit: None,
            alias,
            picker: None,
            layouts: Default::default(),
        }
    }

    pub(super) fn fit_size(&mut self, content_width: Pixels) {
        self.content_width = content_width.clamp(px(1.), px(980.));
    }

    pub(super) fn reset(&mut self) {
        self.edit = None;
        self.menu = false;
        self.cover.hovered = false;
    }
}

impl Desktop {
    pub(super) fn connection_blocked(&self) -> Option<&'static str> {
        if self.busy() {
            Some("请等待当前操作完成")
        } else if self.live.engaged() {
            Some("请先结束当前会话")
        } else if self.task_busy() {
            Some("请先结束当前设备任务")
        } else if !self.live.ready {
            Some("本机实时通道尚未连接")
        } else {
            None
        }
    }

    fn tool_enabled(&self, tool: Tool, d: &Device) -> bool {
        self.tool_disabled_reason(tool, d).is_none()
    }

    fn tool_disabled_reason(&self, tool: Tool, d: &Device) -> Option<&'static str> {
        // 收藏与备注共享服务端的偏好版本，编辑时先保留当前草稿。
        if self.details.edit.is_some() && matches!(tool, Tool::Rename | Tool::Favorite) {
            return Some("请先保存或取消备注");
        }
        if let Some(reason) = tool.disabled_reason(d, self.busy()) {
            return Some(reason);
        }
        match tool {
            Tool::Watch | Tool::Desktop => self.connection_blocked(),
            Tool::Transfer | Tool::Restart | Tool::Shutdown => self
                .connection_blocked()
                .or((!self.live.tools).then_some("请先升级服务端以使用设备工具")),
            _ => None,
        }
    }

    fn perform_tool(&mut self, tool: Tool, w: &mut Window, cx: &mut Context<Self>) {
        self.details.menu = false;
        let Some(d) = self.directory.selected() else {
            return;
        };
        if self.page != Page::Device || !self.tool_enabled(tool, d) {
            return;
        }
        self.notice.clear();
        match tool {
            Tool::Desktop => self.launch(Target::Web, cx),
            Tool::Watch => self.launch(Target::Watch, cx),
            Tool::Favorite => self.favorite(cx),
            Tool::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(d.id.clone()));
                self.notice = "已复制设备 ID".into();
            }
            Tool::Rename => {
                self.details.edit = Some(d.clone());
                self.details.alias.update(cx, |state, cx| {
                    state.set_value(d.alias.clone(), w, cx);
                    state.focus(w, cx);
                });
            }
            Tool::Refresh => self.refresh(cx),
            Tool::Transfer => self.send_selected_file(cx),
            Tool::Restart | Tool::Shutdown => self.ask_power(tool == Tool::Restart, cx),
            Tool::Settings => self.go(Page::Settings, cx),
        }
        cx.notify();
    }

    fn save_alias(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(d)) = (self.session.clone(), self.details.edit.clone()) else {
            return;
        };
        if self.busy() || self.page != Page::Device {
            return;
        }
        // Submit the version from the start of editing, even if a periodic
        // refresh observed another client's newer preference in the meantime.
        if !self
            .directory
            .selected()
            .is_some_and(|now| now.id == d.id && now.row_id == d.row_id)
        {
            self.details.reset();
            self.notice = "设备记录已变更，请重新选择设备".into();
            cx.notify();
            return;
        }
        let alias = self.details.alias.read(cx).value().trim().to_owned();
        if alias.chars().count() > 128 || alias.chars().any(char::is_control) {
            self.notice = "备注最多 128 个字符，不能包含控制字符".into();
            cx.notify();
            return;
        }
        if alias == d.alias {
            self.details.edit = None;
            cx.notify();
            return;
        }
        let row = d.row_id;
        self.action(
            "正在保存备注",
            cx,
            move || session.set_alias(&d, &alias),
            move |view, _, cx| {
                if view.details.edit.as_ref().is_some_and(|d| d.row_id == row) {
                    view.details.edit = None;
                }
                view.refresh(cx);
            },
        );
    }

    fn tool_button(
        &self,
        d: &Device,
        tool: Tool,
        area: &'static str,
        cx: &Context<Self>,
    ) -> Button {
        let (_, label, icon) = tool.info(self.directory.star(d));
        let reason = self.tool_disabled_reason(tool, d);
        let (icon_size, gap, font) = tool_metrics(self.details.content_width);
        Button::new((area, tool as usize))
            .ghost()
            .accessibility_label(label)
            .child(
                h_flex()
                    .gap(gap)
                    .min_w_0()
                    .text_size(font)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon.size(icon_size))
                    .child(div().min_w_0().truncate().child(label)),
            )
            .disabled(reason.is_some())
            .when(tool == Tool::Watch && reason.is_none(), |button| {
                button.tooltip("观看模式 · 仅查看")
            })
            .when_some(reason, |button, why| button.tooltip(why))
            .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(tool, w, cx)))
    }

    pub(super) fn device_detail_heading(&self, cx: &Context<Self>) -> Div {
        let Some(d) = self.directory.selected() else {
            return hint("请重新选择设备");
        };
        if self.details.edit.is_some() {
            return h_flex()
                .w_full()
                .gap_2()
                .h(px(36.))
                .child("设备备注")
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.details.alias)
                            .cleanable(true)
                            .disabled(self.busy()),
                    ),
                )
                .child(
                    Button::new("alias-cancel")
                        .ghost()
                        .label("取消")
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.details.edit = None;
                            v.notice.clear();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("alias-save")
                        .primary()
                        .label("保存")
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| v.save_alias(cx))),
                );
        }
        let (text, _) = status(d);
        let mut actions = v_flex()
            .w(px(192.))
            .child(
                hint(format!("{}  ·  ID {}", d.platform, d.id))
                    .truncate()
                    .p_2(),
            )
            .child(chrome::divider());
        for tool in [
            Tool::Rename,
            Tool::Copy,
            Tool::Favorite,
            Tool::Refresh,
            Tool::Settings,
        ] {
            if tool != Tool::Rename || d.favorite.is_some() {
                let (id, label, icon) = tool.info(self.directory.star(d));
                if tool == Tool::Settings {
                    actions = actions.child(chrome::divider());
                }
                actions = actions.child(
                    chrome::action(id, label, icon)
                        .disabled(!self.tool_enabled(tool, d))
                        .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(tool, w, cx))),
                );
            }
        }
        let menu = Popover::new("detail-more")
            .anchor(Anchor::TopRight)
            .p(px(4.))
            .offset(px(6.))
            .rounded(px(8.))
            .trigger(
                Button::new("device-menu")
                    .ghost()
                    .icon(Glyph::EllipsisVertical)
                    .accessibility_label("设备菜单"),
            )
            .open(self.details.menu)
            .on_open_change(cx.listener(|v, open: &bool, _, cx| {
                v.details.menu = *open;
                cx.notify();
            }))
            .child(actions);

        h_flex()
            .min_w_0()
            .h(px(36.))
            .gap(px(12.))
            .child(device_badge(text, d.online == Some(true)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(INK))
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(device_name(d)),
            )
            .child(menu)
    }

    pub(super) fn device_detail(&self, cx: &Context<Self>) -> Div {
        let Some(d) = self.directory.selected() else {
            return hint("请重新选择设备");
        };
        let offline = d.online != Some(true);
        let enter = self.remote_cover_action(d, cx);
        let Some(scope) = self.detail_scope() else {
            return hint("请重新选择设备");
        };
        let layout = self.details.layout(&scope);
        let tools = layout.tools.into_iter().take(layout::PINNED);
        let bar = device_toolbar(tools.map(|tool| self.tool_button(d, tool, "toolbar", cx)))
            .child(separator())
            .child(
                Button::new("detail-tools")
                    .ghost()
                    .child(glyph(Glyph::LayoutDashboard, INK).size(px(20.)))
                    .w(px(64.))
                    .h_full()
                    .tooltip("更多工具")
                    .accessibility_label("更多工具")
                    .on_click(cx.listener(|v, _, w, cx| v.open_palette(Mode::Tools, w, cx))),
            );
        v_flex()
            .items_center()
            .w_full()
            .flex_none()
            .child(self.device_hero(offline, enter, bar))
            .when(d.can_host(), |page| {
                page.child(self.shortcut_area(d, &layout, cx).mt(px(24.)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Tool, account, px, tool_metrics};

    #[test]
    fn pinned_tools_keep_four_character_labels_at_minimum_width() {
        for width in [443., 501., 502., 623., 980.] {
            let (icon, gap, font) = tool_metrics(px(width));
            let available = (px(width) - px(2. + 64. + 4.)) / 4.;
            assert!(icon + gap + font * 4. + px(16.) <= available);
        }
    }

    #[test]
    fn only_file_transfer_can_target_linux() {
        for platform in ["Windows", "macOS", "Linux", "Android"] {
            let d = account::fixture("1234567890", "Laptop", platform, Some(true));
            for tool in [Tool::Transfer, Tool::Restart, Tool::Shutdown] {
                assert_eq!(
                    tool.disabled_reason(&d, false).is_none(),
                    d.can_host() || (tool == Tool::Transfer && platform == "Linux")
                );
                assert!(tool.disabled_reason(&d, true).is_some());
            }
        }
    }

    #[test]
    fn only_desktop_hosts_can_receive_calls() {
        for platform in ["Linux", "Android", "Windows", "macOS"] {
            let d = account::fixture("1234567890", "Laptop", platform, Some(true));
            for mode in [Tool::Desktop, Tool::Watch] {
                assert_eq!(
                    mode.disabled_reason(&d, false).is_none(),
                    matches!(platform, "Windows" | "macOS")
                );
            }
        }
    }

    #[test]
    fn offline_banner_refreshes_without_launching_a_session() {
        assert_eq!(Tool::banner_target(Some(false)), Tool::Refresh);
        assert_eq!(Tool::banner_target(Some(true)), Tool::Desktop);
        assert_eq!(Tool::banner_target(None), Tool::Refresh);
    }

    #[test]
    fn watch_uses_the_same_availability_as_desktop() {
        for online in [Some(false), None, Some(true)] {
            let device = account::fixture("1", "Desk", "Windows", online);
            for busy in [false, true] {
                assert_eq!(
                    Tool::Watch.disabled_reason(&device, busy),
                    Tool::Desktop.disabled_reason(&device, busy),
                );
            }
        }
    }

    #[test]
    fn offline_targets_do_not_dial_and_unknown_servers_cannot_change_aliases() {
        let mut device = account::fixture("1", "Desk", "Windows", Some(false));
        assert_eq!(
            Tool::Desktop.disabled_reason(&device, false),
            Some("设备上线后可用")
        );
        assert!(Tool::Copy.disabled_reason(&device, false).is_none());
        assert!(Tool::Rename.disabled_reason(&device, false).is_some());
        device.online = None;
        assert!(Tool::Desktop.disabled_reason(&device, false).is_some());
        device.online = Some(true);
        device.favorite = Some(true);
        assert!(Tool::Rename.disabled_reason(&device, false).is_none());
        assert!(Tool::Desktop.disabled_reason(&device, false).is_none());
        assert!(Tool::Desktop.disabled_reason(&device, true).is_some());
    }

    #[test]
    fn tool_explanations_distinguish_platform_limits_from_offline_and_busy_states() {
        let device = account::fixture("1", "Desk", "Linux", Some(false));
        assert_eq!(
            Tool::Desktop.disabled_reason(&device, false),
            Some("此设备暂不支持该操作")
        );
        assert_eq!(
            Tool::Transfer.disabled_reason(&device, false),
            Some("设备上线后可用")
        );
        assert_eq!(
            Tool::Transfer.disabled_reason(&device, true),
            Some("请等待当前操作完成")
        );
        assert!(Tool::Copy.disabled_reason(&device, true).is_none());
        assert!(Tool::Settings.disabled_reason(&device, true).is_none());
    }
}
