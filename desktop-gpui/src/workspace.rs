use super::*;
use crate::detail::{device_badge, device_toolbar};
use crate::ui::{
    BLUE, LINE, device_name, glyph, hint, panel, platform_badge, platform_icon, status, title,
};
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    h_flex,
    input::Input,
    popover::Popover,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit_assets::IconName as Extra;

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

    pub(super) fn local_page(&self, cx: &Context<Self>) -> Div {
        let Some(session) = self.session.as_ref() else {
            return panel().child(hint("请先登录"));
        };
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
                        h_flex()
                            .p_2()
                            .gap_2()
                            .child(platform_icon(account::local_platform(), false))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .flex_1()
                                    .child(div().truncate().child(session.username.clone()))
                                    .child(hint(format!(
                                        "{} · {}",
                                        account::local_platform(),
                                        self.local_status()
                                    ))),
                            ),
                    )
                    .child(chrome::divider())
                    .child(
                        chrome::action(
                            "local-displays",
                            "无线副屏",
                            component::Icon::default().data(chrome::TWO_SCREENS),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.go(Page::Displays, cx))),
                    )
                    .child(
                        chrome::action(
                            "local-signout",
                            "退出登录",
                            chrome::extra_icon(Extra::LogOut),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
                    ),
            );
        let title_row = h_flex()
            .h(px(36.))
            .gap_2()
            .child(device_badge(self.local_status(), self.live.ready))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(24.))
                    .text_color(rgb(0x141b24))
                    .font_weight(FontWeight::BOLD)
                    .child(self.local_name.clone()),
            )
            .child(menu);
        let os = account::local_platform();
        let status = format!(
            "{os}  ·  本机 ID  {}",
            self.local_device_id().unwrap_or("等待分配")
        );
        let identity = h_flex()
            .w_full()
            .px_6()
            .gap_3()
            .text_color(white())
            .child(platform_badge(os, false, 36.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(session.username.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(0xe9f3ff))
                            .truncate()
                            .child(status),
                    ),
            )
            .child(
                Button::new("local-sessions")
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(rgba(0x08142084).into())
                            .foreground(white())
                            .hover(rgba(0x081420bd).into())
                            .active(rgba(0x081420e0).into()),
                    )
                    .h(px(36.))
                    .icon(Glyph::CircleUser)
                    .label("登录设备")
                    .disabled(self.busy())
                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
            );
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
            self.copy_local_button("copy-local", cx),
            Button::new("local-settings")
                .ghost()
                .icon(Glyph::Settings)
                .label("本机设置")
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
        ]);
        v_flex()
            .child(title_row.mb(px(20.)))
            .child(self.device_hero(false, identity, toolbar))
            .when(!self.live.status.is_empty() && !self.live.ready, |page| {
                page.child(
                    hint(self.live.status.clone())
                        .mt_3()
                        .text_color(rgb(0x86610d)),
                )
            })
            .child(self.local_peer_setting(cx).mt_3())
            .child(self.favorite_launchers(cx).mt_4())
    }

    // Keep shortcuts in sync with the current account's directory. Opening
    // one leads to the device detail page.
    fn favorite_launchers(&self, cx: &Context<Self>) -> Div {
        let mut header = h_flex().h(px(22.)).child("快速启动").child(div().flex_1());
        let mut body = h_flex()
            .min_h(px(170.))
            .p_3()
            .gap_2()
            .flex_wrap()
            .border_1()
            .border_dashed()
            .border_color(rgb(LINE))
            .rounded(px(5.));
        let mut stars = pinned(&self.directory, self.settings.show_offline)
            .filter(|d| !self.is_local_id(&d.id, cx))
            .peekable();
        let empty = stars.peek().is_none();
        if empty {
            body = body.justify_center();
        } else {
            header = header.h(px(32.)).child(
                Button::new("local-favorites")
                    .ghost()
                    .compact()
                    .label("全部收藏")
                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Favorites, cx))),
            );
        }
        for (i, d) in stars.take(4).enumerate() {
            let id = d.id.clone();
            let row = d.row_id;
            let name = device_name(d);
            let (availability, color) = status(d);
            let label = format!("{name} · {} · {availability}", d.id);
            body = body.child(
                Button::new(("open-shortcut", i))
                    .ghost()
                    .h(px(100.))
                    .w(px(86.))
                    .px_0()
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(
                        v_flex()
                            .w(px(84.))
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .size(px(48.))
                                    .rounded_full()
                                    .justify_center()
                                    .relative()
                                    .bg(rgb(if d.online == Some(false) {
                                        0xe9edf0
                                    } else {
                                        0xe7efff
                                    }))
                                    .child(platform_icon(&d.platform, d.online == Some(false)))
                                    .child(
                                        div()
                                            .absolute()
                                            .right(px(2.))
                                            .bottom(px(2.))
                                            .size(px(11.))
                                            .rounded_full()
                                            .border_2()
                                            .border_color(white())
                                            .bg(rgb(color)),
                                    ),
                            )
                            .child(div().max_w_full().truncate().child(name)),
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
            );
        }
        let add = Button::new("add-device")
            .ghost()
            .w(px(86.))
            .px_0()
            .h(px(100.))
            .accessibility_label("添加设备")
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
            );
        if self.directory.devices.is_empty() {
            body = body.child(
                add.tooltip("如何添加设备")
                    .on_click(cx.listener(|v, _, window, cx| v.add_device_guide(window, cx))),
            );
        } else {
            body = body.child(
                add.tooltip("选择设备并收藏到快速启动")
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.show_all_devices(w, cx);
                        v.notice = "打开设备详情并点击「收藏设备」，即可添加到快速启动".into();
                    })),
            );
        }
        v_flex().gap(px(6.)).child(header).child(body)
    }

    pub(super) fn sessions_page(&self, cx: &Context<Self>) -> Div {
        let mut view = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(title("登录设备").text_size(px(24.)))
                    .child(div().flex_1())
                    .child(hint(self.session_note.clone()))
                    .child(
                        Button::new("session-refresh")
                            .ghost()
                            .icon(Glyph::RefreshCw)
                            .accessibility_label("刷新登录设备")
                            .tooltip("刷新登录设备")
                            .disabled(self.busy())
                            .on_click(cx.listener(|v, _, _, cx| v.load_sessions(cx))),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .bg(rgb(0xecf4ff))
                    .rounded_md()
                    .child(glyph(Glyph::Info, BLUE))
                    .child(
                        hint("每条记录代表一次登录。退出该次登录后，对应的桌面连接也会断开。")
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
                            .primary()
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
                    .rounded_md()
                    .flex_none()
                    .child(row)
                    .when(pending, |s| {
                        s.child(
                            hint("退出这次登录后，如需再次使用，请在该设备重新登录。")
                                .text_color(rgb(0x994022)),
                        )
                    }),
            );
        }
        view
    }

    fn identity_card(&self, cx: &Context<Self>) -> Div {
        let id = self.local_device_id().unwrap_or("等待分配");
        let connected = self.live.ready;
        let color = if connected { 0x087e60 } else { 0x86610d };
        let row = h_flex()
            .gap_3()
            .child(hint("本机 ID").flex_none())
            .child(
                div()
                    .flex_none()
                    .text_size(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(id.to_owned()),
            )
            .child(self.copy_local_button("assist-copy-id", cx))
            .child(div().flex_1())
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(div().flex_none().size(px(7.)).rounded_full().bg(rgb(color)))
                    .child(hint(self.local_status()).text_color(rgb(color))),
            );
        panel()
            .p_4()
            .rounded_md()
            .gap_2()
            .child(row)
            .when(!connected && !self.live.status.is_empty(), |card| {
                card.child(hint(self.live.status.clone()).text_color(rgb(color)))
            })
            .when(cfg!(target_os = "macos"), |card| {
                card.child(hint(
                    "Mac 接收协助需允许屏幕录制，远程操作还需开启辅助功能权限。",
                ))
            })
            .child(hint(if cfg!(any(windows, target_os = "macos")) {
                "仅向可信的人提供 ID。收到协助请求时，请核对对方身份及操作权限。"
            } else {
                "此设备暂时只能发起连接。"
            }))
    }

    pub(super) fn assist_page(&self, cx: &Context<Self>) -> Div {
        let input = Input::new(&self.remote)
            .prefix(glyph(Glyph::Network, BLUE))
            .disabled(self.busy())
            .cleanable(true);
        let actions = h_flex()
            .gap_2()
            .justify_end()
            .child(
                Button::new("assist-watch")
                    .icon(Glyph::Eye)
                    .label("观看模式")
                    .tooltip("只查看对方的画面")
                    .disabled(self.busy())
                    .on_click(cx.listener(|v, _, _, cx| v.launch(Target::Watch, cx))),
            )
            .child(
                Button::new("assist-start")
                    .primary()
                    .icon(Glyph::ArrowRight)
                    .label("发起协助")
                    .disabled(self.busy())
                    .on_click(cx.listener(|v, _, _, cx| v.launch(Target::Web, cx))),
            );
        v_flex()
            .gap_4()
            .child(title("开始协助").text_size(px(24.)))
            .child(self.identity_card(cx))
            .child(
                panel()
                    .rounded_md()
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("连接其他设备"),
                    )
                    .child(input)
                    .child(hint("输入同一站点的 10 位设备 ID，无需输入密码。"))
                    .child(actions),
            )
            .child(self.local_peer_setting(cx))
            .child(
                v_flex().gap_2().child("从我的设备选择").child(
                    device_toolbar([
                        Button::new("assist-devices")
                            .ghost()
                            .icon(Glyph::LayoutDashboard)
                            .label("全部设备")
                            .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
                        Button::new("assist-stars")
                            .ghost()
                            .icon(Glyph::Star)
                            .label("收藏设备")
                            .on_click(cx.listener(|v, _, _, cx| v.go(Page::Favorites, cx))),
                    ])
                    .border_t_1()
                    .rounded_md(),
                ),
            )
    }

    pub(super) fn launch(&mut self, target: Target, cx: &mut Context<Self>) {
        if self.busy() || self.session.is_none() {
            return;
        }
        let (id, name) = match self.page {
            Page::Assist => {
                let value = self.remote.read(cx).value();
                let id = value.trim();
                if !account::valid_id(id) {
                    self.notice = "请输入对方的 10 位数字设备 ID".into();
                    cx.notify();
                    return;
                }
                (id.to_owned(), format!("远程协助 · {id}"))
            }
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
        if self
            .directory
            .devices
            .iter()
            .any(|d| d.id == id && !d.can_host())
        {
            self.notice = "该设备目前只能发起连接，无法接受协助".into();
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
                v.directory.replace(vec![other.clone()]);
                v.select_device(here.id.clone(), cx);
                assert!(v.page == Page::Local && v.directory.selected.is_none());
                v.go(Page::Assist, cx);
                v.remote
                    .update(cx, |input, cx| input.set_value(" 1234512345 ", w, cx));
                for mode in [Target::Web, Target::Watch] {
                    v.notice.clear();
                    v.launch(mode, cx);
                    assert!(v.page == Page::Assist);
                    assert_eq!(v.notice, LOCAL_TARGET);
                }
                v.remote
                    .update(cx, |input, cx| input.set_value("0123456789", w, cx));
                v.launch(Target::Web, cx);
                assert!(v.notice.contains("10 位数字"));
                v.select_device(other.id.clone(), cx);
                assert!(v.page == Page::Device);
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
