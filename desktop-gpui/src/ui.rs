use super::*;
use component::{
    Disableable, Icon, IconName as Glyph, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit::prelude::*;

pub(super) const INK: u32 = 0x16181d;
pub(super) const MUTED: u32 = 0x5c6370;
pub(super) const BLUE: u32 = 0x3378f6;
pub(super) const PAPER: u32 = 0xffffff;
pub(super) const RAIL: u32 = 0xe8eaee;
pub(super) const LINE: u32 = 0xe2e5ea;
pub(super) const WASH: u32 = 0xf5f6f8;
pub(super) const DIVIDER: u32 = 0xeceef1;

pub(super) fn apply_theme(cx: &mut App) {
    component::Theme::change(component::ThemeMode::Light, None, cx);
    component::Theme::update(cx, |theme| {
        theme.radius = px(8.);
        theme.radius_lg = px(14.);
        #[cfg(windows)]
        {
            theme.font_family = "Microsoft YaHei UI".into();
        }
        let colors = &mut theme.colors;
        colors.primary = rgb(BLUE).into();
        colors.ring = colors.primary;
        colors.input = rgb(LINE).into();
        colors.foreground = rgb(INK).into();
        colors.button_primary = colors.primary;
        colors.button_primary_hover = rgb(0x286de9).into();
        colors.button_primary_active = rgb(0x1855bf).into();
    });
}

// GPUI retains animation state by element id while the element is mounted.
// Keep clocks independent of directory refreshes, hover and incoming frames.
pub(super) fn entrance(ms: u64) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(|t| 1. - (1. - t).powi(3))
}

// Critically damped. Retargeting keeps the current velocity on rapid clicks.
pub(super) fn move_to(target: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(SpringConfig::new(1600., 80., 1.)).to(target)
}

