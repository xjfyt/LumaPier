//! Desktop preferences. No credentials, identity material or account data.
use super::*;
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    switch::Switch,
    v_flex,
};
use gpui_kit::prelude::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const BLUE: u32 = 0x2869da;
const MUTED: u32 = 0x526580;
const DEFAULT_KEYS: [u8; 4] = [1, 2, 3, 4];
const BINDINGS: [(&str, Page, Glyph); 4] = [
    ("全部设备", Page::Directory, Glyph::LayoutDashboard),
    ("收藏设备", Page::Favorites, Glyph::Star),
    ("开始协助", Page::Assist, Glyph::Network),
    ("设置", Page::Settings, Glyph::Settings),
];
const HOMES: [(&str, Page); 3] = [
    ("全部设备", Page::Directory),
    ("收藏设备", Page::Favorites),
    ("开始协助", Page::Assist),
];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    General,
    Security,
    Keyboard,
    Network,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::General, "常规"),
    (Tab::Security, "安全"),
    (Tab::Keyboard, "键盘"),
    (Tab::Network, "网络"),
];

pub(super) struct Settings {
    tab: Tab,
    home_index: usize,
    pub(super) reduce_motion: bool,
    pub(super) show_offline: bool,
    pub(super) remember_devices: bool,
    pub(super) remember_login: bool,
    pub(super) allow_account: bool,
    pub(super) close_to_tray: bool,
    pub(super) auto_refresh: bool,
    shortcuts: bool,
    keys: [u8; 4],
    editing: Option<usize>,
    site: Option<String>,
    site_draft: Option<Entity<InputState>>,
    storage: Option<PathBuf>,
    warning: Option<&'static str>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tab: Tab::General,
            home_index: 0,
            reduce_motion: false,
            show_offline: true,
            remember_devices: true,
            remember_login: account::CAN_REMEMBER,
            allow_account: true,
            close_to_tray: true,
            auto_refresh: true,
            shortcuts: true,
            keys: DEFAULT_KEYS,
            editing: None,
            site: None,
            site_draft: None,
            storage: None,
            warning: None,
        }
    }
}

#[cfg(test)]
pub(super) fn config_dir() -> Option<PathBuf> {
    None
}

#[cfg(not(test))]
pub(super) fn config_dir() -> Option<PathBuf> {
    let dir = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        dir("LOCALAPPDATA")?
    } else if cfg!(target_os = "macos") {
        dir("HOME")?.join("Library/Application Support")
    } else {
        dir("XDG_CONFIG_HOME").or_else(|| dir("HOME").map(|d| d.join(".config")))?
    };
    Some(base.join("LumaPier").join("desktop"))
}

pub(super) fn read_config(path: &Path) -> io::Result<Value> {
    const MAX_SIZE: usize = 16 * 1024;
    let mut buf = Vec::new();
    fs::File::open(path)?
        .take(MAX_SIZE as u64 + 1)
        .read_to_end(&mut buf)?;
    if buf.len() > MAX_SIZE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let data: Value = serde_json::from_slice(&buf)?;
    if data["version"] != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}

pub(super) fn write_config(path: &Path, data: &Value) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec_pretty(data)?)?;
        file.flush()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn site_preset() -> String {
    if cfg!(test) {
        "https://example.org".into()
    } else {
        default_site()
    }
}

impl Settings {
    #[cfg(test)]
    pub(super) fn show_tab_for_test(&mut self, i: usize) {
        self.select_tab(TABS[i].0);
    }

    fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.editing = None;
    }

    pub(super) fn load() -> Self {
        let path = config_dir().map(|dir| dir.join("settings-v1.json"));
        if cfg!(test) && path.is_none() {
            return Self::default();
        }
        Self::load_path(path)
    }

    fn load_path(storage: Option<PathBuf>) -> Self {
        let mut settings = Self {
            storage,
            ..Self::default()
        };
        let Some(path) = &settings.storage else {
            settings.remember_login = false;
            settings.allow_account = false;
            settings.warning = Some("本机配置目录不可用，设置只在本次运行生效。");
            return settings;
        };
        let value = match read_config(path) {
            Ok(value) => value,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return settings,
            Err(_) => {
                settings.storage = None;
                settings.remember_login = false;
                settings.allow_account = false;
                settings.warning = Some("无法读取已有配置，已保留原文件。本次修改不会写入磁盘。");
                return settings;
            }
        };
        settings.home_index = value["home"]
            .as_u64()
            .filter(|&i| i < HOMES.len() as u64)
            .unwrap_or(0) as usize;
        settings.reduce_motion = value["reduce_motion"].as_bool().unwrap_or(false);
        settings.show_offline = value["show_offline"].as_bool().unwrap_or(true);
        settings.close_to_tray = value["close_to_tray"].as_bool().unwrap_or(true);
        settings.remember_devices = value["remember_devices"].as_bool().unwrap_or(true);
        // Missing keys are normal when upgrading from 0.1.1. An explicit
        // opt-out or a malformed value must never enable unattended access.
        let default_on = |key: &str| value.get(key).is_none_or(|v| v.as_bool() == Some(true));
        settings.allow_account = default_on("allow_account");
        settings.remember_login = account::CAN_REMEMBER && default_on("remember_login");
        settings.auto_refresh = value["auto_refresh"].as_bool().unwrap_or(true);
        settings.shortcuts = value["shortcuts"].as_bool().unwrap_or(true);
        if let Ok(keys) = serde_json::from_value::<[u8; 4]>(value["keys"].clone())
            && keys
                .iter()
                .enumerate()
                .all(|(i, k)| (1..=9).contains(k) && !keys[..i].contains(k))
        {
            settings.keys = keys;
        }
        settings.site = value["site"]
            .as_str()
            .and_then(|s| account::normalize_site(s).ok());
        settings
    }

    fn save(&mut self) {
        let Some(path) = &self.storage else { return };
        let data = json!({
            "version": 1, "home": self.home_index, "reduce_motion": self.reduce_motion,
            "show_offline": self.show_offline,
            "remember_devices": self.remember_devices, "close_to_tray": self.close_to_tray,
            "remember_login": self.remember_login, "allow_account": self.allow_account,
            "auto_refresh": self.auto_refresh, "shortcuts": self.shortcuts,
            "keys": self.keys, "site": self.site,
        });
        self.warning = write_config(path, &data)
            .err()
            .map(|_| "保存失败，设置只在本次运行生效。请检查配置目录写入权限。");
    }

    pub(super) fn site_or_default(&self) -> String {
        self.site.clone().unwrap_or_else(site_preset)
    }

    fn write_site(&mut self, input: Option<&str>, preset: &str) -> Result<String, String> {
        let normalized = account::normalize_site(input.unwrap_or(preset))?;
        self.site = (normalized != preset).then(|| normalized.clone());
        self.save();
        Ok(normalized)
    }

    pub(super) fn home(&self) -> Page {
        HOMES[self.home_index].1
    }

    pub(super) fn handle_key(&self, event: &KeyDownEvent) -> Option<Page> {
        if !self.shortcuts
            || event.is_held
            || event.prefer_character_input
            || event.keystroke.modifiers != Modifiers::secondary_key()
        {
            return None;
        }
        let [digit @ b'1'..=b'9'] = event.keystroke.key.as_bytes() else {
            return None;
        };
        let index = self.keys.iter().position(|k| *k == *digit - b'0')?;
        Some(BINDINGS[index].1)
    }

    fn assign(&mut self, index: usize, key: u8) {
        if index >= self.keys.len() || !(1..=9).contains(&key) {
            return;
        }
        if let Some(other) = self.keys.iter().position(|k| *k == key) {
            self.keys.swap(index, other);
        } else {
            self.keys[index] = key;
        }
        self.editing = None;
    }
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

