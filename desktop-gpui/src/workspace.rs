use super::*;
use crate::ui::{BLUE, LINE, MUTED, device_name, glyph, hint, panel, platform_icon, title};
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit::prelude::*;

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

fn local_summary(name: &str, platform: &str) -> Div {
    h_flex()
        .gap_3()
        .min_w_0()
        .flex_1()
        .child(platform_icon(platform, false))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name.to_owned()),
                )
                .child(hint(format!("{platform}  ·  当前登录"))),
        )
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

    pub(super) fn local_card(&self, cx: &Context<Self>) -> Div {
        h_flex().h(px(76.)).flex_none().mb_2().child(
            h_flex()
                .id("this-computer")
                .cursor_pointer()
                .w_full()
                .px_4()
                .gap_3()
                .h(px(68.))
                .border_1()
                .border_color(rgb(0xc8def7))
                .bg(rgb(0xf1f7ff))
                .rounded_lg()
                .hover(|s| s.border_color(rgb(BLUE)))
                .child(local_summary(&self.local_name, account::local_platform()))
                .child(
                    div()
                        .bg(rgb(0xdcecff))
                        .text_color(rgb(BLUE))
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .text_size(px(12.))
                        .child("本机"),
                )
                .child(glyph(Glyph::ChevronRight, MUTED))
                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Local, cx))),
        )
    }

    pub(super) fn local_page(&self, cx: &Context<Self>) -> Div {
        let Some(session) = self.session.as_ref() else {
            return panel().child(hint("请先登录"));
        };
        v_flex()
            .gap_4()
            .child(title("本机设备"))
            .child(
                panel()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(local_summary(&self.local_name, account::local_platform()))
                            .child(
                                Button::new("copy-name")
                                    .ghost()
                                    .icon(Glyph::Copy)
                                    .label("复制名称")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            v.local_name.clone(),
                                        ));
                                        v.notice = "设备名称已复制".into();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().h(px(1.)).my_2().bg(rgb(LINE)))
                    .child(property("登录账户", session.username.clone()))
                    .child(property("服务器", session.site.clone()))
                    .child(property("设备角色", "当前电脑 · 主控端"))
                    .child(hint(
                        "本机可发起远程协助。登录账户不会自动开启本机的被控服务。",
                    ))
                    .child(
                        h_flex()
                            .mt_3()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                Button::new("local-assist")
                                    .primary()
                                    .label("开始协助")
                                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Assist, cx))),
                            )
                            .child(
                                Button::new("local-sessions")
                                    .label("管理登录设备")
                                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
                            )
                            .child(
                                Button::new("local-settings")
                                    .label("本机设置")
                                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(hint("退出时会清除当前窗口的账户资料和设备列表。"))
                    .child(
                        Button::new("local-signout")
                            .ghost()
                            .label("退出登录")
                            .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
                    ),
            )
    }

    pub(super) fn sessions_page(&self, cx: &Context<Self>) -> Div {
        let mut view = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(title("登录设备"))
                    .child(div().flex_1())
                    .child(hint(self.session_note.clone())),
            )
            .child(hint(
                "一条记录对应一次有效的桌面登录。退出登录不会删除设备或中断已批准的远程会话。",
            ));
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
                row = row.child(hint("当前登录").text_color(rgb(BLUE)));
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
            view = view.child(panel().p_4().gap_1().child(row).when(pending, |s| {
                s.child(hint("确认后，该设备需重新登录才能访问账号。"))
            }));
        }
        view
    }

    pub(super) fn assist_page(&self, cx: &Context<Self>) -> Div {
        v_flex()
            .gap_4()
            .child(title("开始协助"))
            .child(
                panel()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(glyph(Glyph::Network, BLUE))
                            .child("远程协助他人"),
                    )
                    .child(hint("填写对方的设备 ID，在网页中核对目标并请求连接。"))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                div().flex_1().child(
                                    Input::new(&self.remote)
                                        .disabled(self.busy())
                                        .cleanable(true),
                                ),
                            )
                            .child(
                                Button::new("assist-watch")
                                    .label("观看模式")
                                    .disabled(self.busy())
                                    .on_click(
                                        cx.listener(|v, _, _, cx| v.launch(Target::Watch, cx)),
                                    ),
                            )
                            .child(
                                Button::new("assist-start")
                                    .primary()
                                    .label("发起协助")
                                    .disabled(self.busy())
                                    .on_click(cx.listener(|v, _, _, cx| v.launch(Target::Web, cx))),
                            ),
                    ),
            )
            .child(
                panel()
                    .gap_3()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(glyph(Glyph::CircleUser, BLUE))
                            .child("从我的设备选择"),
                    )
                    .child(hint("可从账户目录打开设备，或查看已收藏的常用设备。"))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("assist-devices")
                                    .label("全部设备")
                                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Directory, cx))),
                            )
                            .child(
                                Button::new("assist-stars")
                                    .label("收藏设备")
                                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Favorites, cx))),
                            ),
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
            self.finish_launch(cx)
        }
    }

    fn finish_launch(&mut self, cx: &mut Context<Self>) {
        let Some(intent) = self.confirmation.take() else {
            return;
        };
        let Some(session) = self.session.clone() else {
            return;
        };
        self.go(intent.origin, cx);
        if !intent.valid(&self.directory) {
            self.notice = "设备状态已改变，请重新选择".into();
            return;
        }
        self.action(
            "正在打开网页远程",
            cx,
            move || {
                if intent.target == Target::Watch {
                    session.check_watch()?;
                }
                launch::launch(
                    &session.site,
                    &session.guid,
                    &intent.id,
                    intent.row,
                    intent.target,
                )
            },
            |v, _, _| v.notice = "请在浏览器中核对账户和设备，继续连接".into(),
        );
    }

    pub(super) fn confirmation_page(&self, cx: &Context<Self>) -> Div {
        let (Some(intent), Some(session)) = (&self.confirmation, &self.session) else {
            return panel().child(hint("请求已取消"));
        };
        let back = intent.origin;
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
                .child(hint("将打开系统浏览器。对方设备仍按现有策略验证本次连接。").my_3())
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-connect")
                                .label("取消")
                                .on_click(cx.listener(move |v, _, _, cx| v.go(back, cx))),
                        )
                        .child(
                            Button::new("continue-connect")
                                .primary()
                                .label("打开网页远程")
                                .on_click(cx.listener(|v, _, _, cx| v.finish_launch(cx))),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Confirmation, Directory, Page, Target, account::fixture};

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
