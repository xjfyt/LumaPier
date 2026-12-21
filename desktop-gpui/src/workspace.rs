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

pub(super) struct Confirmation {
    pub origin: Page,
    id: String,
    name: String,
    row: Option<i32>,
    target: Target,
}

impl Confirmation {
    fn valid(&self, directory: &Directory) -> bool {
        match self.origin {
            Page::Device => directory.selected().is_some_and(|d| {
                d.id == self.id && d.row_id == self.row && d.online != Some(false)
            }),
            Page::Assist => self.row.is_none(),
            _ => false,
        }
    }
}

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

fn property(label: &'static str, value: impl Into<SharedString>) -> Div {
    h_flex()
        .gap_3()
        .min_h(px(36.))
        .child(hint(label).w(px(82.)))
        .child(div().flex_1().min_w_0().truncate().child(value.into()))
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
                                    .child(hint(format!("{} · 主控端", account::local_platform()))),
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
            .child(device_badge("本机", true))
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
        let (status, copy_label) = match &self.local_peer {
            Some(device) => (format!("{os}  ·  本机 ID  {}", device.id), "复制 ID"),
            None => (format!("{os}  ·  当前登录"), "复制名称"),
        };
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
            Button::new("copy-local")
                .ghost()
                .icon(Glyph::Copy)
                .label(copy_label)
                .on_click(cx.listener(|v, _, _, cx| {
                    let (value, message) = match &v.local_peer {
                        Some(device) => (&device.id, "本机 ID 已复制"),
                        None => (&v.local_name, "设备名称已复制"),
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()));
                    v.notice = message.into();
                    cx.notify();
                })),
            Button::new("local-settings")
                .ghost()
                .icon(Glyph::Settings)
                .label("本机设置")
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
        ]);
        v_flex()
            .child(title_row.mb(px(20.)))
            .child(self.device_hero(false, identity, toolbar))
            .child(self.favorite_launchers(cx).mt_4())
    }

    // Keep shortcuts in sync with the current account's directory. Opening
    // one leads to the device page, with the normal confirmation path intact.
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
                        hint("每条记录代表一次登录。退出后，已建立的远程连接仍会保留。")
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
            .gap_5()
            .child(title("开始协助").text_size(px(24.)))
            .child(
                panel()
                    .rounded_md()
                    .gap_3()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("连接其他设备"),
                    )
                    .child(input)
                    .child(hint("输入设备 ID 发起连接，仍需对方设备授权。"))
                    .child(actions),
            )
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
        let (id, name, row) = match self.page {
            Page::Assist => {
                let id = self.remote.read(cx).value().trim().to_owned();
                if id.is_empty() {
                    self.notice = "请输入对方的设备 ID".into();
                    cx.notify();
                    return;
                }
                (id, "临时协助".to_string(), None)
            }
            Page::Device => match self.directory.selected() {
                Some(d) if d.online != Some(false) => (d.id.clone(), device_name(d), d.row_id),
                _ => return,
            },
            _ => return,
        };
        if self.is_local_id(&id, cx) {
            self.notice = LOCAL_TARGET.into();
            cx.notify();
            return;
        }
        self.confirmation = Some(Confirmation {
            origin: self.page,
            id,
            name,
            row,
            target,
        });
        if self.settings.confirm_launch {
            self.go(Page::Confirm, cx)
        } else {
            self.finish_launch(self.settings.embedded_viewer, cx)
        }
    }

    fn finish_launch(&mut self, embedded: bool, cx: &mut Context<Self>) {
        let Some(intent) = self.confirmation.take() else {
            return;
        };
        let Some(session) = self.session.clone() else {
            return;
        };
        self.go(intent.origin, cx);
        if self.is_local_id(&intent.id, cx) {
            self.notice = LOCAL_TARGET.into();
            cx.notify();
            return;
        }
        if !intent.valid(&self.directory) {
            self.notice = "设备状态已改变，请重新选择".into();
            return;
        }
        let opened_id = intent.id.clone();
        #[cfg(windows)]
        let ticket = self.viewers.ticket();
        self.action(
            if embedded {
                "正在打开会话窗口"
            } else {
                "正在打开浏览器"
            },
            cx,
            move || {
                if intent.target == Target::Watch {
                    session.check_watch()?;
                }
                let url = launch::destination(&session.site, &intent.id, intent.target)?;
                #[cfg(windows)]
                if embedded {
                    return ticket.open(url);
                }
                open::that_detached(url.as_str()).map_err(|_| "无法打开默认浏览器".into())
            },
            move |v, _, _| {
                if intent.origin == Page::Device {
                    v.note_opened(&opened_id, intent.row, intent.target);
                }
                v.notice = if embedded {
                    "请在独立窗口中登录并核对设备"
                } else {
                    "请在浏览器中核对账户和设备，继续连接"
                }
                .into();
            },
        );
    }

    pub(super) fn confirmation_page(&self, cx: &Context<Self>) -> Div {
        let (Some(intent), Some(session)) = (&self.confirmation, &self.session) else {
            return panel().child(hint("请求已取消"));
        };
        let back = intent.origin;
        let embedded = self.settings.embedded_viewer;
        v_flex().gap_4().child(title("确认远程连接")).child(
            panel()
                .gap_1()
                .child(property(
                    "连接方式",
                    match intent.target {
                        Target::Watch => "观看模式 · 不发送键盘或鼠标操作",
                        Target::Web => "远程桌面",
                    },
                ))
                .child(property("设备名称", intent.name.clone()))
                .child(property("设备 ID", intent.id.clone()))
                .child(property("登录账户", session.username.clone()))
                .child(property("服务器", session.site.clone()))
                .child(
                    hint(if embedded {
                        "独立窗口需单独登录和设备授权。退出客户端账号会关闭独立窗口。"
                    } else {
                        "将打开系统浏览器。对方设备仍按现有策略验证本次连接。"
                    })
                    .my_3(),
                )
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-connect")
                                .label("取消")
                                .on_click(cx.listener(move |v, _, _, cx| v.go(back, cx))),
                        )
                        .when(embedded, |row| {
                            row.child(
                                Button::new("external-connect")
                                    .label("用浏览器打开")
                                    .on_click(
                                        cx.listener(|v, _, _, cx| v.finish_launch(false, cx)),
                                    ),
                            )
                        })
                        .child(
                            Button::new("continue-connect")
                                .primary()
                                .label(if embedded {
                                    "打开会话窗口"
                                } else {
                                    "打开网页远程"
                                })
                                .on_click(
                                    cx.listener(move |v, _, _, cx| v.finish_launch(embedded, cx)),
                                ),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Confirmation, Directory, Page, Target, account::fixture};

    #[test]
    fn local_selection_and_both_launch_steps_block_only_the_marked_id() {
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
                v.settings.confirm_launch = true;
                let here = fixture("100100", "同名电脑", "Windows", Some(true));
                let mut other = fixture("200200", "同名电脑", "Windows", Some(true));
                other.row_id = Some(2);
                v.local_peer = Some(here.clone());
                v.directory.replace(vec![other.clone()]);
                v.select_device(here.id.clone(), cx);
                assert!(v.page == Page::Local && v.directory.selected.is_none());
                v.go(Page::Assist, cx);
                v.remote
                    .update(cx, |input, cx| input.set_value(" 100100 ", w, cx));
                for mode in [Target::Web, Target::Watch] {
                    v.notice.clear();
                    v.launch(mode, cx);
                    assert!(v.page == Page::Assist && v.confirmation.is_none());
                    assert_eq!(v.notice, LOCAL_TARGET);
                }
                v.select_device(other.id.clone(), cx);
                assert!(v.page == Page::Device);
                v.launch(Target::Web, cx);
                assert!(v.page == Page::Confirm && v.confirmation.is_some());
                // Marking the target after confirmation was shown must also stop launch.
                // Occupy the request gate so even a regression cannot start a browser.
                v.local_peer = Some(other);
                assert!(v.requests.start("测试占用").is_some());
                v.finish_launch(false, cx);
                assert_eq!(v.notice, LOCAL_TARGET);
                assert!(v.confirmation.is_none());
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

    #[test]
    fn confirmation_tracks_owned_row_even_if_the_display_name_stays_the_same() {
        let mut directory = Directory::default();
        let mut d = fixture("100", "工作站", "Windows", Some(true));
        directory.replace(vec![d.clone()]);
        directory.selected = Some(d.id.clone());
        let mut intent = Confirmation {
            origin: Page::Device,
            id: d.id.clone(),
            name: d.name.clone(),
            row: d.row_id,
            target: Target::Web,
        };
        assert!(intent.valid(&directory));
        intent.origin = Page::Local;
        assert!(!intent.valid(&directory));
        intent.origin = Page::Device;
        d.online = Some(false);
        directory.replace(vec![d.clone()]);
        assert!(!intent.valid(&directory));
        d.online = Some(true);
        d.row_id = Some(27);
        directory.replace(vec![d]);
        assert!(!intent.valid(&directory));
        directory.replace(vec![]);
        assert!(!intent.valid(&directory));
    }
}
