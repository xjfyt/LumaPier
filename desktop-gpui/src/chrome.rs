//! One draggable title bar. Only activity from the current account lives here.
use super::{Desktop, Device, Page};
use crate::ui::{BLUE, INK, LINE, RAIL, glyph, hint};
use gpui_kit::{
    component::{
        Disableable, IconName as Glyph, TitleBar,
        button::{Button, ButtonVariants},
        h_flex,
        popover::Popover,
        v_flex,
    },
    prelude::*,
    *,
};
use std::collections::{HashMap, VecDeque};

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
enum Menu {
    Changes,
    User,
    More,
}

#[derive(Default)]
pub(super) struct Chrome {
    open: Option<Menu>,
    changes: VecDeque<String>,
    initialized: bool,
    unread: bool,
}

impl Chrome {
    pub(super) fn dismiss(&mut self) {
        self.open = None;
    }
    fn toggle(&mut self, menu: Menu, open: bool) {
        if open {
            self.open = Some(menu);
            if menu == Menu::Changes {
                self.unread = false;
            }
        } else if self.open == Some(menu) {
            self.dismiss();
        }
    }

    pub(super) fn observe(&mut self, before: &[Device], after: &[Device]) {
        if !self.initialized {
            self.initialized = true;
            return;
        }
        let mut known: HashMap<_, _> = before
            .iter()
            .map(|d| ((d.id.as_str(), d.row_id), d.online))
            .collect();
        let (mut added, mut online, mut offline) = (0, 0, 0);
        for d in after {
            match (known.remove(&(d.id.as_str(), d.row_id)), d.online) {
                (None, _) => added += 1,
                (Some(Some(false)), Some(true)) => online += 1,
                (Some(Some(true)), Some(false)) => offline += 1,
                _ => {}
            }
        }
        let updates = [
            (added, "新增"),
            (known.len(), "移出"),
            (online, "上线"),
            (offline, "离线"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, t)| format!("{t} {n} 台"))
        .collect::<Vec<_>>();
        if !updates.is_empty() {
            self.changes.push_front(format!(
                "{}   {}",
                chrono::Local::now().format("%H:%M"),
                updates.join(" · ")
            ));
            self.changes.truncate(6);
            self.unread = self.open != Some(Menu::Changes);
        }
    }
}

fn action(id: &'static str, label: &'static str, icon: Glyph) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon)
        .label(label)
        .justify_start()
        .w_full()
}

fn tool(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .size(px(36.))
        .tooltip(label)
        .accessibility_label(label)
}

const TWO_SCREENS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
<g fill="none" stroke="black" stroke-linejoin="round" stroke-width="1.55">
<rect x="2" y="8" width="15" height="12" rx="2.5"/>
<path d="M6 8V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-3m-5-6h2v2"/>
</g>
</svg>"#;

