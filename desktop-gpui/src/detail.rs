//! Remote device detail. Local shortcuts carry actions only: no IDs, URLs or credentials.
use super::*;
use crate::ui::{BLUE, LINE, device_name, glyph, hint, status};
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex,
};
use gpui_kit::prelude::*;
use std::{fs, path::Path};

// Keep the two device pages aligned without sharing any remote actions with the host.
pub(super) fn device_badge(text: &'static str, online: bool) -> Div {
    h_flex()
        .gap(px(5.))
        .px_2()
        .h(px(24.))
        .flex_none()
        .rounded_full()
        .bg(rgb(0x191b1e))
        .text_color(white())
        .text_size(px(12.))
        .child(
            div()
                .size(px(8.))
                .rounded_full()
                .bg(rgb(if online { 0x00ecad } else { 0xaabac8 })),
        )
        .child(text)
}

fn hero_button(id: &'static str, label: &'static str, cx: &App) -> Button {
    banner_action(id, label, Glyph::ArrowRight, cx)
}

fn banner_action(id: &'static str, label: &'static str, icon: Glyph, cx: &App) -> Button {
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(white())
                .hover(rgba(0xffffff22).into())
                .active(rgba(0x00000042).into()),
        )
        .h(px(44.))
        .px_5()
        .accessibility_label(label)
        .child(div().text_size(px(16.)).text_color(white()).child(label))
        .child(glyph(icon, 0xffffff).size(px(20.)))
}

fn separator() -> Div {
    div().flex_none().w(px(1.)).h(px(22.)).bg(rgb(0xe1e6ea))
}

pub(super) fn device_toolbar(buttons: impl IntoIterator<Item = Button>) -> Div {
    let mut bar = h_flex()
        .h(px(52.))
        .flex_none()
        .border_1()
        .border_t_0()
        .border_color(rgb(0xdfe5ea))
        .rounded_b(px(4.))
        .px(px(3.))
        .bg(white());
    for (i, button) in buttons.into_iter().enumerate() {
        if i > 0 {
            bar = bar.child(separator());
        }
        bar = bar.child(button.flex_1().min_w_0().px(px(3.)).h(px(42.)));
    }
    bar
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Desktop,
    Watch,
    Copy,
    Favorite,
    Rename,
    Refresh,
    Assist,
    Sessions,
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
    const ALL: [Self; 9] = [
        Self::Desktop,
        Self::Watch,
        Self::Copy,
        Self::Favorite,
        Self::Rename,
        Self::Refresh,
        Self::Assist,
        Self::Sessions,
        Self::Settings,
    ];

    fn info(self, favorite: bool) -> (&'static str, &'static str, Glyph) {
        match self {
            Self::Desktop => ("desktop", "进入桌面", Glyph::Globe),
            Self::Watch => ("watch", "观看模式", Glyph::Eye),
            Self::Copy => ("copy", "复制 ID", Glyph::Copy),
            Self::Favorite if favorite => ("favorite", "取消收藏", Glyph::StarFill),
            Self::Favorite => ("favorite", "收藏设备", Glyph::Star),
            Self::Rename => ("rename", "修改备注", Glyph::FileText),
            Self::Refresh => ("refresh", "刷新状态", Glyph::RefreshCw),
            Self::Assist => ("assist", "开始协助", Glyph::Network),
            Self::Sessions => ("sessions", "登录设备", Glyph::CircleUser),
            Self::Settings => ("settings", "设置", Glyph::Settings),
        }
    }

    fn banner_target(online: Option<bool>) -> Self {
        if online != Some(true) {
            Self::Refresh
        } else {
            Self::Desktop
        }
    }

    fn available(self, d: &Device, busy: bool) -> bool {
        match self {
            Self::Desktop | Self::Watch => !busy && d.can_host() && d.online == Some(true),
            Self::Rename => !busy && d.favorite.is_some() && d.row_id.is_some(),
            Self::Favorite | Self::Refresh | Self::Sessions => !busy,
            _ => true,
        }
    }
}

#[derive(Clone, Default)]
struct Shortcuts(Vec<Tool>);

impl Shortcuts {
    fn read(path: &Path) -> Option<Self> {
        if fs::metadata(path).ok()?.len() > 4096 {
            return None;
        }
        let keys: Vec<String> = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        let mut tools = Self::default();
        for key in keys {
            if let Some(t) = Tool::ALL.into_iter().find(|t| t.info(false).0 == key)
                && !tools.0.contains(&t)
            {
                tools.0.push(t);
            }
        }
        Some(tools)
    }

