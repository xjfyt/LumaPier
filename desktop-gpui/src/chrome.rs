//! One draggable title bar. Only activity from the current account lives here.
use super::{Desktop, Device, Page};
use crate::ui::{BLUE, DIVIDER, INK, RAIL, hint};
use gpui_kit::{
    component::{
        Disableable, Icon,
        button::{Button, ButtonVariants},
        h_flex,
        popover::Popover,
        v_flex,
    },
    prelude::*,
    *,
};
use gpui_kit_assets::IconName as Glyph;
use std::collections::{HashMap, VecDeque};

#[cfg(not(windows))]
use gpui_kit::component::TitleBar;

const TITLE_HEIGHT: f32 = 48.;
const TOOL_SIZE: f32 = 36.;
const TOOL_ICON: f32 = 20.;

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
    pub(super) fn menu_open(&self) -> bool {
        self.open.is_some()
    }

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

pub(super) const HELP_URL: &str = "https://github.com/xjfyt/LumaPier/issues";
pub(super) const RELEASES_URL: &str = "https://github.com/xjfyt/LumaPier/releases";

// The component bundle only ships a subset of the Lucide catalog.
gpui_kit_assets::icon_assets!(
    MenuAssets,
    [
        Clock,
        UsersRound,
        LogOut,
        Monitor,
        CircleUserRound,
        LockKeyhole,
        UserRound,
        MessageCircleQuestionMark,
        CirclePlus,
        CircleArrowUp
    ]
);

pub(super) fn extra_icon(glyph: Glyph) -> Icon {
    match MenuAssets.load(&glyph.path()) {
        Ok(Some(data)) => Icon::default().data(&data),
        _ => Icon::new(glyph),
    }
}

// GPUI Kit centers its inner label independently of the outer button. The
// full-width row owns both columns, even when labels have different lengths.
pub(super) fn action(id: &'static str, label: &'static str, icon: impl Into<Icon>) -> Button {
    Button::new(id)
        .ghost()
        .w_full()
        .h(px(32.))
        .px(px(8.))
        .rounded(px(6.))
        .accessibility_label(label)
        .child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .text_size(px(14.))
                .child(icon.into().size(px(17.)))
                .child(div().flex_1().min_w_0().truncate().child(label)),
        )
}

pub(super) fn divider() -> Div {
    div().h(px(1.)).my(px(4.)).mx(px(6.)).bg(rgb(DIVIDER))
}

pub(super) const TWO_SCREENS: &[u8] =
    br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
<g fill="none" stroke="black" stroke-linejoin="round" stroke-width="1.55">
<rect x="2" y="8" width="15" height="12" rx="2.5"/>
<path d="M6 8V6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-3m-5-6h2v2"/>
</g>
</svg>"#;

impl Desktop {
    fn title_tool(&self, id: &'static str, label: &'static str) -> Button {
        Button::new(id)
            .ghost()
            .size(px(TOOL_SIZE))
            .p_0()
            .rounded(px(10.))
            .accessibility_label(label)
            // Avoid overlapping the expanded menu with a delayed tooltip.
            .when(!self.chrome.menu_open(), |button| button.tooltip(label))
    }

    fn external_action(
        &self,
        id: &'static str,
        label: &'static str,
        icon: Glyph,
        url: &'static str,
        cx: &Context<Self>,
    ) -> Button {
        action(id, label, extra_icon(icon)).on_click(cx.listener(move |v, _, _, cx| {
            v.chrome.dismiss();
            cx.notify();
            cx.open_url(url);
        }))
    }

