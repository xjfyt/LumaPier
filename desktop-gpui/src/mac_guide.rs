//! Mac hosts check grants without prompting. Only a local button click can
//! request access. Returning to the window refreshes the two checks separately.
use super::*;
use crate::{
    permissions::{Permission, Status},
    ui::{BLUE, LINE, glyph, hint},
};
use component::{
    IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex, v_flex,
};
use gpui_kit::prelude::*;

impl Status {
    pub(super) fn missing(self) -> Option<&'static str> {
        match (self.supported, self.screen, self.control) {
            (false, ..) => Some("这台 Mac 仅可发起连接"),
            (_, false, _) => Some("待允许录屏"),
            (_, true, false) => Some("仅可观看"),
            _ => None,
        }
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
                .gap_2()
                .px_3()
                .py_2()
                .mb_3()
                .rounded_md()
                .bg(rgb(0xe9f2ff))
                .child(glyph(Glyph::Info, BLUE))
                .child(hint(note).flex_1().min_w_0())
                .child(
                    Button::new("open-mac-permissions")
                        .label("Mac 权限")
                        .on_click(cx.listener(|v, _, _, cx| v.open_security(cx))),
                ),
        )
    }

    pub(super) fn permission_panel(&self, p: Status, cx: &Context<Self>) -> Div {
        let mut panel = v_flex()
            .flex_none()
            .gap_2()
            .p_4()
            .bg(white())
            .border_1()
            .border_color(rgb(LINE))
            .rounded_md()
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .child("Mac 权限"),
                    )
                    .child(
                        Button::new("mac-recheck")
                            .ghost()
                            .icon(Glyph::RefreshCw)
                            .label("重新检测")
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.mac_access = permissions::status();
                                v.notice.clear();
                                cx.notify();
                            })),
                    ),
            );
        if !p.supported {
            return panel.child(hint(
                "本机可以连接其他设备。要让其他设备连接本机，请升级到 macOS 12.3 或更高版本。",
            ));
        }
        if !p.installed && p.missing().is_some() {
            panel = panel.child(
                hint("请先将 LumaPier 拖入「应用程序」，退出后从那里重新打开，再授权。")
                    .text_color(rgb(0x96540d)),
            )
        }
        panel = panel.child(hint(format!("{}。只连接其他设备时无需授权。", p.pane())));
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
                "允许对方操作键盘和鼠标",
            ),
        ] {
            let action = if granted {
                div()
                    .text_color(rgb(0x078156))
                    .child("已允许")
                    .into_any_element()
            } else {
                Button::new(id)
                    .label("去授权")
                    .accessibility_label(format!("允许{}", p.label(kind)))
                    .when(kind == Permission::Screen || p.screen, |b| b.primary())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.notice = permissions::request(kind).err().unwrap_or_default();
                        v.mac_access = permissions::status();
                        cx.notify();
                    }))
                    .into_any_element()
            };
            panel = panel.child(
                h_flex()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .pt_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(p.label(kind))
                            .child(hint(note)),
                    )
                    .child(action),
            );
        }
        if p.missing().is_some() {
            panel=panel.child(v_flex().p_3().rounded_md().gap_2().bg(rgb(0xf2f7fc))
                .child(h_flex().justify_between().child("列表中没有 LumaPier？")
                    .child(Button::new("mac-reveal").label("在访达中显示")
                        .on_click(cx.listener(|v,_,_,cx|{
                            v.notice=permissions::reveal().err().unwrap_or_default();
                            cx.notify();
                        }))))
                .child(hint("点权限列表下方的「＋」，从「应用程序」选择 LumaPier.app，点「打开」并开启开关。"))
                .child(hint("按系统提示退出并重新打开。若升级后仍未生效，请核对列表中的应用位置并重新添加。")));
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::Status;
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
