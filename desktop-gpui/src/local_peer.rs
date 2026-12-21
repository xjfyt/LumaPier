//! The signed-in installation gets its ID from the server. A computer name is
//! presentation data and can be shared by multiple devices on the same account.
use super::*;
use component::{
    Disableable, IconName as Glyph,
    button::{Button, ButtonVariants},
    h_flex,
    switch::Switch,
};
use gpui_kit::prelude::*;

const HOST_SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

impl Desktop {
    pub(super) fn local_device_id(&self) -> Option<&str> {
        if self.live.id.is_empty() {
            self.local_peer.as_ref().map(|device| device.id.as_str())
        } else {
            Some(self.live.id.as_str())
        }
    }

    pub(super) fn is_local_id(&self, id: &str, _cx: &Context<Self>) -> bool {
        let id = id.trim();
        !id.is_empty()
            && (self.live.id == id || self.local_peer.as_ref().is_some_and(|d| d.id == id))
    }

    pub(super) fn local_status(&self) -> &'static str {
        if !self.live.ready {
            return if self.live.status.is_empty() {
                "连接中"
            } else {
                "连接异常"
            };
        }
        if !HOST_SUPPORTED {
            "仅可主控"
        } else if self.live.allow {
            "同账号免确认"
        } else {
            "连接需确认"
        }
    }

    pub(super) fn copy_local_button(&self, key: &'static str, cx: &Context<Self>) -> Button {
        Button::new(key)
            .ghost()
            .icon(Glyph::Copy)
            .label("复制 ID")
            .disabled(self.local_device_id().is_none())
            .on_click(cx.listener(|v, _, _, cx| {
                if let Some(id) = v.local_device_id() {
                    cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()));
                    v.notice = "本机 ID 已复制".into();
                    cx.notify();
                }
            }))
    }

    pub(super) fn local_peer_setting(&self, cx: &Context<Self>) -> Div {
        if !HOST_SUPPORTED {
            return settings::item(
                Glyph::Info,
                "仅可发起连接",
                "目前仅 Windows 和 macOS 可以接收远程协助。",
                div(),
            );
        }
        let enabled = self.live.allow;
        let name = "允许同账号免确认连接本机";
        let control = h_flex()
            .flex_none()
            .gap_2()
            .child(if enabled { "开" } else { "关" })
            .child(
                Switch::new("allow-account-control")
                    .accessibility_label(name)
                    .checked(enabled)
                    .disabled(self.live.engaged() || (!enabled && !self.live.ready))
                    .color(rgb(ui::BLUE))
                    .on_click(cx.listener(|v, checked: &bool, _, cx| {
                        if !v.live.engaged() && v.session.is_some() && (v.live.ready || !*checked) {
                            // Do not write this grant to disk or reuse it across logins.
                            v.live.allow = *checked;
                            cx.notify();
                        }
                    })),
            );
        settings::item(
            Glyph::CircleCheck,
            name,
            "本次登录允许同账号直接观看和控制本机。其他账号仍需确认。",
            control,
        )
    }
}
