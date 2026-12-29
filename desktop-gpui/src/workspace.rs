use super::*;
use crate::{
    detail::{banner_action, device_badge, device_toolbar, shortcut_columns, shortcut_tile},
    ui::{
        BLUE, INK, MUTED, WASH, device_name, glyph, hint, panel, platform_badge, platform_icon,
        status,
    },
};
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit_assets::IconName as Extra;

mod assist;

const LOCAL_TARGET: &str = "这是本机的设备 ID，请选择其他设备";

fn login_time(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp(timestamp, 0)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "时间未知".into())
}

fn pinned(directory: &Directory, show_offline: bool) -> impl Iterator<Item = &Device> {
    directory
        .devices
        .iter()
        .filter(move |d| directory.star(d) && (show_offline || d.online != Some(false)))
}

impl Desktop {
    pub(super) fn select_device(&mut self, id: String, cx: &mut Context<Self>) {
        self.details.reset();
        if self.is_local_id(&id, cx) {
            self.directory.selected = None;
            self.go(Page::Local, cx);
            return;
        }
        self.directory.selected = Some(id);
        self.go(Page::Device, cx);
    }

    pub(super) fn load_sessions(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.revoking = None;
        self.sessions.clear();
        self.session_note.clear();
        self.action(
            "正在核对登录设备",
            cx,
            move || session.login_devices(),
            |v, devices, _| {
                v.sessions = devices;
                v.session_note = if v.sessions.len() >= 100 {
                    "仅显示最近 100 条登录记录".into()
                } else {
                    "已同步".into()
                };
            },
        );
    }

    fn dismiss_login(&mut self, id: i32, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy() || self.page != Page::Sessions || self.revoking != Some(id) {
            return;
        }
        let Some(entry) = self
            .sessions
            .iter()
            .find(|e| !e.current && e.session_id == id)
            .cloned()
        else {
            return;
        };
        self.revoking = None;
        self.action(
            "正在退出该设备的登录",
            cx,
            move || session.revoke_login(&entry),
            move |v, _, _| {
                v.sessions.retain(|s| s.session_id != id);
                v.session_note = "已退出该次登录".into();
            },
        );
    }

