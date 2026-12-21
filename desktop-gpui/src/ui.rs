use super::*;
use component::{
    Disableable, Icon, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit::prelude::*;

const INK: u32 = 0x172943;
const MUTED: u32 = 0x526983;
const BLUE: u32 = 0x2365d5;
const PAPER: u32 = 0xf7fafd;
const RAIL: u32 = 0xeff5fa;
const LINE: u32 = 0xdce6ee;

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

fn title(text: impl Into<SharedString>) -> Div {
    v_flex()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}
fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .child(text.into())
}
fn panel() -> Div {
    v_flex()
        .gap_4()
        .bg(white())
        .border_1()
        .border_color(rgb(LINE))
        .rounded_xl()
        .p_6()
}
fn glyph(name: Glyph, color: u32) -> Icon {
    Icon::new(name).size(px(17.)).text_color(rgb(color))
}
fn platform(d: &Device) -> Div {
    let os = d.platform.to_ascii_lowercase();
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
        .bg(rgb(if d.online == Some(false) {
            0x788a9c
        } else {
            BLUE
        }))
        .text_color(white())
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(mark)
}
fn status(d: &Device) -> (&'static str, u32) {
    match d.online {
        Some(true) => ("在线", 0x0a976b),
        Some(false) => ("离线", 0x8899a9),
        None => ("状态未知", 0x747e91),
    }
}
fn dot(d: &Device) -> Div {
    div()
        .size(px(7.))
        .flex_none()
        .rounded_full()
        .bg(rgb(status(d).1))
}
fn availability(d: &Device) -> Div {
    h_flex()
        .gap_2()
        .flex_none()
        .child(dot(d))
        .child(hint(status(d).0))
}
fn device_name(d: &Device) -> String {
    if d.name.trim().is_empty() {
        d.id.clone()
    } else {
        d.name.clone()
    }
}