pub(super) fn item(
    icon: Glyph,
    title: &'static str,
    note: impl Into<SharedString>,
    control: impl IntoElement,
) -> Div {
    h_flex()
        .w_full()
        .min_h(px(70.))
        .flex_none()
        .px(px(16.))
        .py(px(12.))
        .gap(px(14.))
        .bg(white())
        .border_1()
        .border_color(rgb(0xdfe6ef))
        .rounded(px(5.))
        .child(ui::glyph(icon, ui::INK).size(px(20.)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(title)
                .child(caption(note)),
        )
        .child(control)
}

impl Desktop {
    pub(super) fn settings_page(&self, cx: &Context<Self>) -> Div {
        let tab = self.settings.tab;
        const SLOT: f32 = 64.;
        const GAP: f32 = 8.;
        const MARK: f32 = 24.;
        let mut tabs = h_flex().relative().gap(px(GAP)).pb(px(3.)).flex_none();
        for (index, (key, label)) in TABS.into_iter().enumerate() {
            tabs = tabs.child(
                Button::new(("settings-tab", index))
                    .ghost()
                    .w(px(SLOT))
                    .accessibility_label(label)
                    .child(
                        div()
                            .text_color(rgb(if key == tab { BLUE } else { ui::INK }))
                            .child(label),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.settings.tab != key {
                            v.settings.select_tab(key);
                            cx.notify();
                        }
                    })),
            );
        }
        let target = (SLOT - MARK) / 2. + f32::from(tab as u8) * (SLOT + GAP);
        let mark = div()
            .absolute()
            .bottom_0()
            .h(px(3.))
            .w(px(MARK))
            .rounded_full()
            .bg(rgb(BLUE));
        let tabs = if self.settings.reduce_motion {
            tabs.child(mark.left(px(target)))
        } else {
            tabs.child(mark.with_spring(
                "settings-underline",
                ui::move_to(target).with_epsilon(0.2),
                |d, x| d.left(px(x)),
            ))
        };
        let content = match tab {
            Tab::General => self.settings_general(cx),
            Tab::Security => self.settings_security(cx),
            Tab::Keyboard => self.settings_keyboard(cx),
            Tab::Network => self.settings_network(cx),
        };
        v_flex()
            .flex_1()
            .min_h_0()
            .size_full()
            .gap(px(15.))
            .child(
                div()
                    .text_size(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .child("设置"),
            )
            .child(tabs)
            .when_some(self.settings.warning, |d, msg| d.child(caption(msg)))
            .child(
                v_flex()
                    .id(("settings-list", tab as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(ui::reveal(
                        content,
                        ("settings-content", tab as usize),
                        self.settings.reduce_motion,
                    )),
            )
    }

    pub(super) fn change_preference(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let was_reduced = self.settings.reduce_motion;
        change(&mut self.settings);
        if was_reduced != self.settings.reduce_motion {
            // Native GPUI dropdowns, dialogs and switches honor this app-level flag.
            cx.set_reduce_motion(self.settings.reduce_motion);
        }
        self.settings.save();
        cx.notify();
    }

    fn preference_toggle(
        &self,
        cx: &Context<Self>,
        icon: Glyph,
        name: &'static str,
        note: &'static str,
        field: fn(&mut Settings) -> &mut bool,
        enabled: bool,
    ) -> Div {
        let control = h_flex()
            .flex_none()
            .gap_3()
            .child(if enabled { "开" } else { "关" })
            .child(
                Switch::new(name)
                    .accessibility_label(name)
                    .checked(enabled)
                    .color(rgb(0x377fee))
                    .on_click(cx.listener(move |v, checked: &bool, _, cx| {
                        v.change_preference(cx, |s| *field(s) = *checked);
                    })),
            );
        item(icon, name, note, control)
    }

    fn settings_general(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let mut home = h_flex().gap_1().flex_wrap();
        for (i, (label, _)) in HOMES.iter().copied().enumerate() {
            home = home.child(
                Button::new(("home", i))
                    .label(label)
                    .when(i == s.home_index, |b| b.primary())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.change_preference(cx, |s| s.home_index = i)
                    })),
            );
        }
        let mut page = v_flex()
            .flex_none()
            .gap(px(6.))
            .child(item(
                Glyph::LayoutDashboard,
                "登录首页",
                "登录后自动打开",
                home,
            ))
            .child(self.preference_toggle(
                cx,
                Glyph::Eye,
                "显示离线设备",
                "关闭后隐藏已离线的设备",
                |s| &mut s.show_offline,
                s.show_offline,
            ))
            .child(self.preference_toggle(
                cx,
                Glyph::RefreshCw,
                "自动刷新设备",
                "浏览设备时每 10 秒同步列表、收藏和在线状态",
                |s| &mut s.auto_refresh,
                s.auto_refresh,
            ))
            .child(self.preference_toggle(
                cx,
                Glyph::Pause,
                "减少动态效果",
                "简化页面、菜单和控制中心的切换动画",
                |s| &mut s.reduce_motion,
                s.reduce_motion,
            ))
            .when(cfg!(windows), |page| {
                page.child(self.preference_toggle(
                    cx,
                    Glyph::LayoutDashboard,
                    "关闭时最小化到托盘",
                    "单击托盘图标恢复窗口，右键可锁定或退出",
                    |s| &mut s.close_to_tray,
                    s.close_to_tray,
                ))
            })
            .child(item(
                Glyph::Play,
                "画面自检",
                "用本机测试图检查缩放、切屏和断屏恢复",
                Button::new("video-check")
                    .label("开始自检")
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Err(reason) = media::open(cx) {
                            v.notice = reason;
                            cx.notify();
                        }
                    })),
            ));
        if let Some(session) = &self.session {
            page = page.child(item(
                Glyph::CircleUser,
                "当前账号",
                session.username.clone(),
                Button::new("logout")
                    .label("退出登录")
                    .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
            ));
        }
        page.child(item(
            Glyph::Info,
            "关于 LumaPier",
            format!("版本 {}", env!("CARGO_PKG_VERSION")),
            Button::new("project")
                .label("项目主页")
                .ghost()
                .on_click(|_, _, cx| cx.open_url("https://github.com/xjfyt/LumaPier")),
        ))
    }

    fn remember_login_setting(&self, cx: &Context<Self>) -> Div {
        let name = "保持登录";
        let enabled = self.settings.remember_login && account::CAN_REMEMBER;
        let note = if account::CAN_REMEMBER {
            "关闭程序后保留登录。安全锁定或退出账号后需重新登录。"
        } else {
            "当前系统暂不支持安全保存登录状态，仅本次运行有效。"
        };
        let control = h_flex()
            .flex_none()
            .gap_2()
            .child(if enabled { "开" } else { "关" })
            .child(
                Switch::new("remember-login")
                    .accessibility_label(name)
                    .checked(enabled)
                    .disabled(!account::CAN_REMEMBER || self.busy() || self.live.engaged())
                    .color(rgb(ui::BLUE))
                    .on_click(cx.listener(|v, checked: &bool, _, cx| {
                        if account::CAN_REMEMBER && !v.busy() && !v.live.engaged() {
                            v.change_preference(cx, |s| s.remember_login = *checked);
                            v.set_remember_login(*checked, cx);
                        }
                    })),
            );
        item(Glyph::CircleUser, name, note, control)
    }

    fn settings_security(&self, cx: &Context<Self>) -> Div {
        let mut page = v_flex()
            .gap(px(6.))
            .flex_none()
            .when_some(self.mac_access, |page, p| {
                page.child(self.permission_panel(p, cx))
            })
            .child(self.local_peer_setting(cx))
            .child(self.remember_login_setting(cx));
        if let Some(session) = &self.session {
            page = page.child(item(
                Glyph::Network,
                "登录设备管理",
                "查看本账号的登录设备，可单独退出其他会话",
                Button::new("sessions")
                    .label("管理设备")
                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
            ));
            page = page.child(item(
                Glyph::LayoutDashboard,
                "本机应用分享",
                "撤销所有设备通过快速启动打开本机应用的权限。",
                Button::new("revoke-shares")
                    .label("撤销授权")
                    .on_click(cx.listener(|v, _, _, cx| v.revoke_shares(cx))),
            ));
            page = page.child(item(
                Glyph::ArrowRight,
                "退出当前账号",
                format!("{} · 退出后本机将停止接收连接", session.username),
                Button::new("security-logout")
                    .label("退出登录")
                    .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
            ));
        } else {
            page = page.child(item(
                Glyph::CircleUser,
                "登录设备管理",
                "登录后可查看本账号的设备",
                Button::new("sign-in-security")
                    .primary()
                    .label("去登录")
                    .on_click(cx.listener(|v, _, w, cx| v.return_to_login(w, cx))),
            ));
        }
        page.child(self.preference_toggle(
            cx,
            Glyph::HardDrive,
            "记录最近打开的设备",
            "仅记录本人设备。关闭后停止新增，已有记录可在「最近打开」清空",
            |s| &mut s.remember_devices,
            self.settings.remember_devices,
        ))
    }

    fn settings_keyboard(&self, cx: &Context<Self>) -> Div {
        let s = &self.settings;
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl"
        };
        let mut content = v_flex()
            .flex_none()
            .gap(px(6.))
            .child(self.preference_toggle(
                cx,
                Glyph::SquareTerminal,
                "启用快捷键",
                "仅在 LumaPier 主窗口内切换页面，不拦截系统按键",
                |s| &mut s.shortcuts,
                s.shortcuts,
            ));
        for (index, (name, _, icon)) in BINDINGS.into_iter().enumerate() {
            let edit = s.editing == Some(index) && s.shortcuts;
            let key = format!("{modifier} + {}", s.keys[index]);
            content = content.child(item(
                icon,
                name,
                key,
                Button::new(("hotkey", index))
                    .label(if edit { "收起" } else { "修改" })
                    .disabled(!s.shortcuts)
                    .accessibility_label(format!("修改{name}快捷键"))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.settings.editing = (!edit).then_some(index);
                        cx.notify();
                    })),
            ));
            if edit {
                let mut options = h_flex().gap_1().flex_wrap();
                for key in 1..=9 {
                    let conflict = s
                        .keys
                        .iter()
                        .position(|k| *k == key)
                        .filter(|n| *n != index);
                    let mut label = format!("{modifier} + {key}");
                    if let Some(other) = conflict {
                        label.push_str(&format!(" · {}", BINDINGS[other].0));
                    }
                    options = options.child(
                        Button::new(("assign-key", key as usize))
                            .label(label)
                            .when(s.keys[index] == key, |b| b.primary())
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.change_preference(cx, |s| s.assign(index, key))
                            })),
                    );
                }
                content = content.child(
                    v_flex()
                        .gap_2()
                        .p_3()
                        .child(caption(
                            "选择新组合。选中已占用的组合时，两项快捷键会互换。",
                        ))
                        .child(options),
                );
            }
        }
        content.child(
            h_flex().justify_end().py_2().child(
                Button::new("reset-shortcuts")
                    .label("恢复默认快捷键")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.change_preference(cx, |s| {
                            s.shortcuts = true;
                            s.keys = DEFAULT_KEYS;
                            s.editing = None;
                        })
                    })),
            ),
        )
    }

    /// Only this editor is bound to the network page. Desktop.site is the
    /// committed value used by password login and every stage of SSO.
    pub(super) fn load_settings(window: &mut Window, cx: &mut Context<Self>) -> Settings {
        let mut settings = Settings::load();
        cx.set_reduce_motion(settings.reduce_motion);
        let draft = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://example.com")
                .default_value(settings.site_or_default())
        });
        cx.subscribe_in(&draft, window, |v, _, event: &InputEvent, w, cx| {
            if v.page != Page::Settings || v.settings.tab != Tab::Network || v.session.is_some() {
                return;
            }
            match event {
                InputEvent::Change => {
                    v.notice.clear();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => v.apply_site(false, w, cx),
                _ => {}
            }
        })
        .detach();
        settings.site_draft = Some(draft);
        settings
    }

    pub(super) fn open_security(&mut self, cx: &mut Context<Self>) {
        self.settings.select_tab(Tab::Security);
        self.go(Page::Settings, cx);
    }

    pub(super) fn open_network(&mut self, cx: &mut Context<Self>) {
        self.settings.select_tab(Tab::Network);
        self.go(Page::Settings, cx);
    }

    pub(super) fn return_to_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_some() {
            return;
        }
        if let Some(draft) = &self.settings.site_draft {
            let active = self.settings.site_or_default();
            draft.update(cx, |s, cx| s.set_value(active, window, cx));
        }
        self.go(Page::Login, cx);
    }

    fn can_edit_site(&self) -> bool {
        self.session.is_none() && (!self.busy() || self.waiting_browser)
    }

    fn apply_site(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_edit_site() {
            return;
        }
        let Some(draft) = self.settings.site_draft.clone() else {
            return;
        };
        let input = draft.read(cx).value();
        let value = if restore { None } else { Some(input.as_ref()) };
        let site = match self.settings.write_site(value, &site_preset()) {
            Ok(site) => site,
            Err(message) => {
                self.notice = message;
                cx.notify();
                return;
            }
        };
        if self.site.read(cx).value().as_ref() != site.as_str() {
            // Invalidate pending browser callbacks and clear all login fields
            // before the next login can use the newly selected origin.
            self.clear_saved_site(cx);
            self.clear_session(cx);
            self.site
                .update(cx, |s, cx| s.set_value(site.clone(), window, cx));
        }
        draft.update(cx, |s, cx| s.set_value(site, window, cx));
        self.go(Page::Login, cx);
        self.notice = if self.settings.warning.is_some() {
            "无法保存到本机，登录服务器仅在本次运行生效".into()
        } else if restore {
            "已恢复预设服务器".into()
        } else {
            "已保存登录服务器".into()
        };
        cx.notify();
    }

    fn check_site(&mut self, cx: &mut Context<Self>) {
        let raw = match (&self.session, &self.settings.site_draft) {
            (Some(session), _) => session.site.clone(),
            (_, Some(input)) => input.read(cx).value().to_string(),
            _ => return,
        };
        let site = match account::normalize_site(&raw) {
            Ok(site) => site,
            Err(reason) => {
                self.notice = reason;
                cx.notify();
                return;
            }
        };
        self.action(
            "正在检测登录服务",
            cx,
            move || {
                let start = std::time::Instant::now();
                // A 401 on a public discovery endpoint says nothing about
                // the lifetime of an authenticated desktop session.
                let providers = account::providers(&site).map_err(|reason| {
                    if reason == account::EXPIRED {
                        "服务器拒绝了登录服务检测".to_owned()
                    } else {
                        reason
                    }
                })?;
                Ok((start.elapsed().as_millis(), providers.len()))
            },
            |v, (elapsed, count), _| {
                v.notice = format!("登录服务可用 · {elapsed} 毫秒 · {count} 种浏览器登录方式");
            },
        );
    }

    fn settings_network(&self, cx: &Context<Self>) -> Div {
        let connected = self.session.is_some();
        let mut card = v_flex()
            .flex_none()
            .p_4()
            .gap_3()
            .bg(white())
            .border_1()
            .border_color(rgb(0xdfe6ef))
            .rounded(px(6.));
        let mut header = h_flex()
            .gap_3()
            .child(ui::glyph(Glyph::Globe, BLUE).size(px(20.)))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("登录服务器"))
            .child(div().flex_1());
        if let Some(session) = &self.session {
            header = header.child(caption("已连接").text_color(rgb(0x008b62)));
            card = card
                .child(header)
                .child(div().truncate().child(session.site.clone()))
                .child(
                    h_flex()
                        .gap_2()
                        .child(caption("更换服务器前，请先退出当前账号。").flex_1())
                        .child(
                            Button::new("switch-site")
                                .label("退出并更换")
                                .disabled(self.busy())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.logout(cx);
                                    v.open_network(cx);
                                })),
                        ),
                );
        } else if let Some(draft) = &self.settings.site_draft {
            let locked = !self.can_edit_site();
            let active = self.settings.site_or_default();
            let value = draft.read(cx).value();
            let changed = value.as_ref() != active.as_str();
            let preset = site_preset();
            let status = if changed {
                "未保存"
            } else if active.is_empty() {
                "待设置"
            } else if self.settings.site.is_some() {
                "自定义"
            } else {
                "应用预设"
            };
            header = header.child(
                caption(status)
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .bg(rgb(0xeff5ff))
                    .text_color(rgb(BLUE)),
            );
            let mut buttons = h_flex().gap_2().flex_wrap();
            if !preset.is_empty() && (self.settings.site.is_some() || changed) {
                buttons = buttons.child(
                    Button::new("restore-site")
                        .ghost()
                        .label("恢复预设")
                        .disabled(locked)
                        .on_click(cx.listener(|v, _, w, cx| v.apply_site(true, w, cx))),
                );
            }
            card = card
                .child(header)
                .child(Input::new(draft).cleanable(true).disabled(locked))
                .child(caption(
                    "仅填写可信的 HTTPS 根地址。保存后用于账号和浏览器登录。",
                ))
                .when(changed && !active.is_empty(), |d| {
                    d.child(caption(format!("当前使用  {active}")).truncate())
                })
                .when(self.challenge.is_some() || self.waiting_browser, |d| {
                    d.child(caption("切换服务器将取消当前的登录验证。").text_color(rgb(0xaa6411)))
                })
                .child(
                    buttons
                        .child(div().flex_1())
                        .child(
                            Button::new("cancel-site")
                                .label("返回登录")
                                .on_click(cx.listener(|v, _, w, cx| {
                                    v.return_to_login(w, cx);
                                })),
                        )
                        .child(
                            Button::new("save-site")
                                .primary()
                                .label("保存并返回")
                                .disabled(locked || !changed || value.trim().is_empty())
                                .on_click(cx.listener(|v, _, w, cx| v.apply_site(false, w, cx))),
                        ),
                );
        }
        v_flex().flex_none().gap(px(8.)).child(card).child(item(
            Glyph::Network,
            "连接检测",
            if connected {
                "仅检测登录服务，不会连接远程设备"
            } else {
                "测试输入的地址，不会保存或发送账号信息"
            },
            Button::new("test-connection")
                .label("开始检测")
                .disabled(self.busy())
                .on_click(cx.listener(|v, _, _, cx| v.check_site(cx))),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_KEYS, Page, Settings, config_dir, read_config, write_config};
    use gpui_kit::{KeyDownEvent, Keystroke, Modifiers};
    use serde_json::{Value, json};
    use std::{fs, io, path::PathBuf};

    fn isolated_file() -> PathBuf {
        std::env::temp_dir().join(format!("lumapier-settings-{}.json", uuid::Uuid::new_v4()))
    }

    #[test]
    fn defaults_do_not_read_the_installed_app() {
        assert!(config_dir().is_none());
        let s = Settings::load();
        assert!(s.storage.is_none());
        assert!(s.show_offline && s.auto_refresh);
        assert!(s.remember_devices && s.close_to_tray);
        assert!(s.allow_account);
        assert_eq!(s.remember_login, crate::account::CAN_REMEMBER);
        assert!(!s.reduce_motion);
        assert!(s.home() == Page::Directory);
    }

    #[test]
    fn access_preferences_migrate_without_losing_explicit_opt_out() {
        let path = isolated_file();
        write_config(&path, &json!({"version": 1, "reduce_motion": true})).unwrap();
        let mut upgraded = Settings::load_path(Some(path.clone()));
        assert!(upgraded.allow_account && upgraded.reduce_motion);
        assert_eq!(upgraded.remember_login, crate::account::CAN_REMEMBER);
        upgraded.allow_account = false;
        upgraded.remember_login = false;
        upgraded.save();
        let mut reloaded = Settings::load_path(Some(path.clone()));
        assert!(!reloaded.allow_account && !reloaded.remember_login);
        reloaded
            .write_site(Some("https://qa.example.org"), "https://example.org")
            .unwrap();
        let from_disk = Settings::load_path(Some(path.clone()));
        assert!(!from_disk.allow_account && !from_disk.remember_login);
        write_config(
            &path,
            &json!({"version": 1, "allow_account": null, "remember_login":"yes"}),
        )
        .unwrap();
        let malformed = Settings::load_path(Some(path.clone()));
        assert!(!malformed.allow_account && !malformed.remember_login);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn saved_settings_survive_replace_and_keep_only_explicit_preferences() {
        let path = isolated_file();
        let mut s = Settings::load_path(Some(path.clone()));
        s.site = Some("https://example.org".into());
        s.home_index = 2;
        s.show_offline = false;
        s.remember_devices = false;
        s.close_to_tray = false;
        s.reduce_motion = true;
        s.assign(2, 8);
        s.save();
        assert!(s.warning.is_none());
        s.auto_refresh = false;
        s.save();
        let saved = read_config(&path).unwrap();
        assert_eq!(saved.as_object().unwrap().len(), 12);
        assert!(saved.get("allow").is_none());
        let snapshot = Settings::load_path(Some(path.clone()));
        fs::remove_file(path).unwrap();
        assert!(!snapshot.remember_devices && !snapshot.close_to_tray);
        assert!(snapshot.home() == Page::Assist);
        assert!(snapshot.reduce_motion && !snapshot.show_offline && !snapshot.auto_refresh);
        assert_eq!(snapshot.site_or_default(), "https://example.org");
        assert_eq!(snapshot.keys, [1, 2, 8, 4]);
    }

    #[test]
    fn invalid_sites_and_duplicate_bindings_fail_closed() {
        let path = isolated_file();
        write_config(
            &path,
            &json!({
                "version":1, "home":9999,"keys":[1,1,3,4],
                "site":"https://example.org/unsafe/path"
            }),
        )
        .unwrap();
        let s = Settings::load_path(Some(path.clone()));
        fs::remove_file(path).unwrap();
        assert!(s.site.is_none());
        assert_eq!(s.keys, DEFAULT_KEYS);
        assert!(s.home() == Page::Directory);
    }

    #[test]
    fn an_unknown_version_is_not_overwritten_on_save() {
        let path = isolated_file();
        let data = json!({"version":2,"shortcuts":false});
        write_config(&path, &data).unwrap();
        let mut s = Settings::load_path(Some(path.clone()));
        assert!(s.warning.is_some() && s.shortcuts);
        assert!(!s.allow_account && !s.remember_login);
        s.save();
        assert_eq!(
            read_config(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
            data
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_edit_does_not_replace_the_active_server() {
        let path = isolated_file();
        let mut s = Settings::load_path(Some(path.clone()));
        let preset = "https://example.org";
        let custom = "https://work.example.org:8443";
        assert_eq!(
            s.write_site(Some(" HTTPS://Work.Example.org:8443/ "), preset)
                .unwrap(),
            custom
        );
        for raw in [
            "",
            "http://example.org",
            "https://example.org/login",
            "https://u:p@host",
            "https://example.org?api=test",
            "https://example.org#fragment",
        ] {
            assert!(s.write_site(Some(raw), preset).is_err());
            assert_eq!(s.site_or_default(), custom);
        }
        assert!(s.write_site(None, "").is_err());
        assert_eq!(
            Settings::load_path(Some(path.clone())).site_or_default(),
            custom
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn restoring_the_build_preset_removes_the_override_and_preserves_preferences() {
        let path = isolated_file();
        let mut s = Settings::load_path(Some(path.clone()));
        let preset = "https://example.org";
        s.show_offline = false;
        s.write_site(Some("https://work.example.org"), preset)
            .unwrap();
        assert_eq!(s.write_site(None, preset).unwrap(), preset);
        let restored = Settings::load_path(Some(path.clone()));
        assert!(restored.site.is_none());
        assert!(!restored.show_offline);
        s.write_site(Some("https://EXAMPLE.ORG:443/"), preset)
            .unwrap();
        assert!(read_config(&path).unwrap()["site"].is_null());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn network_draft_is_inert_until_saved_and_resets_pending_browser_login() {
        use super::{Desktop, account};
        use gpui_kit::{AppContext, HeadlessAppContext, px, size};
        use std::sync::Arc;
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        let window = cx
            .open_window(size(px(820.), px(600.)), |w, cx| {
                cx.new(|cx| Desktop::new(w, cx))
            })
            .unwrap();
        window
            .update(&mut cx, |v, w, cx| {
                v.open_network(cx);
                let draft = v.settings.site_draft.clone().unwrap();
                draft.update(cx, |editor, cx| {
                    editor.set_value("https://Other.example.org/", w, cx)
                });
                assert_eq!(v.site.read(cx).value().as_ref(), "https://example.org");
                v.session = Some(account::fixture_session());
                v.apply_site(false, w, cx);
                assert!(v.session.is_some() && v.settings.site.is_none());
                v.session = None;
                v.password
                    .update(cx, |field, cx| field.set_value("fixture", w, cx));
                v.code
                    .update(cx, |field, cx| field.set_value("123456", w, cx));
                v.waiting_browser = true;
                v.providers = vec!["mock".into()];
                let old = v.requests.start("浏览器授权").unwrap();
                v.apply_site(false, w, cx);
                assert!(!v.requests.finish(old));
                assert!(!v.waiting_browser && v.providers.is_empty());
                assert!(v.page == Page::Login);
                assert_eq!(
                    v.site.read(cx).value().as_ref(),
                    "https://other.example.org"
                );
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(&mut cx, |v, w, cx| {
                assert!(v.password.read(cx).value().is_empty());
                assert!(v.code.read(cx).value().is_empty());
                v.open_network(cx);
                v.apply_site(true, w, cx);
                assert_eq!(v.site.read(cx).value().as_ref(), "https://example.org");
                assert!(v.settings.site.is_none());
            })
            .unwrap();
    }

    #[test]
    fn remapping_swaps_conflicts_and_respects_input_composition() {
        let mut s = Settings::default();
        let mut event = KeyDownEvent {
            keystroke: Keystroke::parse("1").unwrap(),
            is_held: false,
            prefer_character_input: false,
        };
        assert!(s.handle_key(&event).is_none());
        event.keystroke.modifiers = Modifiers::secondary_key();
        assert!(s.handle_key(&event) == Some(Page::Directory));
        s.assign(1, 1);
        assert_eq!(s.keys, [2, 1, 3, 4]);
        assert!(s.handle_key(&event) == Some(Page::Favorites));
        event.is_held = true;
        assert!(s.handle_key(&event).is_none());
        event.is_held = false;
        event.prefer_character_input = true;
        assert!(s.handle_key(&event).is_none());
        event.prefer_character_input = false;
        event.keystroke.modifiers.shift = true;
        assert!(s.handle_key(&event).is_none());
        event.keystroke.modifiers.shift = false;
        s.shortcuts = false;
        assert!(s.handle_key(&event).is_none());
    }
}