pub(super) fn reveal(panel: Div, key: (&'static str, usize), reduced: bool) -> AnyElement {
    if reduced {
        return panel.into_any_element();
    }
    panel
        .with_animation(key, entrance(175), |d, t| {
            d.relative().top(px(5. * (1. - t))).opacity(0.72 + 0.28 * t)
        })
        .into_any_element()
}

pub(super) fn title(text: impl Into<SharedString>) -> Div {
    v_flex()
        .text_size(px(20.))
        .line_height(px(25.))
        .font_weight(FontWeight::SEMIBOLD)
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
        .rounded(px(14.))
        .shadow(vec![
            BoxShadow::new(px(0.), px(2.), rgba(0x1018280a).into()).blur_radius(px(12.)),
        ])
        .p_5()
}
pub(super) fn glyph(name: Glyph, color: u32) -> Icon {
    Icon::new(name).size(px(17.)).text_color(rgb(color))
}
pub(super) use crate::rail::{platform_badge, platform_icon};
pub(super) fn status(d: &Device) -> (&'static str, u32) {
    match d.online {
        Some(true) => ("在线", 0x0a976b),
        Some(false) => ("离线", 0x8899a9),
        None => ("状态未知", 0x747e91),
    }
}
pub(super) fn device_name(d: &Device) -> String {
    if d.name.trim().is_empty() {
        d.id.clone()
    } else {
        d.name.clone()
    }
}

const LOCK: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
<g stroke="black" fill="none" stroke-width="1.8" stroke-linecap="round">
<rect x="4" y="10" width="16" height="12" rx="2.7"/>
<path d="M7 10V7a5 5 0 0 1 10 0v3m-5 5v2"/>
</g>
</svg>"#;

impl Desktop {
    pub(super) fn go(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.session.is_none() && !matches!(page, Page::Login | Page::Settings | Page::Displays)
        {
            return;
        }
        if page == Page::Settings && self.page != Page::Settings {
            self.settings.set_return_page(self.page);
        }
        self.chrome.dismiss();
        if self.page != page {
            self.notice.clear();
            self.revoking = None;
            self.recent.cancel_clear();
            if self.page == Page::Device {
                self.details.reset();
            }
        }
        self.page = page;
        if page == Page::Sessions && !self.busy() {
            self.load_sessions(cx)
        }
        cx.notify();
    }
    fn login(&self, cx: &Context<Self>) -> Div {
        if matches!(
            self.requests.label,
            Some("正在验证本机登录" | "正在保存本机登录")
        ) {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(hint("正在连接你的设备…"));
        }
        let verifying = self.challenge.is_some();
        let site = self.site.read(cx).value();
        let origin = account::normalize_site(&site).ok();
        let mut card = v_flex()
            .w_full()
            .max_w(px(if verifying { 380. } else { 420. }))
            .flex_none()
            .px(px(44.))
            .pt(px(52.))
            .pb(px(24.))
            .gap_3()
            .rounded(px(20.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(white())
            .child(
                h_flex()
                    .justify_center()
                    .child(img(self.logo.clone()).size(px(40.))),
            );
        let feedback = h_flex().min_h(px(24.)).justify_center().child(
            hint(self.requests.label.unwrap_or(&self.notice).to_owned())
                .text_color(rgb(if self.busy() { MUTED } else { INK })),
        );
        if let Some(challenge) = &self.challenge {
            card = card
                .child(title("验证身份"))
                .child(hint(if challenge.is_totp() {
                    "输入验证器中的动态代码"
                } else {
                    "输入邮箱中收到的验证码"
                }))
                .child(Input::new(&self.code).large().disabled(self.busy()))
                .child(feedback)
                .child(
                    Button::new("verify")
                        .primary()
                        .h(px(48.))
                        .rounded(px(14.))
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
                .child(h_flex().justify_center().child(title("登录 LumaPier")))
                .child(
                    Button::new("login-site")
                        .ghost()
                        .w_full()
                        .h(px(30.))
                        .icon(Glyph::Settings)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(rgb(BLUE))
                                .child(origin.as_deref().unwrap_or("设置登录站点").to_owned()),
                        )
                        .accessibility_label("设置登录站点")
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| v.open_network(cx))),
                )
                .child(
                    Input::new(&self.username)
                        .large()
                        .prefix(glyph(Glyph::User, MUTED))
                        .disabled(self.busy()),
                )
                .child(
                    Input::new(&self.password)
                        .large()
                        .prefix(svg().data(LOCK).size(px(17.)).text_color(rgb(MUTED)))
                        .mask_toggle()
                        .disabled(self.busy()),
                )
                .when(account::CAN_REMEMBER, |card| {
                    card.child(
                        h_flex()
                            .justify_between()
                            .child(hint("在此电脑保持登录"))
                            .child(
                                component::switch::Switch::new("remember-at-login")
                                    .accessibility_label("在此电脑保持登录")
                                    .checked(self.settings.remember_login)
                                    .disabled(self.busy())
                                    .color(rgb(BLUE))
                                    .on_click(cx.listener(|v, checked: &bool, _, cx| {
                                        if v.busy() || v.session.is_some() {
                                            return;
                                        }
                                        v.change_preference(cx, |s| s.remember_login = *checked);
                                        if !*checked {
                                            v.clear_saved_site(cx);
                                        }
                                    })),
                            ),
                    )
                })
                .child(feedback)
                .child(
                    Button::new("submit")
                        .primary()
                        .h(px(50.))
                        .rounded(px(14.))
                        .text_size(px(16.))
                        .label(if origin.is_some() {
                            "登录"
                        } else {
                            "设置登录站点"
                        })
                        .disabled(self.busy())
                        .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
                );
            if self.restore_retry && self.settings.remember_login {
                card = card.child(
                    Button::new("restore-login")
                        .label("重试上次登录")
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| v.resume_login(cx))),
                );
            }
            if self.providers.is_empty() {
                card = card.child(
                    Button::new("discover")
                        .ghost()
                        .h(px(34.))
                        .icon(Glyph::ExternalLink)
                        .label("浏览器或 SSO 登录")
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
            .w_full()
            .min_h_full()
            .flex_none()
            .py_4()
            .child(card)
    }
}

// Logical pixels. Keep the 1 px rail separator in the rail itself so the
// header, virtualized rows and hero all share the same horizontal origin.
pub(super) const RAIL_WIDTH: f32 = 249.;

impl Render for Desktop {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.live.viewing() {
            return v_flex()
                .size_full()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|v, event, w, cx| v.live_key_down(event, w, cx)))
                .on_key_up(cx.listener(|v, event, _, cx| v.live_key_up(event, cx)))
                .on_modifiers_changed(cx.listener(|v, event, _, _| v.live_modifiers(event)))
                .child(self.live_screen(w, cx));
        }
        self.details.fit_height(w.viewport_size().height);
        let compact = w.viewport_size().width < px(960.);
        let mut content = v_flex().bg(rgb(PAPER)).flex_1().min_w_0().h_full();
        let signed_in = self.session.is_some();
        let inset = if compact { 22. } else { 40. };
        content = content
            .pt(px(19.))
            .rounded_tl(px(7.))
            .border_l_1()
            .border_t_1()
            .border_color(rgb(0xe8edf0));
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
            Page::Recent => self.recent_page(cx),
            Page::Assist => self.assist_page(cx),
            Page::Settings => self.settings_page(cx),
            Page::Displays => self.displays_page(cx),
        };
        let current = match self.page {
            // Settings animates just the active tab body, so its buttons stay still.
            Page::Settings => current.into_any_element(),
            Page::Device => {
                let device = self
                    .directory
                    .selected()
                    .and_then(|d| d.row_id)
                    .unwrap_or(0);
                reveal(
                    current,
                    ("device-page", device as usize),
                    self.settings.reduce_motion,
                )
            }
            _ => reveal(
                current,
                ("page", self.page as usize),
                self.settings.reduce_motion,
            ),
        };
        let viewport = v_flex()
            .flex_1()
            .min_h_0()
            .pl(px(inset - 1.))
            .pr(px(inset))
            .pb_6();
        let panel = if matches!(
            self.page,
            Page::Directory | Page::Favorites | Page::Settings
        ) {
            viewport.child(current).into_any_element()
        } else {
            viewport
                .id(("panel-scroll", self.page as usize))
                .overflow_y_scroll()
                .child(current)
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(rgb(RAIL))
            .text_size(px(14.))
            .text_color(rgb(INK))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(|v, event: &KeyDownEvent, w, cx| {
                if v.chrome.menu_open() {
                    return;
                }
                if v.page == Page::Settings && event.keystroke.key == "escape" {
                    v.close_settings(w, cx);
                    cx.stop_propagation();
                    return;
                }
                if let Some(page) = v.settings.handle_key(event)
                    && (v.session.is_some() || page == Page::Settings)
                {
                    v.go(page, cx);
                    cx.stop_propagation();
                }
            }))
            .child(self.title_bar(w, cx))
            .when(self.live.banner_visible(), |root| root.child(self.live_banner(cx)))
            .when(self.transfer.busy(), |root| {
                root.child(self.transfer_banner(cx))
            })
            .when(self.catalog.offer().is_some(), |root| {
                root.child(self.catalog_banner(cx))
            })
            .when(self.power.busy(), |root| root.child(self.power_banner(cx)))
            .child(
                h_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .when(signed_in, |row| row.child(self.sidebar(compact, cx)))
                    .child(content.child(panel)),
            )
    }
}
