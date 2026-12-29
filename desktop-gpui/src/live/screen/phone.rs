//! The Android host accepts three navigation keys and a single touch stream.
//! Put shortcuts in the letterbox, never over the phone's tappable area.
use super::*;
use crate::live::MediaPath;

pub(super) const PHONE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g stroke="black" stroke-width="1.8" fill="none" stroke-linecap="round"><rect x="5.5" y="2.5" width="13" height="19" rx="2.5"/><path d="M10.5 18.5h3"/></g></svg>"#;

#[derive(Clone, Copy)]
pub(super) struct Action {
    pub key: &'static str,
    pub shortcut: &'static str,
    pub label: &'static str,
    pub icon: &'static [u8],
}

pub(super) const ACTIONS: [Action; 3] = [
    Action {
        key: "escape",
        shortcut: "Esc",
        label: "返回",
        icon: br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M15 4l-8 8 8 8" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none"/></svg>"#,
    },
    Action {
        key: "home",
        shortcut: "Home",
        label: "主页",
        icon: br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" stroke="black" stroke-width="2" fill="none"/></svg>"#,
    },
    Action {
        key: "end",
        shortcut: "End",
        label: "最近任务",
        icon: br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="4" y="4" width="16" height="16" rx="4" stroke="black" stroke-width="2" fill="none"/></svg>"#,
    },
];

pub(super) fn navigation_key(key: &str) -> bool {
    ACTIONS.iter().any(|a| a.key == key)
}

impl Desktop {
    pub(super) fn phone_orientation(&self) -> &'static str {
        let Some(frame) = &self.live.image else {
            return "手机";
        };
        let size = frame.size(0);
        if size.width.0 < size.height.0 {
            "手机 · 竖屏"
        } else {
            "手机 · 横屏"
        }
    }

    pub(super) fn phone_route_note(&self) -> Option<&'static str> {
        if !self.live.android_host() || !self.live.same {
            return None;
        }
        let stats = &self.live.stats;
        if !self.live.mobile.mobile_lan {
            Some("请将手机和电脑升级到支持手机直连的版本，再重新连接。")
        } else if stats.negotiating {
            Some("正在优先尝试局域网直连，未连通时使用服务器中转。")
        } else if stats.path == MediaPath::Relay {
            Some("请检查两端是否在同一局域网。重新连接手机时可重试直连。")
        } else {
            None
        }
    }

    pub(super) fn phone_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if !self.live.android_host()
            || !self.live.input_permitted()
            || self.live.controls.paused
            || self.live.image.is_none()
            || !self.active
            || self.live.controls.handle.dragging()
        {
            return;
        }
        self.show_center(false, w, cx);
        self.send_key(action.key, true, false);
        self.send_key(action.key, false, false);
    }

    pub(super) fn phone_dock(&self, w: &Window, bar: f32, cx: &Context<Self>) -> Option<Div> {
        if !self.live.android_host()
            || !self.live.input_permitted()
            || self.live.controls.paused
            || self.live.controls.menu
            || self.live.controls.scale != Scale::Fit
        {
            return None;
        }
        let source = self.live.image.as_ref()?.size(0);
        let mut view = w.viewport_size();
        view.height -= px(bar);
        if source.width.0 >= source.height.0 || view.height < px(220.) {
            return None;
        }
        let picture = ObjectFit::Contain.get_bounds(Bounds::new(Point::default(), view), source);
        let left = picture.right() + px(14.);
        if left + px(76.) > view.width {
            return None;
        }
        let mut top = (view.height - px(178.)) / 2.;
        if self.live.controls.diagnostics
            && !self.live.controls.diagnostics_collapsed
            && left + px(272.) > view.width
        {
            top = top.min(view.height - px(408.));
            if top < px(16.) {
                return None;
            }
        }
        Some(
            v_flex()
                .absolute()
                .left(left)
                .top(top)
                .rounded(px(14.))
                .bg(rgba(0x233044f5))
                .border_1()
                .border_color(rgba(0xffffff16))
                .p(px(4.))
                .occlude()
                .children(ACTIONS.into_iter().enumerate().map(|(i, action)| {
                    v_flex()
                        .id(("phone-shortcut", i))
                        .role(Role::Button)
                        .aria_label(action.label)
                        .aria_keyshortcuts(action.shortcut)
                        .w(px(56.))
                        .h(px(56.))
                        .items_center()
                        .justify_center()
                        .gap(px(3.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(rgb(0xe9f0fa))
                        .hover(|b| b.bg(rgba(0xffffff18)))
                        .active(|b| b.bg(rgb(crate::ui::BLUE)).text_color(white()))
                        .child(svg().data(action.icon).size(px(18.)).text_color(white()))
                        .child(action.label)
                        .on_click(cx.listener(move |v, _, w, cx| v.phone_action(action, w, cx)))
                })),
        )
    }
}
