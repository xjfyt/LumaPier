//! Mac hosts check grants without prompting. Only a local button click can
//! request access. Returning to the window refreshes the two checks separately.
use super::*;
use crate::{
    permissions::{Permission, Status},
    settings::{action, caption, divider, group, item},
    ui::{BLUE, WASH, glyph, hint},
};
use component::{IconName as Glyph, button::ButtonVariants, h_flex, v_flex};
use gpui_kit::prelude::*;

impl Status {
    fn next_permission(self) -> Option<Permission> {
        match (self.supported, self.screen, self.control) {
            (true, false, _) => Some(Permission::Screen),
            (true, true, false) => Some(Permission::Control),
            _ => None,
        }
    }

    pub(super) fn missing(self) -> Option<&'static str> {
        if !self.supported {
            return Some("这台 Mac 仅可发起连接");
        }
        self.next_permission().map(|kind| match kind {
            Permission::Screen => "待允许录屏",
            Permission::Control => "仅可观看",
        })
    }
}

impl Desktop {
    pub(super) fn permission_shortcut(&self, cx: &Context<Self>) -> Option<Div> {
        let p = self.mac_access?;
        p.missing()?;
        let note = if !p.supported {
            "接收远程连接需要 macOS 12.3 或更高版本".to_string()
        } else if !p.screen {
            format!(
                "要让对方看到画面，请允许「{}」",
                p.label(Permission::Screen)
            )
        } else {
            format!(
                "要让对方使用键鼠，请允许「{}」",
                p.label(Permission::Control)
            )
        };
        Some(
            h_flex()
                .gap(px(10.))
                .px(px(14.))
                .py(px(9.))
                .mb(px(12.))
                .rounded(px(12.))
                .bg(rgb(0xe6efff))
                .child(glyph(Glyph::Info, BLUE))
                .child(hint(note).flex_1().min_w_0())
                .child(
                    action("open-mac-permissions", "Mac 权限")
                        .on_click(cx.listener(|v, _, _, cx| v.open_security(cx))),
                ),
        )
    }

    pub(super) fn permission_panel(&self, p: Status, cx: &Context<Self>) -> Div {
        let recheck = action("mac-recheck", "重新检测")
            .ghost()
            .icon(Glyph::RefreshCw)
            .on_click(cx.listener(|v, _, _, cx| {
                v.mac_access = permissions::status();
                v.notice.clear();
                cx.notify();
            }));
        if !p.supported {
            return group().child(item(
                "这台 Mac 仅可发起连接",
                "接收远程连接需要 macOS 12.3 或更高版本。",
                recheck,
            ));
        }
        let pending = p.next_permission();
        let note = if pending.is_some() {
            "仅连接其他设备时无需授权。对方只需观看时，允许录屏即可。".to_string()
        } else {
            format!("可在「{}」更改已授予的权限。", p.pane())
        };
        let mut panel = group().child(item("Mac 权限", note, recheck));
        if let Some(kind) = pending {
            let (step, color) = if p.installed {
                (
                    format!(
                        "前往「{}」，为 LumaPier 开启「{}」。",
                        p.pane(),
                        p.label(kind)
                    ),
                    BLUE,
                )
            } else {
                (
                    "请先将 LumaPier 拖入「应用程序」，退出后从那里重新打开，再授权。".to_string(),
                    0x96540d,
                )
            };
            panel = panel.child(
                h_flex()
                    .mx(px(16.))
                    .mb(px(8.))
                    .px(px(10.))
                    .py(px(9.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(rgb(WASH))
                    .child(glyph(Glyph::Info, color))
                    .child(caption(step).flex_1().min_w_0()),
            );
        }
        for (id, kind, granted, note) in [
            (
                "mac-screen",
                Permission::Screen,
                p.screen,
                "让对方看到本机画面",
            ),
            (
                "mac-control",
                Permission::Control,
                p.control,
                "让对方操作本机键盘和鼠标",
            ),
        ] {
            let control = if granted {
                h_flex()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .text_color(rgb(0x078156))
                    .child(glyph(Glyph::CircleCheck, 0x078156).size(px(16.)))
                    .child("已允许")
                    .into_any_element()
            } else {
                action(id, "去授权")
                    .accessibility_label(format!("允许{}", p.label(kind)))
                    .when(pending == Some(kind), |b| b.primary())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.notice = permissions::request(kind).err().unwrap_or_default();
                        v.mac_access = permissions::status();
                        cx.notify();
                    }))
                    .into_any_element()
            };
            panel = panel
                .child(divider())
                .child(item(p.label(kind), note, control));
        }
        if pending.is_some() {
            panel = panel.child(
                v_flex()
                    .m(px(12.))
                    .p(px(12.))
                    .gap(px(6.))
                    .rounded(px(10.))
                    .bg(rgb(0xf0f5fc))
                    .child(
                        h_flex()
                            .justify_between()
                            .text_size(px(14.))
                            .child("列表中没有 LumaPier？")
                            .child(
                                action("mac-reveal", "在访达中显示")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        v.notice = permissions::reveal().err().unwrap_or_default();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(caption("点权限列表下方的「＋」，从「应用程序」选择 LumaPier.app，点「打开」并开启开关。"))
                    .child(caption("按系统提示退出并重新打开。若升级后仍未生效，请核对列表中的应用位置并重新添加。")),
            );
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{Permission, Status};

    #[test]
    fn permission_guide_prioritizes_screen_and_never_prompts_on_an_unsupported_mac() {
        for control in [false, true] {
            let mut status = Status {
                supported: true,
                control,
                ..Default::default()
            };
            assert_eq!(status.next_permission(), Some(Permission::Screen));
            status.screen = true;
            assert_eq!(
                status.next_permission(),
                (!control).then_some(Permission::Control)
            );
            status.supported = false;
            assert_eq!(status.next_permission(), None);
        }
    }

    #[test]
    fn watching_only_needs_screen_access_and_unsupported_versions_never_claim_ready() {
        let mut mac = Status {
            supported: true,
            major: 27,
            ..Default::default()
        };
        assert_eq!(mac.missing(), Some("待允许录屏"));
        mac.screen = true;
        assert_eq!(mac.missing(), Some("仅可观看"));
        mac.control = true;
        assert!(mac.missing().is_none());
        mac.supported = false;
        assert!(mac.missing().is_some());
    }
}