impl Desktop {
    fn tools_menu(&self, menu: Menu, cx: &Context<Self>) -> Popover {
        let mut items = v_flex()
            .gap_1()
            .min_w(px(172.))
            .text_size(px(14.))
            .text_color(rgb(INK));
        let trigger = match menu {
            Menu::Changes => {
                items = items.w(px(280.)).gap_2().child(
                    div()
                        .px_2()
                        .py_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("设备动态"),
                );
                if self.chrome.changes.is_empty() {
                    items = items.child(hint("本次登录后暂无设备变动").px_2().py_3());
                } else {
                    items = items.children(
                        self.chrome
                            .changes
                            .iter()
                            .map(|text| hint(text.clone()).px_2()),
                    );
                }
                items = items.child(
                    action("sync-directory", "刷新设备", Glyph::RefreshCw)
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.chrome.dismiss();
                            if v.page == Page::Sessions {
                                v.go(Page::Directory, cx);
                            }
                            v.refresh(cx);
                        })),
                );
                tool("change-log", "设备动态").child(
                    div()
                        .relative()
                        .child(glyph(Glyph::Bell, INK))
                        .when(self.chrome.unread, |s| {
                            s.child(
                                div()
                                    .absolute()
                                    .size(px(7.))
                                    .right_0()
                                    .top_0()
                                    .rounded_full()
                                    .bg(rgb(BLUE)),
                            )
                        }),
                )
            }
            Menu::User => {
                if let Some(session) = &self.session {
                    items = items
                        .max_w(px(242.))
                        .child(
                            div()
                                .px_3()
                                .py_2()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(session.username.clone()),
                        )
                        .child(div().h(px(1.)).bg(rgb(LINE)))
                        .child(
                            action("host", "本机设备", Glyph::LayoutDashboard)
                                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Local, cx))),
                        )
                        .child(
                            action("sessions", "登录设备", Glyph::CircleUser)
                                .disabled(self.busy())
                                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
                        )
                        .child(
                            action("logout", "退出登录", Glyph::ExternalLink)
                                .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
                        );
                }
                tool("user-menu", "我的账号").child(glyph(Glyph::User, INK))
            }
            Menu::More => {
                if self.session.is_some() {
                    items = items
                        .child(
                            action("guide", "添加设备", Glyph::Plus)
                                .on_click(cx.listener(|v, _, w, cx| v.add_device_guide(w, cx))),
                        )
                        .child(
                            action("refresh", "刷新", Glyph::RefreshCw)
                                .disabled(self.busy())
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.chrome.dismiss();
                                    v.refresh(cx);
                                })),
                        );
                }
                items = items
                    .child(
                        action("preferences", "设置", Glyph::Settings)
                            .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
                    )
                    .child(
                        action("network", "网络设置", Glyph::Globe)
                            .on_click(cx.listener(|v, _, _, cx| v.open_network(cx))),
                    );
                tool("main-menu", "菜单").child(glyph(Glyph::Menu, INK))
            }
        };
        let id = match menu {
            Menu::Changes => "activity",
            Menu::User => "account",
            Menu::More => "more",
        };
        Popover::new(id)
            .anchor(Anchor::TopRight)
            .trigger(trigger)
            .open(self.chrome.open == Some(menu))
            .on_open_change(cx.listener(move |v, open: &bool, _, cx| {
                v.chrome.toggle(menu, *open);
                cx.notify();
            }))
            .child(items)
    }

    pub(super) fn title_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let controls = h_flex()
            .id("title-tools")
            .h_full()
            .gap(px(10.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(self.session.is_none() && self.page != Page::Login, |s| {
                s.child(
                    Button::new("back-login")
                        .ghost()
                        .icon(Glyph::ArrowLeft)
                        .label("返回登录")
                        .on_click(cx.listener(|v, _, w, cx| v.return_to_login(w, cx))),
                )
            })
            .child(
                tool("displays", "无线副屏")
                    .child(svg().data(TWO_SCREENS).size(px(19.)).text_color(rgb(
                        if self.page == Page::Displays {
                            BLUE
                        } else {
                            INK
                        },
                    )))
                    .on_click(cx.listener(|v, _, _, cx| v.go(Page::Displays, cx))),
            )
            .when(self.session.is_some(), |s| {
                s.child(self.tools_menu(Menu::Changes, cx))
                    .child(self.tools_menu(Menu::User, cx))
            })
            .child(self.tools_menu(Menu::More, cx))
            .child(div().w(px(1.)).h(px(20.)).mr_2().bg(rgb(0xd9e1e7)));
        TitleBar::new()
            .h(px(48.))
            .bg(rgb(RAIL))
            .border_color(rgb(RAIL))
            .pl(px(if cfg!(target_os = "macos") { 82. } else { 16. }))
            .child(
                h_flex()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(19.)))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("LumaPier"),
                    ),
            )
            .child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::{Chrome, Menu};
    use crate::account::fixture;
    #[test]
    fn activity_is_bounded_and_ignores_initial_sync_and_unknown_status() {
        let d = fixture("23", "工作站", "Windows", Some(true));
        let mut view = Chrome::default();
        let one = std::slice::from_ref(&d);
        view.observe(&[], one);
        let mut changed = d.clone();
        changed.online = None;
        view.observe(one, &[changed]);
        assert!(view.changes.is_empty());
        for _ in 0..12 {
            view.observe(one, &[]);
        }
        assert!(view.unread);
        assert_eq!(view.changes.len(), 6);
        view.toggle(Menu::Changes, true);
        assert!(!view.unread);
        view.toggle(Menu::User, true);
        view.toggle(Menu::Changes, false);
        assert_eq!(view.open, Some(Menu::User));
    }
}

#[cfg(all(test, target_os = "windows"))]
mod click_tests {
    use super::Menu;
    use crate::{Desktop, Page, account};
    use gpui_kit::{
        AnyWindowHandle, AppContext, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent,
        MouseMoveEvent, MouseUpEvent, point, px, size,
    };
    use std::sync::Arc;

    fn draw(cx: &mut HeadlessAppContext, h: AnyWindowHandle) {
        cx.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        cx.run_until_parked();
    }

    fn click(cx: &mut HeadlessAppContext, h: AnyWindowHandle, x: f32, y: f32) {
        let position = point(px(x), px(y));
        let button = MouseButton::Left;
        for event in [
            MouseMoveEvent {
                position,
                modifiers: Default::default(),
                pressed_button: None,
            }
            .to_platform_input(),
            MouseDownEvent {
                position,
                button,
                click_count: 1,
                first_mouse: false,
                modifiers: Default::default(),
            }
            .to_platform_input(),
            MouseUpEvent {
                position,
                button,
                click_count: 1,
                modifiers: Default::default(),
            }
            .to_platform_input(),
        ] {
            cx.update_window(h, |_, window, cx| {
                window.dispatch_event(event, cx);
            })
            .unwrap();
            draw(cx, h);
        }
    }

    #[test]
    fn tools_and_aligned_navigation_respond_to_pointer_input() {
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        cx.update(crate::ui::apply_theme);
        let mut desktop = None;
        let h: AnyWindowHandle = cx
            .open_window(size(px(920.), px(680.)), |w, cx| {
                let app = cx.new(|cx| Desktop::new(w, cx));
                desktop = Some(app.clone());
                cx.new(|cx| gpui_base::Root::new(app, w, cx))
            })
            .unwrap()
            .into();
        let app = desktop.unwrap();
        draw(&mut cx, h);
        click(&mut cx, h, 781., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::More)));
        click(&mut cx, h, 200., 200.);
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                assert!(v.chrome.open.is_none());
                v.session = Some(account::fixture_session());
                v.go(Page::Directory, cx);
            })
        });
        draw(&mut cx, h);
        click(&mut cx, h, 688., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::Changes)));
        click(&mut cx, h, 740., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::User)));
        click(&mut cx, h, 644., 24.);
        cx.update(|cx| assert!(app.read(cx).page == Page::Displays));
        for (y, page) in [
            (114., Page::Local),
            (154., Page::Directory),
            (234., Page::Assist),
            (274., Page::Favorites),
            (314., Page::Recent),
            (652., Page::Settings),
        ] {
            click(&mut cx, h, 52., y);
            cx.update(|cx| assert!(app.read(cx).page == page, "row at {y}"));
        }
    }
}
