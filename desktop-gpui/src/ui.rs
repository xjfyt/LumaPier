use super::*;
use component::{
    Disableable, Icon, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit::prelude::*;

pub(super) const INK: u32 = 0x172943;
pub(super) const MUTED: u32 = 0x526983;
pub(super) const BLUE: u32 = 0x2368e3;
pub(super) const PAPER: u32 = 0xf7fafd;
pub(super) const RAIL: u32 = 0xeff4f8;
pub(super) const LINE: u32 = 0xdce6ee;

pub(super) fn apply_theme(cx: &mut App) {
    component::Theme::change(component::ThemeMode::Light, None, cx);
    component::Theme::update(cx, |theme| {
        let colors = &mut theme.colors;
        colors.primary = rgb(BLUE).into();
        colors.button_primary = colors.primary;
        colors.button_primary_hover = rgb(0x347beb).into();
        colors.button_primary_active = rgb(0x1855bf).into();
    });
}

pub(super) fn title(text: impl Into<SharedString>) -> Div {
    v_flex()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
pub(super) fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .child(text.into())
}
pub(super) fn panel() -> Div {
    v_flex()
        .gap_4()
        .bg(white())
        .border_1()
        .border_color(rgb(LINE))
        .rounded_xl()
        .p_6()
}
pub(super) fn glyph(name: Glyph, color: u32) -> Icon {
    Icon::new(name).size(px(17.)).text_color(rgb(color))
}
pub(super) fn platform(d: &Device) -> Div {
    platform_icon(&d.platform, d.online == Some(false))
}
pub(super) fn platform_icon(os: &str, offline: bool) -> Div {
    let os = os.to_ascii_lowercase();
    let mark = if os.starts_with("win") {
        v_flex().gap(px(1.)).children((0..2).map(|_| {
            h_flex()
                .gap(px(1.))
                .children((0..2).map(|_| div().size(px(6.)).bg(white()).rounded(px(1.))))
        }))
    } else if os.starts_with("mac") || os.contains("os x") {
        div().text_size(px(16.)).child("⌘")
    } else if os.starts_with("ios") || os.starts_with("android") {
        v_flex()
            .w(px(11.))
            .h(px(16.))
            .rounded(px(2.))
            .border_1()
            .border_color(white())
            .items_center()
            .justify_end()
            .pb(px(1.))
            .child(div().w(px(4.)).h(px(1.)).bg(white()))
    } else if os.contains("linux") {
        div().text_size(px(12.)).child(">_")
    } else {
        v_flex()
            .items_center()
            .gap(px(1.))
            .child(
                div()
                    .w(px(14.))
                    .h(px(10.))
                    .border_1()
                    .border_color(white())
                    .rounded(px(2.)),
            )
            .child(div().w(px(8.)).h(px(1.)).bg(white()))
    };
    div()
        .flex_none()
        .flex()
        .justify_center()
        .items_center()
        .w(px(24.))
        .h(px(24.))
        .rounded(px(6.))
        .bg(rgb(if offline { 0x788a9c } else { BLUE }))
        .text_color(white())
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(mark)
}
pub(super) fn status(d: &Device) -> (&'static str, u32) {
    match d.online {
        Some(true) => ("在线", 0x0a976b),
        Some(false) => ("离线", 0x8899a9),
        None => ("状态未知", 0x747e91),
    }
}
pub(super) fn dot(d: &Device) -> Div {
    div()
        .size(px(7.))
        .flex_none()
        .rounded_full()
        .bg(rgb(status(d).1))
}
pub(super) fn availability(d: &Device) -> Div {
    h_flex()
        .gap_2()
        .flex_none()
        .child(dot(d))
        .child(hint(status(d).0))
}
pub(super) fn device_name(d: &Device) -> String {
    if d.name.trim().is_empty() {
        d.id.clone()
    } else {
        d.name.clone()
    }
}

impl Desktop {
    pub(super) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.session.is_none() && !matches!(page, Page::Login | Page::Settings) {
            return;
        }
        if self.page != page {
            self.notice.clear();
            self.revoking = None;
            if page != Page::Confirm {
                self.confirmation = None;
            }
            if self.page == Page::Device && page != Page::Confirm {
                self.details.reset();
            }
        }
        self.page = page;
        if page == Page::Sessions && !self.busy() {
            self.load_sessions(cx)
        }
        cx.notify();
    }
    fn section(&self, devices: bool, cx: &Context<Self>) -> impl IntoElement {
        let (label, expanded) = if devices {
            ("我的设备", self.devices_expanded)
        } else {
            ("远程协助", self.assist_expanded)
        };
        h_flex()
            .id(if devices {
                "devices-section"
            } else {
                "assist-section"
            })
            .h(px(38.))
            .gap_2()
            .px_3()
            .flex_none()
            .rounded_md()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xe4ebf3)))
            .child(glyph(
                if devices {
                    Glyph::LayoutDashboard
                } else {
                    Glyph::Network
                },
                INK,
            ))
            .child(label)
            .child(div().flex_1())
            .child(glyph(
                if expanded {
                    Glyph::ChevronUp
                } else {
                    Glyph::ChevronDown
                },
                MUTED,
            ))
            .on_click(cx.listener(move |v, _, _, cx| {
                if devices {
                    v.devices_expanded = !v.devices_expanded;
                } else {
                    v.assist_expanded = !v.assist_expanded;
                }
                cx.notify()
            }))
    }

    fn nav(
        &self,
        id: &'static str,
        name: &'static str,
        icon: Glyph,
        page: Page,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selected = page == self.page;
        h_flex()
            .id(id)
            .rounded_md()
            .pl(px(if page == Page::Settings || page == Page::Login {
                12.
            } else {
                36.
            }))
            .h(px(38.))
            .flex_none()
            .gap_3()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(0xe3edf7)))
            .when(selected, |s| {
                s.bg(rgb(0xdfecfa))
                    .text_color(rgb(BLUE))
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .child(glyph(icon, if selected { BLUE } else { MUTED }))
            .child(name)
            .on_click(cx.listener(move |this, _, _, cx| this.go(page, cx)))
    }

    fn sidebar(&self, compact: bool, cx: &Context<Self>) -> Div {
        let mut tree = v_flex()
            .h_full()
            .flex_none()
            .w(px(if compact { 204. } else { 240. }))
            .bg(rgb(RAIL))
            .border_r_1()
            .border_color(rgb(LINE));
        tree = tree.child(
            h_flex()
                .px_5()
                .h(px(64.))
                .gap_2()
                .flex_none()
                .child(img(self.logo.clone()).size(px(27.)))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(19.))
                        .child("LumaPier"),
                ),
        );
        let mut menu = v_flex()
            .px_2()
            .flex_1()
            .min_h_0()
            .gap_1()
            .id("device-tree")
            .overflow_y_scroll();
        if self.session.is_some() {
            menu = menu.child(self.section(true, cx));
            if self.devices_expanded {
                menu = menu.child(
                    h_flex()
                        .id("local-device")
                        .h(px(38.))
                        .flex_none()
                        .cursor_pointer()
                        .rounded_md()
                        .px_2()
                        .gap_2()
                        .hover(|s| s.bg(rgb(0xe3edf7)))
                        .when(self.page == Page::Local, |s| {
                            s.bg(rgb(0xdfeaf8)).border_l_2().border_color(rgb(BLUE))
                        })
                        .child(div().size(px(7.)).rounded_full().bg(rgb(0x1eae75)))
                        .child(platform_icon(account::local_platform(), false))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(self.local_name.clone()),
                        )
                        .child(
                            hint("本机")
                                .text_size(px(11.))
                                .text_color(rgb(BLUE))
                                .flex_none(),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.go(Page::Local, cx))),
                );
                let pin = self.directory.selected.as_ref();
                let shortlist = self
                    .directory
                    .devices
                    .iter()
                    .filter(|d| self.settings.show_offline || d.online != Some(false))
                    .enumerate()
                    .filter(|(ix, d)| *ix < 8 || (self.page == Page::Device && pin == Some(&d.id)));
                for (ix, d) in shortlist {
                    let id = d.id.clone();
                    let selected = self.page == Page::Device && pin == Some(&d.id);
                    menu = menu.child(
                        h_flex()
                            .id(("tree", ix))
                            .h(px(38.))
                            .flex_none()
                            .cursor_pointer()
                            .rounded_md()
                            .px_2()
                            .gap_2()
                            .hover(|s| s.bg(rgb(0xe3edf7)))
                            .when(selected, |s| {
                                s.bg(rgb(0xdfeaf8)).border_l_2().border_color(rgb(BLUE))
                            })
                            .child(dot(d))
                            .child(platform(d))
                            .child(div().flex_1().min_w_0().truncate().child(device_name(d)))
                            .when(self.directory.star(d), |s| {
                                s.child(glyph(Glyph::StarFill, 0xe7a52c))
                            })
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.select_device(id.clone(), cx)),
                            ),
                    );
                }
                menu = menu.child(self.nav(
                    "all",
                    "全部设备",
                    Glyph::LayoutDashboard,
                    Page::Directory,
                    cx,
                ));
            }
            menu = menu.child(self.section(false, cx));
            if self.assist_expanded {
                menu = menu
                    .child(self.nav("assist", "开始协助", Glyph::Network, Page::Assist, cx))
                    .child(self.nav("stars", "收藏设备", Glyph::Star, Page::Favorites, cx));
            }
        } else {
            menu = menu
                .child(self.nav("login-nav", "登录账户", Glyph::CircleUser, Page::Login, cx))
                .child(hint("登录后可查看你的设备").mx_3().mt_2());
        }
        tree.child(menu).child(
            v_flex()
                .flex_none()
                .border_t_1()
                .border_color(rgb(LINE))
                .p_2()
                .child(self.nav("settings", "设置", Glyph::Settings, Page::Settings, cx)),
        )
    }

    fn login(&self, cx: &Context<Self>) -> Div {
        let mut card = panel().w_full().max_w(px(408.)).gap_3();
        if let Some(challenge) = &self.challenge {
            card = card
                .child(title("验证身份"))
                .child(hint(if challenge.is_totp() {
                    "输入验证器中的动态代码"
                } else {
                    "输入邮箱中收到的验证码"
                }))
                .child(Input::new(&self.code).disabled(self.busy()))
                .child(
                    Button::new("verify")
                        .primary()
                        .label("验证")
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                );
        } else if self.waiting_browser {
            card = card
                .child(title("等待浏览器授权"))
                .child(hint("请核对站点与当前账号。授权成功后会自动返回设备列表。"));
        } else {
            card = card
                .child(title("登录 LumaPier"))
                .child(hint("服务器地址"))
                .child(
                    Input::new(&self.site)
                        .prefix(glyph(Glyph::Globe, MUTED))
                        .disabled(self.busy()),
                )
                .child(hint("账户"))
                .child(
                    Input::new(&self.username)
                        .prefix(glyph(Glyph::User, MUTED))
                        .disabled(self.busy()),
                )
                .child(
                    Input::new(&self.password)
                        .mask_toggle()
                        .disabled(self.busy()),
                )
                .child(
                    Button::new("submit")
                        .primary()
                        .label("登录")
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                );
            if self.providers.is_empty() {
                card = card.child(
                    Button::new("discover")
                        .icon(Glyph::ExternalLink)
                        .label("使用 SSO 或浏览器登录")
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.providers(cx))),
                );
            } else {
                card = card.children(self.providers.iter().enumerate().map(|(ix, name)| {
                    let provider = name.clone();
                    Button::new(("provider", ix))
                        .icon(Glyph::ExternalLink)
                        .label(format!("使用 {name} 登录"))
                        .disabled(self.busy())
                        .on_click(cx.listener(move |this, _, _, cx| this.sso(provider.clone(), cx)))
                }));
            }
        }
        if self.challenge.is_some() || self.waiting_browser {
            card = card.child(
                Button::new("cancel")
                    .ghost()
                    .label("取消")
                    .on_click(cx.listener(|this, _, _, cx| this.logout(cx))),
            );
        }
        v_flex()
            .items_center()
            .justify_center()
            .size_full()
            .child(card)
    }

    fn directory(&self, cx: &Context<Self>) -> Div {
        let starred = self.page == Page::Favorites;
        let query = self.search.read(cx).value();
        let mut matching = self.directory.matching(&query, starred);
        matching.retain(|&i| {
            let d = &self.directory.devices[i];
            (!self.online_only || d.online == Some(true))
                && (self.settings.show_offline || d.online != Some(false))
        });
        let show_local = !starred
            && [self.local_name.as_str(), account::local_platform(), "本机"]
                .iter()
                .any(|v| v.to_lowercase().contains(&query.trim().to_lowercase()));
        let count = matching.len();
        let mut body = v_flex().flex_1().min_h_0().gap_4().child(
            h_flex()
                .gap_3()
                .child(title(if starred {
                    "收藏设备"
                } else {
                    "全部设备"
                }))
                .child(hint(format!("{} 台", count + usize::from(show_local))))
                .child(div().flex_1())
                .child(
                    div().w(px(226.)).child(
                        Input::new(&self.search)
                            .prefix(glyph(Glyph::Search, MUTED))
                            .cleanable(true),
                    ),
                ),
        );
        body = body.child(
            h_flex()
                .gap_1()
                .flex_wrap()
                .child(
                    Button::new("show-all")
                        .ghost()
                        .label("全部状态")
                        .when(!self.online_only, |b| b.primary())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.online_only = false;
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("online-filter")
                        .ghost()
                        .label("仅在线")
                        .when(self.online_only, |b| b.primary())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.online_only = true;
                            cx.notify()
                        })),
                )
                .child(div().flex_1())
                .child(
                    Button::new("other-devices")
                        .ghost()
                        .label("登录设备管理")
                        .icon(Glyph::CircleUser)
                        .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
                ),
        );
        if show_local {
            body = body.child(self.local_card(cx));
        }
        if count == 0 {
            let text = if self.busy() {
                "正在同步设备…"
            } else if !query.is_empty() {
                "未找到匹配的设备"
            } else if self.online_only {
                "没有在线的远程设备"
            } else if starred {
                "在设备详情页点击星标即可收藏"
            } else if !self.notice.is_empty() {
                "暂时无法读取设备，点击刷新重试"
            } else {
                "暂无其他远程设备。可通过「开始协助」连接对方，或在管理平台分配设备。"
            };
            return body.child(
                panel()
                    .gap_3()
                    .items_center()
                    .py_12()
                    .child(glyph(Glyph::Inbox, BLUE))
                    .child(hint(text)),
            );
        }
        let list = uniform_list(
            if starred {
                "favorite-devices"
            } else {
                "all-devices"
            },
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let d = this.directory.devices.get(*matching.get(i)?)?;
                        let id = d.id.clone();
                        Some(
                            div().h(px(73.)).child(
                                h_flex()
                                    .id(("row", i))
                                    .gap_4()
                                    .px_4()
                                    .h(px(65.))
                                    .bg(white())
                                    .rounded_lg()
                                    .border_1()
                                    .border_color(rgb(LINE))
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(rgb(0x86b4ee)))
                                    .child(platform(d))
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .truncate()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(device_name(d)),
                                            )
                                            .child(
                                                hint(format!("{}    {}", d.platform, d.id))
                                                    .truncate(),
                                            ),
                                    )
                                    .when(this.directory.star(d), |s| {
                                        s.child(glyph(Glyph::StarFill, 0xeea321))
                                    })
                                    .child(availability(d))
                                    .child(glyph(Glyph::ChevronRight, MUTED))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.select_device(id.clone(), cx)
                                    })),
                            ),
                        )
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0();
        body = body.child(list);
        body
    }
}

impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = w.viewport_size().width < px(900.);
        let mut content = v_flex().bg(rgb(PAPER)).flex_1().min_w_0().h_full();
        let mut header = h_flex().gap_3().justify_end().px_5().h(px(56.)).flex_none();
        if let Some(session) = &self.session {
            header = header
                .child(
                    Button::new("login-devices")
                        .ghost()
                        .label("登录设备")
                        .icon(Glyph::LayoutDashboard)
                        .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
                )
                .child(
                    Button::new("refresh")
                        .ghost()
                        .icon(Glyph::RefreshCw)
                        .label("刷新")
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
                .child(
                    Button::new("account")
                        .ghost()
                        .icon(Glyph::CircleUser)
                        .label(session.username.clone())
                        .on_click(cx.listener(|this, _, _, cx| this.go(Page::Local, cx))),
                );
        }
        content = content.child(header);
        if !self.notice.is_empty() || self.busy() {
            let label = self.requests.label.unwrap_or(&self.notice);
            content = content.child(
                h_flex()
                    .mx_6()
                    .gap_2()
                    .mb_3()
                    .p_3()
                    .rounded_lg()
                    .bg(rgb(0xe9f2ff))
                    .child(glyph(Glyph::Info, BLUE))
                    .child(hint(label.to_owned())),
            );
        }
        let current = match self.page {
            Page::Login => self.login(cx),
            Page::Directory | Page::Favorites => self.directory(cx),
            Page::Device => self.device_detail(cx),
            Page::Local => self.local_page(cx),
            Page::Sessions => self.sessions_page(cx),
            Page::Confirm => self.confirmation_page(cx),
            Page::Assist => self.assist_page(cx),
            Page::Settings => self.settings_page(cx),
        };
        let current = if self.settings.reduce_motion {
            current.into_any_element()
        } else {
            current
                .with_animation(
                    ("page", self.page as usize),
                    Animation::new(Duration::from_millis(140)),
                    |panel, progress| panel.opacity(0.65 + 0.35 * progress),
                )
                .into_any_element()
        };
        let viewport = v_flex()
            .flex_1()
            .min_h_0()
            .px(px(if compact { 22. } else { 38. }))
            .pb_6();
        let panel = if matches!(
            self.page,
            Page::Directory | Page::Favorites | Page::Settings
        ) {
            viewport.child(current).into_any_element()
        } else {
            viewport
                .id("panel-scroll")
                .overflow_y_scroll()
                .child(current)
                .into_any_element()
        };
        h_flex()
            .size_full()
            .text_size(px(14.))
            .text_color(rgb(INK))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|v, event: &KeyDownEvent, _, cx| {
                if let Some(page) = v.settings.handle_key(event)
                    && (v.session.is_some() || page == Page::Settings)
                {
                    v.go(page, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.sidebar(compact, cx))
            .child(content.child(panel))
    }
}