    fn tools_menu(&self, menu: Menu, cx: &Context<Self>) -> Popover {
        let mut items = v_flex().w(px(192.)).text_size(px(14.)).text_color(rgb(INK));
        let trigger = match menu {
            Menu::Changes => {
                items = items.w(px(280.)).child(
                    div()
                        .px(px(8.))
                        .py_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("设备动态"),
                );
                if self.chrome.changes.is_empty() {
                    items = items.child(hint("暂无设备变动").px(px(8.)).pb_2());
                } else {
                    items = items.children(
                        self.chrome
                            .changes
                            .iter()
                            .map(|text| hint(text.clone()).px(px(8.)).py_1()),
                    );
                }
                items = items.child(divider()).child(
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
                self.title_tool(
                    "change-log",
                    if self.chrome.unread {
                        "设备动态，有新动态"
                    } else {
                        "设备动态"
                    },
                )
                .child(
                    h_flex()
                        .size(px(TOOL_SIZE))
                        .justify_center()
                        .relative()
                        .child(Icon::new(Glyph::Bell).size(px(TOOL_ICON)))
                        .when(self.chrome.unread, |s| {
                            s.child(
                                div()
                                    .absolute()
                                    .size(px(7.))
                                    .right(px(5.))
                                    .top(px(5.))
                                    .rounded_full()
                                    .bg(rgb(0xe5484d)),
                            )
                        }),
                )
            }
            Menu::User => {
                if let Some(session) = &self.session {
                    items = items
                        .child(
                            div()
                                .px(px(8.))
                                .py_2()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(session.username.clone()),
                        )
                        .child(divider())
                        .child(
                            action("host", "本机设备", extra_icon(Glyph::Monitor))
                                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Local, cx))),
                        )
                        .child(
                            action("sessions", "登录设备", extra_icon(Glyph::CircleUserRound))
                                .disabled(self.busy())
                                .on_click(cx.listener(|v, _, _, cx| v.go(Page::Sessions, cx))),
                        )
                        .child(divider())
                        .child(
                            action("logout", "退出登录", extra_icon(Glyph::LogOut))
                                .on_click(cx.listener(|v, _, _, cx| v.logout(cx))),
                        );
                }
                self.title_tool("user-menu", "我的账号")
                    .child(extra_icon(Glyph::UserRound).size(px(TOOL_ICON)))
            }
            Menu::More => {
                if self.session.is_some() {
                    items = items.child(
                        action("lock", "安全锁定", extra_icon(Glyph::LockKeyhole))
                            .on_click(cx.listener(|v, _, _, cx| v.lock(cx))),
                    );
                }
                items = items.child(self.external_action(
                    "help",
                    "帮助与反馈",
                    Glyph::MessageCircleQuestionMark,
                    HELP_URL,
                    cx,
                ));
                if self.session.is_some() {
                    items = items
                        .child(
                            action("guide", "如何添加设备", extra_icon(Glyph::CirclePlus))
                                .on_click(cx.listener(|v, _, w, cx| v.add_device_guide(w, cx))),
                        )
                        .child(
                            action(
                                "refresh",
                                if self.page == Page::Sessions {
                                    "刷新登录设备"
                                } else {
                                    "刷新设备"
                                },
                                Glyph::RefreshCw,
                            )
                            .disabled(self.busy())
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.chrome.dismiss();
                                v.refresh(cx);
                            })),
                        );
                }
                items = items
                    .child(divider())
                    .child(
                        action("preferences", "设置", Glyph::Settings)
                            .on_click(cx.listener(|v, _, _, cx| v.go(Page::Settings, cx))),
                    )
                    .child(
                        action("network", "网络设置", Glyph::Globe)
                            .on_click(cx.listener(|v, _, _, cx| v.open_network(cx))),
                    )
                    .child(divider())
                    .child(
                        self.external_action(
                            "about",
                            "关于",
                            Glyph::Info,
                            "https://github.com/xjfyt/LumaPier",
                            cx,
                        )
                        .child(
                            hint(concat!("v", env!("CARGO_PKG_VERSION")))
                                .flex_none()
                                .text_size(px(12.)),
                        ),
                    )
                    .child(self.external_action(
                        "releases",
                        "检查更新",
                        Glyph::CircleArrowUp,
                        RELEASES_URL,
                        cx,
                    ));
                self.title_tool("main-menu", "菜单")
                    .child(Icon::new(Glyph::Menu).size(px(TOOL_ICON)))
            }
        };
        let id = match menu {
            Menu::Changes => "activity",
            Menu::User => "account",
            Menu::More => "more",
        };
        // The kit animates the popup surface once per open and uses the
        // app reduce-motion flag. Keep the menu contents on that same clock.
        Popover::new(id)
            .anchor(Anchor::TopRight)
            .p(px(5.))
            .offset(px(6.))
            .rounded(px(10.))
            .trigger(trigger)
            .open(self.chrome.open == Some(menu))
            .on_open_change(cx.listener(move |v, open: &bool, _, cx| {
                v.chrome.toggle(menu, *open);
                cx.notify();
            }))
            .child(items)
    }
    pub(super) fn title_bar(&self, _w: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let controls = h_flex()
            .id("title-tools")
            .h_full()
            .flex_none()
            .tab_group()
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
                self.title_tool("displays", "显示器布局")
                    .child(svg().data(TWO_SCREENS).size(px(TOOL_ICON)).text_color(rgb(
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
            .when(!cfg!(target_os = "macos"), |s| {
                s.child(div().w(px(1.)).h(px(18.)).mx(px(8.)).bg(rgb(DIVIDER)))
            });
        let identity = h_flex()
            .min_w_0()
            .gap(px(8.))
            .child(img(self.logo.clone()).size(px(20.)).flex_none())
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child("LumaPier"),
            );
        #[cfg(windows)]
        {
            h_flex()
                .flex_none()
                .h(px(TITLE_HEIGHT))
                .bg(rgb(RAIL))
                .border_b_1()
                .border_color(rgb(DIVIDER))
                .pl(px(16.))
                .child(
                    h_flex()
                        .h_full()
                        .flex_1()
                        .min_w_0()
                        .justify_between()
                        .window_control_area(WindowControlArea::Drag)
                        .child(identity)
                        .child(controls),
                )
                .child(self.caption_controls(_w, cx, None))
        }
        #[cfg(not(windows))]
        TitleBar::new()
            .h(px(TITLE_HEIGHT))
            .bg(rgb(RAIL))
            .border_b_1()
            .border_color(rgb(DIVIDER))
            .pl(px(if cfg!(target_os = "macos") { 82. } else { 16. }))
            .child(identity)
            .child(controls)
    }

    // GPUI's Win32 non-client hit test uses the last mouse event and is
    // bypassed in fullscreen. A close action must work even if the first
    // event over X is the button press itself. Leave native snap intact.
    #[cfg(windows)]
    pub(crate) fn caption_controls(
        &self,
        w: &Window,
        cx: &Context<Self>,
        session: Option<&'static str>,
    ) -> impl IntoElement + use<> {
        use gpui_kit::component::TITLE_BAR_HEIGHT;
        let fullscreen = w.is_fullscreen();
        // Don't attach floating tooltips to buttons that may disappear
        // asynchronously while the pointer remains stationary.
        let control = |id: &'static str, icon: Glyph, label: &'static str| {
            Button::new(id)
                .ghost()
                .w(TITLE_BAR_HEIGHT)
                .h_full()
                .p_0()
                .rounded_none()
                .icon(icon)
                .accessibility_label(label)
        };
        let minimize = control("caption-minimize", Glyph::WindowMinimize, "最小化")
            .when(!fullscreen, |b| {
                b.window_control_area(WindowControlArea::Min)
            })
            .when(fullscreen, |b| b.on_click(|_, w, _| w.minimize_window()));
        let resize = if fullscreen {
            control("caption-restore", Glyph::WindowRestore, "退出全屏").on_click(cx.listener(
                |v, _, w, cx| {
                    if v.live.viewing() {
                        v.show_center(false, w, cx);
                    }
                    if w.is_fullscreen() {
                        w.toggle_fullscreen();
                    }
                },
            ))
        } else {
            let (icon, label) = if w.is_maximized() {
                (Glyph::WindowRestore, "还原")
            } else {
                (Glyph::WindowMaximize, "最大化")
            };
            control("caption-zoom", icon, label).window_control_area(WindowControlArea::Max)
        };
        let (id, label) = match session {
            Some(label) => ("live-close", label),
            None => ("desktop-close", "关闭"),
        };
        let close =
            control(id, Glyph::WindowClose, label).on_click(cx.listener(move |v, _, w, cx| {
                cx.stop_propagation();
                // A disconnect between press and release must not close
                // the newly restored device list.
                if session.is_some() == v.live.viewing() && crate::resident::should_close(v, w, cx)
                {
                    w.remove_window();
                }
            }));
        h_flex()
            .h_full()
            .flex_none()
            .child(minimize)
            .child(resize)
            .child(close)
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
        AnyWindowHandle, AppContext, Entity, HeadlessAppContext, InputEvent, KeyUpEvent, Keystroke,
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent,
        point, px, size,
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

    fn press(cx: &mut HeadlessAppContext, h: AnyWindowHandle, key: &str) {
        cx.update_window(h, |_, window, cx| {
            let keystroke = Keystroke::parse(key).unwrap();
            window.dispatch_keystroke(keystroke.clone(), cx);
            window.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
        })
        .unwrap();
        draw(cx, h);
    }

    fn desktop_window(
        width: f32,
        height: f32,
    ) -> (HeadlessAppContext, AnyWindowHandle, Entity<Desktop>) {
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        cx.update(crate::ui::apply_theme);
        let mut desktop = None;
        let h: AnyWindowHandle = cx
            .open_window(size(px(width), px(height)), |w, cx| {
                let app = cx.new(|cx| Desktop::new(w, cx));
                desktop = Some(app.clone());
                cx.new(|cx| gpui_base::Root::new(app, w, cx))
            })
            .unwrap()
            .into();
        (cx, h, desktop.unwrap())
    }

    #[test]
    fn assist_choices_only_fill_a_current_matching_device_before_mode_selection() {
        for width in [740., 920.] {
            let (mut cx, h, app) = desktop_window(width, 560.);
            cx.update_window(h, |_, w, cx| {
                app.update(cx, |v, cx| {
                    v.session = Some(account::fixture_session());
                    v.settings.reduce_motion = true;
                    v.settings.remember_devices = true;
                    v.directory_pending = false;
                    v.live.ready = true;
                    v.live.id = "7230000000".into();
                    let mut devices = vec![
                        account::fixture("1234567890", "其他设备", "Windows", Some(true)),
                        account::fixture("7230000000", "本机", "Windows", Some(true)),
                        account::fixture("7231111111", "离线", "Windows", Some(false)),
                        account::fixture("7232222222", "仅主控", "Linux", Some(true)),
                        account::fixture("7233333333", "同名电脑", "macOS", Some(true)),
                        account::fixture("7234444444", "同名电脑", "Windows", Some(true)),
                    ];
                    for (index, peer) in devices.iter_mut().enumerate() {
                        peer.row_id = Some(index as i32 + 1);
                        peer.favorite = Some(true);
                    }
                    v.directory.replace(devices);
                    v.recent.sync(v.session.as_ref(), &v.directory);
                    v.note_opened("7234444444", Some(6), crate::Target::Watch);
                    v.go(Page::Assist, cx);
                    v.remote
                        .update(cx, |input, cx| input.set_value("723", w, cx));
                });
            })
            .unwrap();
            draw(&mut cx, h);
            click(&mut cx, h, width - 160., 334.);
            press(&mut cx, h, "escape");
            cx.update(|cx| assert_eq!(app.read(cx).remote.read(cx).value().as_str(), "723"));
            click(&mut cx, h, width - 160., 334.);
            if width == 740. {
                press(&mut cx, h, "down");
                press(&mut cx, h, "enter");
            } else {
                click(&mut cx, h, width - 190., 266.);
                click(&mut cx, h, width - 190., 266.);
            }
            press(&mut cx, h, "enter");
            cx.update(|cx| {
                let v = app.read(cx);
                assert_eq!(v.remote.read(cx).value().as_str(), "723 444 4444");
                assert!(v.notice.is_empty() && !v.live.engaged());
                assert_eq!(v.recent.len_for_test(), 1);
            });
            // A re-bound ID must not be filled from an already open menu.
            cx.update_window(h, |_, w, cx| {
                app.read(cx)
                    .remote
                    .clone()
                    .update(cx, |input, cx| input.set_value("723", w, cx));
            })
            .unwrap();
            draw(&mut cx, h);
            click(&mut cx, h, width - 160., 334.);
            press(&mut cx, h, "down");
            cx.update(|cx| {
                app.update(cx, |v, _| {
                    let peer = v
                        .directory
                        .devices
                        .iter_mut()
                        .find(|d| d.id == "7234444444")
                        .unwrap();
                    peer.row_id = Some(7);
                });
            });
            press(&mut cx, h, "enter");
            cx.update(|cx| {
                let v = app.read(cx);
                assert_eq!(v.remote.read(cx).value().as_str(), "723");
                assert!(v.notice.contains("重新选择") && !v.live.engaged());
            });
        }
    }

    #[test]
    fn assist_choice_stays_bound_until_the_user_edits_the_id() {
        let (mut cx, h, app) = desktop_window(740., 560.);
        let mut peer = account::fixture("7234444444", "工作站", "Windows", Some(true));
        peer.favorite = Some(true);
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                v.session = Some(account::fixture_session());
                v.settings.reduce_motion = true;
                v.directory_pending = false;
                v.live.ready = true;
                v.directory.replace(vec![peer.clone()]);
                v.go(Page::Assist, cx);
            });
        });
        draw(&mut cx, h);
        click(&mut cx, h, 580., 334.);
        press(&mut cx, h, "down");
        press(&mut cx, h, "enter");
        cx.update_window(h, |_, w, cx| {
            app.update(cx, |v, cx| {
                assert_eq!(v.remote.read(cx).value().as_str(), "723 444 4444");
                v.directory.replace(vec![]);
                v.launch(crate::Target::Watch, cx);
                assert!(v.notice.contains("重新选择") && !v.live.engaged());
                peer.row_id = Some(2);
                v.directory.replace(vec![peer]);
                v.notice.clear();
                v.launch(crate::Target::Web, cx);
                assert!(v.notice.contains("重新选择") && !v.live.engaged());
                v.remote
                    .update(cx, |field, cx| field.replace_all("8240000000", w, cx));
            });
        })
        .unwrap();
        draw(&mut cx, h);
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                assert_eq!(v.remote.read(cx).value().as_str(), "824 000 0000");
                // The manually entered ID can reach the disconnected test transport.
                v.launch(crate::Target::Watch, cx);
                assert!(v.notice.contains("实时通道"));
            });
        });
    }

    #[test]
    fn assist_enter_validates_without_dialling_before_explicit_mode_selection() {
        let (mut cx, h, app) = desktop_window(740., 560.);
        cx.update_window(h, |_, w, cx| {
            app.update(cx, |v, cx| {
                v.session = Some(account::fixture_session());
                v.settings.reduce_motion = true;
                // A dial attempt would fail immediately because there is no live link.
                v.live.ready = true;
                v.go(Page::Assist, cx);
                v.remote.update(cx, |input, cx| {
                    input.set_value("723 456 7890", w, cx);
                    input.focus(w, cx);
                });
            });
        })
        .unwrap();
        draw(&mut cx, h);
        press(&mut cx, h, "enter");
        press(&mut cx, h, "enter");
        cx.update(|cx| assert!(app.read(cx).notice.is_empty()));
        press(&mut cx, h, "tab");
        press(&mut cx, h, "enter");
        cx.update(|cx| assert!(app.read(cx).notice.contains("实时通道")));
    }

    fn device_list_window(
        width: f32,
        page: Page,
    ) -> (HeadlessAppContext, AnyWindowHandle, Entity<Desktop>) {
        let (mut cx, h, app) = desktop_window(width, 560.);
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                v.session = Some(account::fixture_session());
                v.settings.reduce_motion = true;
                v.directory_pending = false;
                let name = "很长的工作站名称".repeat(8);
                let mut offline = account::fixture("2234567890", "工作站", "Windows", Some(false));
                offline.row_id = Some(2);
                v.directory.replace(vec![
                    account::fixture("1234567890", &name, "Windows", Some(true)),
                    offline,
                ]);
                v.directory.selected = Some("2234567890".into());
                if page == Page::Recent {
                    v.settings.remember_devices = true;
                    v.recent.sync(v.session.as_ref(), &v.directory);
                    v.note_opened("1234567890", Some(1), crate::Target::Watch);
                    v.live.ready = true;
                }
                v.go(page, cx);
            });
        });
        draw(&mut cx, h);
        (cx, h, app)
    }

    #[test]
    fn directory_star_and_watch_are_independent_of_selection() {
        for width in [740., 920.] {
            let (mut cx, h, app) = device_list_window(width, Page::Directory);
            // Only a marked-ready fixture can reach the disconnected test transport.
            click(&mut cx, h, width - 234., 260.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Directory));
            click(&mut cx, h, width - 100., 260.);
            cx.update(|cx| {
                app.update(cx, |v, cx| {
                    assert!(v.page == Page::Directory);
                    assert_eq!(v.directory.matching("", true), [0]);
                    assert_eq!(v.directory.selected.as_deref(), Some("2234567890"));
                    v.live.ready = true;
                    v.go(Page::Favorites, cx);
                });
            });
            draw(&mut cx, h);
            click(&mut cx, h, width - 234., 196.);
            cx.update(|cx| {
                app.update(cx, |v, cx| {
                    assert!(v.page == Page::Device && v.notice.contains("实时通道"));
                    assert_eq!(v.directory.selected.as_deref(), Some("1234567890"));
                    v.go(Page::Favorites, cx);
                });
            });
            draw(&mut cx, h);
            click(&mut cx, h, width - 100., 196.);
            cx.update(|cx| {
                let v = app.read(cx);
                assert!(v.page == Page::Favorites && v.directory.matching("", true).is_empty());
            });
        }
    }

    #[test]
    fn recent_name_only_selects_and_mode_button_launches() {
        for width in [740., 920.] {
            let (mut cx, h, app) = device_list_window(width, Page::Recent);
            click(&mut cx, h, width - 60., 74.);
            click(&mut cx, h, width - 120., 178.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Recent));
            press(&mut cx, h, "escape");
            click(&mut cx, h, 360., 178.);
            cx.update(|cx| {
                app.update(cx, |v, cx| {
                    assert!(v.page == Page::Device && v.notice.is_empty());
                    v.go(Page::Recent, cx);
                });
            });
            draw(&mut cx, h);
            click(&mut cx, h, width - 120., 178.);
            cx.update(|cx| {
                let v = app.read(cx);
                assert!(v.page == Page::Device && v.notice.contains("实时通道"));
                assert_eq!(v.recent.len_for_test(), 1);
            });
        }
    }

    #[test]
    fn repeated_clicks_and_escape_leave_recent_records_until_explicit_confirmation() {
        for width in [740., 920.] {
            let (mut cx, h, app) = desktop_window(width, 560.);
            cx.update(|cx| {
                app.update(cx, |v, cx| {
                    v.session = Some(account::fixture_session());
                    v.settings.reduce_motion = true;
                    v.settings.remember_devices = true;
                    v.directory_pending = false;
                    v.directory.replace(vec![account::fixture(
                        "1234567890",
                        "工作站",
                        "Windows",
                        Some(true),
                    )]);
                    v.recent.sync(v.session.as_ref(), &v.directory);
                    v.note_opened("1234567890", Some(1), crate::Target::Watch);
                    v.go(Page::Recent, cx);
                });
            });
            draw(&mut cx, h);
            let clear = width - 60.;
            let confirm = width - 200.;
            click(&mut cx, h, clear, 74.);
            click(&mut cx, h, clear, 74.);
            cx.update(|cx| assert_eq!(app.read(cx).recent.len_for_test(), 1));
            click(&mut cx, h, clear, 74.);
            press(&mut cx, h, "escape");
            click(&mut cx, h, confirm, 74.);
            cx.update(|cx| assert_eq!(app.read(cx).recent.len_for_test(), 1));
            click(&mut cx, h, clear, 74.);
            click(&mut cx, h, confirm, 74.);
            cx.update(|cx| assert_eq!(app.read(cx).recent.len_for_test(), 0));
        }
    }

    #[test]
    fn find_shortcut_focuses_search_without_launching_or_changing_tabs() {
        for page in [Page::Directory, Page::Favorites] {
            let (mut cx, h, app) = device_list_window(740., page);
            cx.update_window(h, |_, w, cx| {
                let focus = app.read(cx).focus.clone();
                w.focus(&focus, cx);
            })
            .unwrap();
            draw(&mut cx, h);
            press(&mut cx, h, "ctrl-f");
            cx.update_window(h, |_, w, cx| {
                app.update(cx, |v, cx| {
                    v.search
                        .update(cx, |input, cx| input.set_value("123 4", w, cx));
                });
            })
            .unwrap();
            draw(&mut cx, h);
            press(&mut cx, h, "ctrl-f");
            press(&mut cx, h, "enter");
            cx.update(|cx| {
                let view = app.read(cx);
                assert_eq!(view.search.read(cx).value().as_str(), "123 4");
                assert!(view.page == page);
                assert_eq!(view.directory.selected.as_deref(), Some("2234567890"));
            });
            press(&mut cx, h, "escape");
            cx.update(|cx| {
                let view = app.read(cx);
                assert!(view.search.read(cx).value().is_empty());
                assert!(view.page == page);
            });
        }
    }

    #[test]
    fn escape_closes_compact_directory_search_without_resetting_online_filter() {
        let (mut cx, h, app) = desktop_window(740., 560.);
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                v.session = Some(account::fixture_session());
                v.settings.reduce_motion = true;
                v.directory_pending = false;
                v.online_only = true;
                v.go(Page::Directory, cx);
            });
        });
        draw(&mut cx, h);
        click(&mut cx, h, 618., 74.);
        cx.update_window(h, |_, w, cx| {
            app.update(cx, |v, cx| {
                v.search
                    .update(cx, |input, cx| input.set_value("查找设备", w, cx));
            });
        })
        .unwrap();
        draw(&mut cx, h);
        press(&mut cx, h, "escape");
        cx.update(|cx| {
            let view = app.read(cx);
            assert!(view.search.read(cx).value().is_empty());
            assert!(view.online_only && view.page == Page::Directory);
        });
    }

    #[test]
    fn rail_keeps_its_hit_area_and_footer_while_the_device_list_scrolls() {
        for width in [740., 1000.] {
            let (mut cx, h, app) = desktop_window(width, 560.);
            cx.update(|cx| {
                app.update(cx, |v, cx| {
                    v.session = Some(account::fixture_session());
                    v.local_name = "工作站名称很长需要省略".repeat(8);
                    v.settings.reduce_motion = true;
                    v.directory.devices = (1..=8)
                        .map(|id| {
                            account::fixture(&id.to_string(), "工作站", "Windows", Some(true))
                        })
                        .collect();
                    v.go(Page::Directory, cx);
                });
            });
            draw(&mut cx, h);
            // The 8px gutter lies outside the clickable area on both widths.
            click(&mut cx, h, 244., 111.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Directory));
            click(&mut cx, h, 236., 111.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Local));
            click(&mut cx, h, 220., 76.);
            cx.update(|cx| assert!(!app.read(cx).devices_expanded));
            // Keyboard activation must preserve focus across collapse.
            press(&mut cx, h, "space");
            cx.update(|cx| assert!(app.read(cx).devices_expanded));
            cx.update_window(h, |_, window, cx| {
                window.dispatch_event(
                    ScrollWheelEvent {
                        position: point(px(100.), px(220.)),
                        delta: ScrollDelta::Pixels(point(px(0.), px(-800.))),
                        ..Default::default()
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
            draw(&mut cx, h);
            click(&mut cx, h, 100., 476.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Recent));
            click(&mut cx, h, 236., 531.);
            cx.update(|cx| assert!(app.read(cx).page == Page::Settings));
        }
    }

    #[test]
    fn tools_and_aligned_navigation_respond_to_pointer_input() {
        let (mut cx, h, app) = desktop_window(920., 680.);
        draw(&mut cx, h);
        click(&mut cx, h, 783., 24.);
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
        click(&mut cx, h, 711., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::Changes)));
        click(&mut cx, h, 747., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::User)));
        click(&mut cx, h, 675., 24.);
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
        click(&mut cx, h, 783., 24.);
        cx.update(|cx| assert_eq!(app.read(cx).chrome.open, Some(Menu::More)));
        // Escape dismisses the menu before the settings page underneath.
        press(&mut cx, h, "escape");
        cx.update(|cx| {
            assert!(!app.read(cx).chrome.menu_open());
            assert!(app.read(cx).page == Page::Settings);
        });
        click(&mut cx, h, 783., 24.);
        // The icon and the far edge of a menu row have the same click target.
        click(&mut cx, h, 620., 133.);
        cx.update(|cx| {
            assert!(app.read(cx).page == Page::Directory);
            assert!(app.read(cx).chrome.open.is_none());
        });
        click(&mut cx, h, 747., 24.);
        click(&mut cx, h, 745., 112.);
        cx.update(|cx| {
            assert!(app.read(cx).page == Page::Local);
            assert!(app.read(cx).chrome.open.is_none());
        });
        click(&mut cx, h, 580., 314.);
        cx.update(|cx| assert!(app.read(cx).page == Page::Local));
        click(&mut cx, h, 507., 405.);
        cx.update(|cx| assert!(app.read(cx).page == Page::Recent));

        // Changing the preference also stops the kit's own popup animation.
        // A closed group must leave no stale targets above the next section.
        cx.update(|cx| {
            app.update(cx, |v, cx| {
                v.change_preference(cx, |s| s.reduce_motion = true)
            });
            assert!(cx.reduce_motion());
        });
        draw(&mut cx, h);
        click(&mut cx, h, 52., 74.);
        cx.update(|cx| assert!(!app.read(cx).devices_expanded));
        click(&mut cx, h, 52., 154.);
        cx.update(|cx| assert!(app.read(cx).page == Page::Assist));
        click(&mut cx, h, 52., 74.);
        click(&mut cx, h, 52., 154.);
        cx.update(|cx| {
            assert!(app.read(cx).page == Page::Directory);
            app.update(cx, |v, cx| {
                v.change_preference(cx, |s| s.reduce_motion = false)
            });
            assert!(!cx.reduce_motion());
        });
    }

    #[test]
    #[ignore = "需要本机 GPU 和中文字体，不连接服务器"]
    fn toolbar_screens() {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
            || {
                gpui_wgpu::WgpuHeadlessRenderer::new()
                    .map(|r| Some(Box::new(r) as Box<dyn gpui_kit::PlatformHeadlessRenderer>))
            },
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        cx.update(crate::ui::apply_theme);
        let h: AnyWindowHandle = cx
            .open_window(size(px(920.), px(680.)), |w, cx| {
                let app = cx.new(|cx| {
                    let mut v = Desktop::new(w, cx);
                    v.session = Some(account::fixture_session());
                    v.local_name = "本机工作站".into();
                    v.settings.reduce_motion = true;
                    v.go(Page::Local, cx);
                    v
                });
                cx.new(|cx| gpui_base::Root::new(app, w, cx))
            })
            .unwrap()
            .into();
        let out = std::env::temp_dir().join(format!("lumapier-tools-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&out).unwrap();
        println!("工具栏预览 {}", out.display());
        draw(&mut cx, h);
        for (x, name) in [(783., "menu"), (747., "user"), (711., "activity")] {
            click(&mut cx, h, x, 24.);
            for _ in 0..6 {
                cx.advance_clock(std::time::Duration::from_millis(100));
                draw(&mut cx, h);
            }
            let shot = cx.capture_screenshot(h).unwrap();
            let preview = image::imageops::thumbnail(&shot, 920, 680);
            preview.save(out.join(format!("{name}.png"))).unwrap();
            // Exercise the actual asset bundle and layout. Blank icons or centered
            // button labels leave one of these two left-aligned columns empty.
            let (icon_x, rows): (u32, &[u32]) = match name {
                "menu" => (620, &[70, 102, 134, 166, 207, 239, 280, 312]),
                "user" => (584, &[116, 148, 189]),
                _ => (460, &[146]),
            };
            for &y in rows {
                for x in [icon_x, icon_x + 25] {
                    let ink = (x - 9..x + 9).any(|u| {
                        (y - 10..y + 10).any(|v| {
                            let pixel = preview.get_pixel(u, v);
                            pixel[0] < 145 && pixel[1] < 145 && pixel[2] < 145
                        })
                    });
                    assert!(ink, "{name} menu column at ({x}, {y}) is blank");
                }
            }
        }
    }
}