    fn save(&self, root: &Path) -> std::io::Result<()> {
        fs::create_dir_all(root)?;
        let keys: Vec<_> = self.0.iter().map(|t| t.info(false).0).collect();
        let temp = root.join(format!("shortcuts-{}.tmp", uuid::Uuid::new_v4()));
        let result = fs::write(&temp, serde_json::to_vec(&keys)?)
            .and_then(|_| fs::rename(&temp, root.join("shortcuts.json")));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    fn change(&mut self, tool: Tool, change: Change) {
        let pos = self.0.iter().position(|t| *t == tool);
        match (pos, change) {
            (None, Change::Add) => self.0.push(tool),
            (Some(i), Change::Left) if i > 0 => self.0.swap(i, i - 1),
            (Some(i), Change::Right) if i + 1 < self.0.len() => self.0.swap(i, i + 1),
            (Some(i), Change::Remove) => {
                self.0.remove(i);
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Change {
    Add,
    Left,
    Right,
    Remove,
}

pub(super) struct DetailState {
    banner_height: Pixels,
    menu: bool,
    edit: Option<Device>,
    alias: Entity<InputState>,
    shortcuts: Shortcuts,
    draft: Option<Shortcuts>,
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
        let shortcuts = settings::config_dir()
            .and_then(|p| Shortcuts::read(&p.join("shortcuts.json")))
            .unwrap_or_default();
        Self {
            banner_height: px(240.),
            menu: false,
            edit: None,
            alias,
            shortcuts,
            draft: None,
        }
    }

    // Keep the first quick-launch row visible in small windows. Longer
    // shortcut lists and editors still use the shared page scroll container.
    pub(super) fn fit_height(&mut self, height: Pixels) {
        self.banner_height = (height - px(440.)).clamp(px(136.), px(240.));
    }

    pub(super) fn reset(&mut self) {
        self.edit = None;
        self.draft = None;
        self.menu = false;
    }
}

impl Desktop {
    pub(super) fn device_hero(&self, offline: bool, content: impl IntoElement, bar: Div) -> Div {
        let banner = div()
            .relative()
            .w_full()
            .h(self.details.banner_height)
            .flex_none()
            .rounded_t(px(4.))
            .overflow_hidden()
            .bg(rgb(0x1a3146))
            .child(
                img(self.landscape.clone())
                    .size_full()
                    .rounded_t(px(4.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                h_flex()
                    .absolute()
                    .inset_0()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(
                            rgba(if offline { 0x18243291 } else { 0x06141e00 }),
                            0.25,
                        ),
                        linear_color_stop(rgba(if offline { 0x111c2ce5 } else { 0x071522af }), 1.),
                    ))
                    .items_end()
                    .justify_center()
                    .pb(px(28.))
                    .child(content),
            );
        v_flex().flex_none().child(banner).child(bar)
    }

    fn tool_enabled(&self, tool: Tool, d: &Device) -> bool {
        // 收藏与备注共享服务端的偏好版本，编辑时先保留当前草稿。
        if self.details.edit.is_some() && matches!(tool, Tool::Rename | Tool::Favorite) {
            return false;
        }
        tool.available(d, self.busy())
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
            Tool::Assist => self.go(Page::Assist, cx),
            Tool::Sessions => self.go(Page::Sessions, cx),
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
        Button::new((area, tool as usize))
            .ghost()
            .icon(icon)
            .label(label)
            .disabled(!self.tool_enabled(tool, d))
            .when(tool == Tool::Watch, |button| {
                button.tooltip("观看模式 · 仅查看")
            })
            .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(tool, w, cx)))
    }

    fn device_heading(&self, d: &Device, cx: &Context<Self>) -> Div {
        if self.details.edit.is_some() {
            return h_flex()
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
            .h(px(36.))
            .gap_2()
            .child(device_badge(text, d.online == Some(true)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(0x141b24))
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(device_name(d)),
            )
            .child(menu)
            .child(div().flex_1())
            .child(hint(format!("ID  {}", d.id)).flex_none())
    }

    fn shortcut_area(&self, d: &Device, cx: &Context<Self>) -> Div {
        let mut heading = h_flex()
            .h(px(
                if self.details.draft.is_some() || !self.details.shortcuts.0.is_empty() {
                    32.
                } else {
                    22.
                },
            ))
            .gap_2()
            .child("快速启动")
            .child(div().flex_1());
        if let Some(draft) = &self.details.draft {
            heading =
                heading
                    .child(
                        Button::new("tools-cancel")
                            .ghost()
                            .label("取消")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.details.draft = None;
                                cx.notify();
                            })),
                    )
                    .child(Button::new("tools-save").primary().label("保存").on_click(
                        cx.listener(|v, _, _, cx| {
                            if let Some(draft) = v.details.draft.take() {
                                let saved = settings::config_dir()
                                    .is_some_and(|dir| draft.save(&dir).is_ok());
                                v.details.shortcuts = draft;
                                v.notice = if saved {
                                    String::new()
                                } else {
                                    "无法写入本机配置，本次启动期间仍可使用这些快捷方式".into()
                                };
                                cx.notify();
                            }
                        }),
                    ));
            let mut editor = v_flex()
                .gap_2()
                .p_3()
                .bg(white())
                .rounded_md()
                .border_1()
                .border_color(rgb(LINE))
                .child(hint(
                    "选择要显示的操作，使用箭头调整顺序。快捷方式保存在本机。",
                ));
            let mut options = h_flex().flex_wrap().gap_1();
            for tool in Tool::ALL {
                if draft.0.contains(&tool) || (tool == Tool::Rename && d.favorite.is_none()) {
                    continue;
                }
                options = options.child(
                    Button::new(("pin", tool as usize))
                        .ghost()
                        .icon(Glyph::Plus)
                        .label(tool.info(self.directory.star(d)).1)
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.edit_tool(tool, Change::Add, cx)),
                        ),
                );
            }
            editor = editor.child(options);
            let mut pinned = h_flex().flex_wrap().gap_2();
            for (i, &tool) in draft.0.iter().enumerate() {
                let mut row = h_flex()
                    .bg(rgb(0xeff5fc))
                    .px_2()
                    .rounded_md()
                    .child(tool.info(self.directory.star(d)).1);
                for (change, label, icon, disabled) in [
                    (Change::Left, "前移", Glyph::ArrowLeft, i == 0),
                    (
                        Change::Right,
                        "后移",
                        Glyph::ArrowRight,
                        i + 1 == draft.0.len(),
                    ),
                    (Change::Remove, "移除", Glyph::Close, false),
                ] {
                    row = row.child(
                        Button::new((label, i))
                            .ghost()
                            .compact()
                            .disabled(disabled)
                            .icon(icon)
                            .tooltip(label)
                            .accessibility_label(format!(
                                "{label}{}",
                                tool.info(self.directory.star(d)).1
                            ))
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.edit_tool(tool, change, cx)),
                            ),
                    );
                }
                pinned = pinned.child(row);
            }
            return v_flex().gap_2().child(heading).child(editor.child(pinned));
        }
        let shortcuts = &self.details.shortcuts;
        let mut body = h_flex()
            .min_h(px(170.))
            .flex_wrap()
            .gap_2()
            .p_3()
            .border_1()
            .border_dashed()
            .border_color(rgb(LINE))
            .rounded_md();
        if shortcuts.0.is_empty() {
            body = body.justify_center().child(
                Button::new("shortcut-add")
                    .ghost()
                    .accessibility_label("添加快速启动操作")
                    .size(px(100.))
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .justify_center()
                                    .size(px(48.))
                                    .rounded_full()
                                    .bg(rgb(0xe9edf0))
                                    .child(glyph(Glyph::Plus, 0x5c6570).size(px(22.))),
                            )
                            .child(div().text_color(rgb(BLUE)).child("添加")),
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.configure_tools(cx))),
            );
        } else {
            heading = heading.child(
                Button::new("shortcut-edit")
                    .ghost()
                    .label("编辑")
                    .on_click(cx.listener(|v, _, _, cx| v.configure_tools(cx))),
            );
            for &tool in &shortcuts.0 {
                let (_, label, icon) = tool.info(self.directory.star(d));
                let enabled = self.tool_enabled(tool, d);
                body = body.child(
                    Button::new(("shortcut", tool as usize))
                        .ghost()
                        .size(px(100.))
                        .disabled(!enabled)
                        .accessibility_label(label)
                        .child(
                            v_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .size(px(44.))
                                        .rounded(px(12.))
                                        .justify_center()
                                        .bg(rgb(if enabled { 0xe6f0ff } else { 0xe9edf0 }))
                                        .child(
                                            glyph(icon, if enabled { BLUE } else { 0x788899 })
                                                .size(px(22.)),
                                        ),
                                )
                                .child(label),
                        )
                        .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(tool, w, cx))),
                );
            }
        }
        v_flex().gap(px(6.)).child(heading).child(body)
    }

    fn configure_tools(&mut self, cx: &mut Context<Self>) {
        if self.details.draft.is_none() {
            self.details.draft = Some(self.details.shortcuts.clone());
        }
        cx.notify();
    }

    fn edit_tool(&mut self, tool: Tool, change: Change, cx: &mut Context<Self>) {
        if let Some(editor) = self.details.draft.as_mut() {
            editor.change(tool, change);
            cx.notify();
        }
    }

    pub(super) fn device_detail(&self, cx: &Context<Self>) -> Div {
        let Some(d) = self.directory.selected() else {
            return hint("请重新选择设备");
        };
        let action = Tool::banner_target(d.online);
        let offline = d.online != Some(true);
        let enter = match d.online {
            Some(true) if !d.can_host() => hero_button("detail-enter", "此设备仅可主控", cx),
            Some(true) => hero_button("detail-enter", "进入桌面", cx).tooltip("打开远程桌面"),
            Some(false) => banner_action("detail-refresh", "刷新状态", Glyph::RefreshCw, cx)
                .tooltip("设备离线，请确认已开机并联网"),
            None => banner_action("detail-refresh", "刷新状态", Glyph::RefreshCw, cx)
                .tooltip("暂未收到在线状态"),
        }
        .disabled(!action.available(d, self.busy()))
        .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(action, w, cx)));
        let tools = [
            Tool::Copy,
            Tool::Watch,
            Tool::Favorite,
            if Tool::Rename.available(d, false) {
                Tool::Rename
            } else {
                Tool::Refresh
            },
        ];
        let bar = device_toolbar(
            tools
                .into_iter()
                .map(|tool| self.tool_button(d, tool, "toolbar", cx)),
        )
        .child(separator())
        .child(
            Button::new("shortcut-configure")
                .ghost()
                .icon(Glyph::LayoutDashboard)
                .size(px(42.))
                .mx(px(2.))
                .tooltip("管理快速启动")
                .accessibility_label("管理快速启动")
                .disabled(self.details.draft.is_some())
                .on_click(cx.listener(|v, _, _, cx| v.configure_tools(cx))),
        );
        v_flex()
            .child(self.device_heading(d, cx).mb(px(20.)))
            .child(self.device_hero(offline, enter, bar))
            .child(self.shortcut_area(d, cx).mt_4())
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Shortcuts, Tool, account, fs};

    #[test]
    fn order_is_unique_and_cancel_does_not_affect_committed_tools() {
        let mut saved = Shortcuts::default();
        for t in [Tool::Copy, Tool::Copy, Tool::Favorite, Tool::Refresh] {
            saved.change(t, Change::Add);
        }
        let mut draft = saved.clone();
        draft.change(Tool::Copy, Change::Left);
        draft.change(Tool::Refresh, Change::Right);
        draft.change(Tool::Favorite, Change::Left);
        draft.change(Tool::Copy, Change::Right);
        draft.change(Tool::Refresh, Change::Remove);
        assert_eq!(draft.0, [Tool::Favorite, Tool::Copy]);
        assert_eq!(saved.0, [Tool::Copy, Tool::Favorite, Tool::Refresh]);
    }

    #[test]
    fn persisted_actions_are_whitelisted_and_never_include_targets() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let path = root.join("shortcuts.json");
        fs::write(
            &path,
            br#"["copy","watch","arbitrary","copy","favorite","ID:42"]"#,
        )
        .unwrap();
        let list = Shortcuts::read(&path).unwrap();
        assert_eq!(list.0, [Tool::Copy, Tool::Watch, Tool::Favorite]);
        list.save(&root).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            r#"["copy","watch","favorite"]"#
        );
        fs::write(&path, b"{").unwrap();
        assert!(Shortcuts::read(&path).is_none());
        fs::write(&path, format!("[{}]", " ".repeat(4096))).unwrap();
        assert!(Shortcuts::read(&path).is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn only_desktop_hosts_can_receive_calls() {
        for platform in ["Linux", "Android", "Windows", "macOS"] {
            let d = account::fixture("1234567890", "Laptop", platform, Some(true));
            for mode in [Tool::Desktop, Tool::Watch] {
                assert_eq!(
                    mode.available(&d, false),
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
                    Tool::Watch.available(&device, busy),
                    Tool::Desktop.available(&device, busy),
                );
            }
        }
    }

    #[test]
    fn offline_targets_do_not_dial_and_unknown_servers_cannot_change_aliases() {
        let mut device = account::fixture("1", "Desk", "Windows", Some(false));
        assert!(!Tool::Desktop.available(&device, false));
        assert!(Tool::Copy.available(&device, false));
        assert!(!Tool::Rename.available(&device, false));
        device.online = None;
        assert!(!Tool::Desktop.available(&device, false));
        device.online = Some(true);
        device.favorite = Some(true);
        assert!(Tool::Rename.available(&device, false));
        assert!(Tool::Desktop.available(&device, false));
        assert!(!Tool::Desktop.available(&device, true));
    }
}