    pub(super) fn local_heading(&self, cx: &Context<Self>) -> Div {
        let menu = Popover::new("local-more")
            .anchor(Anchor::TopRight)
            .p(px(4.))
            .offset(px(6.))
            .rounded(px(8.))
            .trigger(
                Button::new("local-menu")
                    .ghost()
                    .icon(Glyph::EllipsisVertical)
                    .accessibility_label("本机菜单"),
            )
            .child(
                v_flex()
                    .w(px(192.))
                    .child(
                        hint(format!(
                            "{}  ·  ID {}",
                            account::local_platform(),
                            self.local_device_id().unwrap_or("等待分配")
                        ))
                        .truncate()
                        .p_2(),
                    )
                    .child(chrome::divider())
                    .child(
                        chrome::action(
                            "local-displays",
                            "显示器布局",
                            component::Icon::default().data(chrome::TWO_SCREENS),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.go(Page::Displays, cx))),
                    )
                    .child(
                        chrome::action(
                            "local-access",
                            "安全设置",
                            chrome::extra_icon(Extra::LockKeyhole),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.open_security(cx))),
                    ),
            );
        let state = if self.live.ready {
            "在线"
        } else {
            self.local_status()
        };
        h_flex()
            .w_full()
            .min_w_0()
            .h(px(36.))
            .gap(px(12.))
            .child(device_badge(state, self.live.ready))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(20.))
                    .text_color(rgb(INK))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.local_name.clone()),
            )
            .child(menu)
            .child(div().flex_1())
            .when(self.live.ready, |row| {
                row.child(self.access_button("local-policy", cx))
            })
    }

    pub(super) fn local_page(&self, cx: &Context<Self>) -> Div {
        if self.session.is_none() {
            return panel().child(hint("请先登录"));
        }
        let copy_id = banner_action("local-copy-id", "复制本机 ID", Glyph::Copy, cx)
            .disabled(self.local_device_id().is_none())
            .tooltip(
                self.local_device_id()
                    .unwrap_or("正在获取本机 ID")
                    .to_owned(),
            )
            .on_click(cx.listener(|v, _, _, cx| v.copy_local_id(cx)));
        let toolbar = device_toolbar([
            Button::new("local-devices")
                .ghost()
                .icon(Glyph::LayoutDashboard)
                .label("全部设备")
                .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
            Button::new("local-recent")
                .ghost()
                .icon(chrome::extra_icon(Extra::Clock))
                .label("最近打开")
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Recent, cx))),
            Button::new("local-layout")
                .ghost()
                .icon(component::Icon::default().data(chrome::TWO_SCREENS))
                .label("显示器布局")
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Displays, cx))),
            Button::new("local-settings")
                .ghost()
                .icon(Glyph::Settings)
                .label("本机设置")
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
        ]);
        v_flex()
            .children(self.permission_shortcut(cx))
            .child(self.device_hero(false, copy_id, toolbar))
            .when(!self.live.status.is_empty() && !self.live.ready, |page| {
                page.child(
                    hint(self.live.status.clone())
                        .mt_3()
                        .text_color(rgb(0x86610d)),
                )
            })
            .child(self.favorite_launchers(cx).mt_6())
    }

    // Keep shortcuts in sync with the current account's directory. Opening
    // one leads to the device detail page.
    fn favorite_launchers(&self, cx: &Context<Self>) -> Div {
        let mut stars = pinned(&self.directory, self.settings.show_offline)
            .filter(|d| !self.is_local_id(&d.id, cx))
            .peekable();
        let empty = stars.peek().is_none();
        let header = h_flex()
            .h(px(28.))
            .justify_between()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK))
                    .child("收藏设备"),
            )
            .child(
                Button::new("local-favorites")
                    .ghost()
                    .compact()
                    .h_full()
                    .label("全部收藏")
                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Favorites, cx))),
            );
        let mut body = div()
            .grid()
            .w_full()
            .grid_cols(shortcut_columns(self.details.content_width, empty))
            .gap(px(8.));
        for (i, d) in stars.take(4).enumerate() {
            let id = d.id.clone();
            let row = d.row_id;
            let name = device_name(d);
            let (availability, color) = status(d);
            let label = format!("{name} · {} · {availability}", d.id);
            body = body.child(shortcut_tile(
                Button::new(("open-shortcut", i))
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .px_2()
                            .items_center()
                            .gap_1()
                            .child(
                                platform_badge(&d.platform, d.online == Some(false), 36.)
                                    .relative()
                                    .child(
                                        div()
                                            .absolute()
                                            .right(px(-2.))
                                            .bottom(px(-2.))
                                            .size(px(11.))
                                            .rounded_full()
                                            .border_2()
                                            .border_color(white())
                                            .bg(rgb(color)),
                                    ),
                            )
                            .child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(INK))
                                    .child(name),
                            )
                            .child(hint(availability)),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.directory
                            .devices
                            .iter()
                            .any(|device| device.id == id && device.row_id == row)
                        {
                            v.select_device(id.clone(), cx);
                        } else {
                            v.notice = "设备记录已变更，请重新选择".into();
                            cx.notify();
                        }
                    })),
                true,
                false,
            ));
        }
        let new_device = self.directory.devices.is_empty();
        let label = if new_device {
            "添加设备"
        } else {
            "添加收藏"
        };
        let add = Button::new("add-device").accessibility_label(label).child(
            v_flex()
                .items_center()
                .gap_2()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(INK))
                .child(
                    h_flex()
                        .justify_center()
                        .size(px(44.))
                        .rounded_full()
                        .bg(rgb(WASH))
                        .text_color(rgb(MUTED))
                        .group_hover("shortcut-add", |ring| {
                            ring.bg(rgb(0xeaf1ff)).text_color(rgb(BLUE))
                        })
                        .child(component::Icon::new(Glyph::Plus).size(px(22.))),
                )
                .child(label),
        );
        let add = if new_device {
            add.tooltip("如何添加设备")
                .on_click(cx.listener(|v, _, window, cx| v.add_device_guide(window, cx)))
        } else {
            add.tooltip("添加收藏").on_click(cx.listener(|v, _, w, cx| {
                v.show_all_devices(w, cx);
                v.notice = "选中一台电脑，点「收藏设备」即可".into();
            }))
        };
        v_flex()
            .w_full()
            .flex_none()
            .gap(px(12.))
            .child(header)
            .child(body.child(shortcut_tile(add, true, true)))
    }

    pub(super) fn sessions_actions(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .gap_2()
            .child(hint(self.session_note.clone()))
            .child(
                Button::new("session-refresh")
                    .ghost()
                    .icon(Glyph::RefreshCw)
                    .accessibility_label("刷新登录设备")
                    .tooltip("刷新登录设备")
                    .disabled(self.busy())
                    .on_click(cx.listener(|v, _, _, cx| v.load_sessions(cx))),
            )
    }

    pub(super) fn sessions_page(&self, cx: &Context<Self>) -> Div {
        let mut view = v_flex().gap_3().child(
            h_flex()
                .gap_2()
                .px_4()
                .py_3()
                .bg(rgb(0xecf4ff))
                .rounded_md()
                .child(glyph(Glyph::Info, BLUE))
                .child(
                    hint("每条记录代表一次登录。退出后，该次登录的远程连接将断开。")
                        .flex_1()
                        .min_w_0(),
                ),
        );
        if self.sessions.is_empty() && !self.busy() {
            view = view.child(
                panel()
                    .gap_3()
                    .child(hint("暂无可用的登录记录，请确认服务器支持登录设备管理。"))
                    .child(
                        h_flex().child(
                            Button::new("retry-sessions")
                                .label("重新加载")
                                .on_click(cx.listener(|v, _, _, cx| v.load_sessions(cx))),
                        ),
                    ),
            );
        }
        for (i, d) in self.sessions.iter().enumerate() {
            let id = d.session_id;
            let pending = self.revoking == Some(id);
            let mut row = h_flex()
                .gap_3()
                .child(platform_icon(&d.platform, false))
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(d.name.clone()),
                        )
                        .child(
                            hint(format!(
                                "{}  ·  {} 登录",
                                d.platform,
                                login_time(d.created_at)
                            ))
                            .truncate(),
                        )
                        .child(hint(format!("有效期至 {}", login_time(d.expires_at))).truncate()),
                );
            if d.current {
                row = row.child(
                    hint("当前登录")
                        .text_color(rgb(BLUE))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(rgb(0xe7f1ff)),
                );
            } else if pending {
                row = row
                    .child(
                        Button::new(("cancel-revoke", i))
                            .ghost()
                            .label("取消")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.revoking = None;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new(("revoke-now", i))
                            .danger()
                            .label("确认退出")
                            .disabled(self.busy())
                            .on_click(cx.listener(move |v, _, _, cx| v.dismiss_login(id, cx))),
                    );
            } else {
                row = row.child(
                    Button::new(("revoke", i))
                        .label("退出该次登录")
                        .disabled(self.busy())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.revoking = Some(id);
                            cx.notify()
                        })),
                );
            }
            view = view.child(
                panel()
                    .p_4()
                    .gap_2()
                    .flex_none()
                    .child(row)
                    .when(pending, |s| {
                        s.child(
                            hint("确认后将断开这次登录的连接。再次使用时需重新登录。")
                                .text_color(rgb(0x994022)),
                        )
                    }),
            );
        }
        view
    }

    pub(super) fn launch(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.busy() || self.session.is_none() {
            return;
        }
        let (id, name) = match self.page {
            Page::Assist => match self.assist_target(cx) {
                Ok(id) => {
                    let name = format!("远程协助 · {}", assist::grouped(&id));
                    (id, name)
                }
                Err(reason) => {
                    self.notice = reason.into();
                    cx.notify();
                    return;
                }
            },
            Page::Device => match self.directory.selected() {
                Some(d) if d.can_host() && d.online == Some(true) && d.row_id.is_some() => {
                    (d.id.clone(), device_name(d))
                }
                _ => {
                    self.notice = "设备不可用，请刷新后再试".into();
                    cx.notify();
                    return;
                }
            },
            _ => return,
        };
        if self.is_local_id(&id, cx) {
            self.notice = LOCAL_TARGET.into();
            cx.notify();
            return;
        }
        self.call_live(id, name, target == Target::Watch, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Directory, Page, Target, account::fixture};

    #[test]
    fn selection_and_assistance_exclude_the_server_assigned_local_id() {
        use super::{Desktop, LOCAL_TARGET, account};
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
                v.session = Some(account::fixture_session());
                let here = fixture("1234512345", "同名电脑", "Windows", Some(true));
                let mut other = fixture("6789067890", "同名电脑", "Windows", Some(true));
                other.row_id = Some(2);
                v.local_peer = Some(here.clone());
                v.directory.replace(vec![other]);
                v.select_device(here.id.clone(), cx);
                assert!(v.page == Page::Local && v.directory.selected.is_none());
                v.go(Page::Assist, cx);
                v.assist_guide = true;
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("x-1234567890".into()));
                v.paste_assist_id(w, cx);
                assert!(v.remote.read(cx).value().is_empty());
                assert!(v.notice.contains("剪贴板"));
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("738-908-4567".into()));
                v.paste_assist_id(w, cx);
                assert_eq!(v.remote.read(cx).value().as_str(), "738 908 4567");
                assert!(v.notice.is_empty() && !v.live.engaged());
                v.remote
                    .update(cx, |input, cx| input.replace_all(" 1234512345 ", w, cx));
                v.paste_assist_id(w, cx);
            })
            .unwrap();
        cx.run_until_parked();
        window
            .update(&mut cx, |v, w, cx| {
                assert_eq!(v.remote.read(cx).value().as_str(), "123 451 2345");
                for mode in [Target::Web, Target::Watch] {
                    v.notice.clear();
                    v.launch(mode, cx);
                    assert!(v.page == Page::Assist);
                    assert_eq!(v.notice, LOCAL_TARGET);
                }
                v.live.ready = true;
                for input in ["0123456789", "123 456 789", "123 456 78901"] {
                    v.remote
                        .update(cx, |field, cx| field.set_value(input, w, cx));
                    v.launch(Target::Web, cx);
                    assert!(v.notice.contains("设备 ID"));
                }
                let other = v.directory.devices[0].clone();
                v.remote
                    .update(cx, |input, cx| input.set_value("678-906-7890", w, cx));
                assert_eq!(v.assist_target(cx).as_deref(), Ok(other.id.as_str()));
                v.directory.devices[0].online = Some(false);
                v.launch(Target::Watch, cx);
                assert!(v.notice.contains("离线"));
                v.directory.devices[0].online = Some(true);
                v.select_device(other.id.clone(), cx);
                assert!(v.page == Page::Device);
                assert!(!v.assist_guide);
                // Registration can complete before the directory refresh.
                v.local_peer = None;
                v.live.id = other.id;
                v.launch(Target::Web, cx);
                assert_eq!(v.notice, LOCAL_TARGET);
                assert!(!v.live.allow);
            })
            .unwrap();
    }

    #[test]
    fn shortcuts_follow_current_favorites_and_visibility_without_caching_devices() {
        let mut directory = Directory::default();
        let mut offline = fixture("offline", "同名电脑", "Windows", Some(false));
        offline.favorite = Some(true);
        let other = fixture("not-favorite", "同名电脑", "Windows", Some(true));
        let online = fixture("online", "同名电脑", "Windows", Some(true));
        directory.replace(vec![other, offline, online]);
        directory.local_stars.insert("online".into());
        let ids = |dir: &Directory, show_offline| {
            super::pinned(dir, show_offline)
                .map(|d| d.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&directory, true), ["online", "offline"]);
        assert_eq!(ids(&directory, false), ["online"]);
        directory.replace(vec![]);
        assert!(ids(&directory, true).is_empty());
    }
}