impl Desktop {
    pub(super) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.notice.clear();
        }
        self.page = page;
        cx.notify();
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
            .px_3()
            .h(px(40.))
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
            .w(px(if compact { 197. } else { 233. }))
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
            menu = menu
                .child(
                    h_flex()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .child("我的设备")
                        .child(hint(self.directory.devices.len().to_string())),
                )
                .children(
                    self.directory
                        .devices
                        .iter()
                        .take(8)
                        .enumerate()
                        .map(|(ix, d)| {
                            let selected = self.page == Page::Device
                                && self.directory.selected.as_ref() == Some(&d.id);
                            let id = d.id.clone();
                            h_flex()
                                .id(("tree", ix))
                                .rounded_md()
                                .gap_2()
                                .px_2()
                                .h(px(38.))
                                .flex_none()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(0xe3edf7)))
                                .when(selected, |s| {
                                    s.bg(rgb(0xdfecfa)).border_l_2().border_color(rgb(BLUE))
                                })
                                .child(dot(d))
                                .child(platform(d))
                                .child(div().flex_1().min_w_0().truncate().child(device_name(d)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.directory.selected = Some(id.clone());
                                    this.go(Page::Device, cx)
                                }))
                        }),
                )
                .child(self.nav(
                    "all",
                    "全部设备",
                    Glyph::LayoutDashboard,
                    Page::Directory,
                    cx,
                ))
                .child(self.nav("stars", "收藏设备", Glyph::Star, Page::Favorites, cx))
                .child(div().my_2().h(px(1.)).bg(rgb(LINE)))
                .child(self.nav("assist", "开始协助", Glyph::Network, Page::Assist, cx));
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
        let matching = self.directory.matching(&query, starred);
        let count = matching.len();
        let mut body = v_flex().flex_1().min_h_0().gap_4().child(
            h_flex()
                .gap_3()
                .child(title(if starred {
                    "收藏设备"
                } else {
                    "全部设备"
                }))
                .child(hint(format!("{count} 台")))
                .child(div().flex_1())
                .child(
                    div().w(px(226.)).child(
                        Input::new(&self.search)
                            .prefix(glyph(Glyph::Search, MUTED))
                            .cleanable(true),
                    ),
                ),
        );
        if count == 0 {
            let text = if self.busy() {
                "正在同步设备…"
            } else if !query.is_empty() {
                "未找到匹配的设备"
            } else if starred {
                "在设备详情页点击星标即可收藏"
            } else if !self.notice.is_empty() {
                "暂时无法读取设备，点击刷新重试"
            } else {
                "还没有设备，请先在目标设备上完成账户绑定"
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
                                        v.directory.selected = Some(id.clone());
                                        v.go(Page::Device, cx)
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

    fn detail(&self, cx: &Context<Self>) -> Div {
        let Some(d) = self.directory.selected() else {
            return panel().child(hint("请重新选择设备"));
        };
        let favorite = self.directory.star(d);
        let native = d.row_id.is_some() && launch::supported(Target::Native);
        let enabled = !self.busy() && d.online != Some(false);
        let mut buttons = h_flex()
            .w_full()
            .justify_around()
            .px_2()
            .py_2()
            .bg(white())
            .child(
                Button::new("web")
                    .ghost()
                    .icon(Glyph::Globe)
                    .label("网页远程")
                    .disabled(!enabled)
                    .on_click(cx.listener(|this, _, _, cx| this.launch(Target::Web, cx))),
            );
        if native {
            for (id, label, icon, target) in [
                ("files", "文件传输", Glyph::FolderOpen, Target::FileTransfer),
                ("view", "观看模式", Glyph::Eye, Target::ViewOnly),
            ] {
                if launch::supported(target) {
                    buttons = buttons.child(
                        Button::new(id)
                            .ghost()
                            .icon(icon)
                            .label(label)
                            .disabled(!enabled)
                            .on_click(cx.listener(move |this, _, _, cx| this.launch(target, cx))),
                    );
                }
            }
        }
        let primary = if native { Target::Native } else { Target::Web };
        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .gap_3()
                    .child(availability(d))
                    .child(title(device_name(d)).truncate().min_w_0())
                    .child(div().flex_1())
                    .child(
                        Button::new("favorite")
                            .ghost()
                            .disabled(self.busy())
                            .icon(if favorite {
                                Glyph::StarFill
                            } else {
                                Glyph::Star
                            })
                            .label(if favorite { "已收藏" } else { "收藏" })
                            .on_click(cx.listener(|this, _, _, cx| this.favorite(cx))),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(LINE))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(238.))
                            .child(
                                img(self.landscape.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            )
                            .child(
                                h_flex()
                                    .absolute()
                                    .inset_0()
                                    .bg(rgba(0x00173627))
                                    .items_end()
                                    .justify_center()
                                    .pb_8()
                                    .child(
                                        Button::new("enter")
                                            .primary()
                                            .disabled(!enabled)
                                            .icon(Glyph::ArrowRight)
                                            .label(if d.online == Some(false) {
                                                "设备离线"
                                            } else if native {
                                                "进入桌面"
                                            } else {
                                                "在浏览器中打开"
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.launch(primary, cx)
                                            })),
                                    ),
                            ),
                    )
                    .when(native, |panel| panel.child(buttons)),
            )
            .child(
                panel()
                    .gap_2()
                    .p_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(glyph(Glyph::Info, BLUE))
                            .child(format!("{}    {}", d.platform, d.id)),
                    )
                    .child(hint(if d.online == Some(false) {
                        "请确认被控端已联网并启动服务，然后刷新设备列表。"
                    } else if native {
                        "进入桌面将在已安装的 LumaPier 客户端中继续。也可选择网页远程。"
                    } else {
                        "请在网页端核对账户、设备和连接权限后继续。"
                    })),
            )
    }

    fn settings(&self, cx: &Context<Self>) -> Div {
        let mut page = v_flex().gap_4().child(title("设置"));
        if let Some(session) = &self.session {
            page = page.child(
                panel()
                    .child(hint("当前账户"))
                    .child(session.username.clone())
                    .child(hint(session.site.clone()))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                Button::new("logout")
                                    .label("退出并切换账户")
                                    .on_click(cx.listener(|this, _, _, cx| this.logout(cx))),
                            )
                            .child(hint("仅在本次运行中保留登录状态")),
                    ),
            );
        } else {
            page = page.child(
                panel()
                    .child(hint("登录站点"))
                    .child(Input::new(&self.site).disabled(self.busy() || self.challenge.is_some()))
                    .child(hint(
                        "输入可信的 HTTPS 服务器根地址，登录后可查看我的设备。",
                    )),
            );
        }
        page.child(
            panel()
                .child("显示与视频")
                .child(hint(
                    "使用本地测试画面检查缩放、双屏切换及断屏恢复。此操作不会连接设备。",
                ))
                .child(
                    h_flex().child(
                        Button::new("video-check")
                            .icon(Glyph::Play)
                            .label("本地视频自检")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Err(reason) = media::open(cx) {
                                    this.notice = reason;
                                    cx.notify()
                                }
                            })),
                    ),
                ),
        )
    }

    fn assist(&self, cx: &Context<Self>) -> Div {
        v_flex().gap_4().child(title("开始协助")).child(
            panel()
                .child("远程设备 ID")
                .child(Input::new(&self.remote).disabled(self.busy()))
                .child(hint("通过当前站点的网页远程发起请求。请先获得对方授权。"))
                .child(
                    h_flex().child(
                        Button::new("request")
                            .primary()
                            .label("打开网页远程")
                            .disabled(self.busy())
                            .on_click(cx.listener(|this, _, _, cx| this.launch(Target::Web, cx))),
                    ),
                ),
        )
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
                        .on_click(cx.listener(|this, _, _, cx| this.go(Page::Settings, cx))),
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
            Page::Device => self.detail(cx),
            Page::Assist => self.assist(cx),
            Page::Settings => self.settings(cx),
        };
        let current = current.with_animation(
            ("page", self.page as usize),
            Animation::new(Duration::from_millis(140)),
            |panel, progress| panel.opacity(0.65 + 0.35 * progress),
        );
        let viewport = v_flex()
            .flex_1()
            .min_h_0()
            .px(px(if compact { 22. } else { 38. }))
            .pb_6();
        let panel = if matches!(self.page, Page::Directory | Page::Favorites) {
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
            .child(self.sidebar(compact, cx))
            .child(content.child(panel))
    }
}
