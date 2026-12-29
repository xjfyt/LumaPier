use super::*;
use crate::ui::{DIVIDER, title};
use component::{
    Sizable,
    menu::{DropdownMenu, PopupMenuItem},
};

const INCOMPLETE: &str = "请输入对方的 10 位设备 ID";
const INVALID: &str = "设备 ID 应为 10 位数字，首位不能是 0";
const CONTROLLER: &str = "该设备目前只能发起连接，无法接受协助";
const OFFLINE: &str = "对方设备已离线，请在对方上线后刷新状态";
const UNVERIFIED: &str = "暂时无法确认设备状态，请刷新后再试";
const NO_ID: &str = "剪贴板中没有有效的 10 位设备 ID";
const CHANGED: &str = "设备信息已变化，请重新选择";

// Preserve an invalid paste verbatim. Silently dropping letters or truncating
// extra digits could turn an unrelated string into another device's ID.
fn digits(raw: &str) -> Result<String, &'static str> {
    let mut id = String::with_capacity(10);
    let mut bytes = raw.trim().bytes().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'0'..=b'9' if id.len() < 10 => id.push(char::from(byte)),
            b' ' => {}
            b'-' if matches!(id.len(), 3 | 6) && bytes.peek().is_some_and(u8::is_ascii_digit) => {}
            _ => return Err(INVALID),
        }
    }
    if id.starts_with('0') {
        return Err(INVALID);
    }
    Ok(id)
}

pub(super) fn grouped(id: &str) -> String {
    let mut display = String::with_capacity(12);
    for (i, digit) in id.chars().enumerate() {
        if matches!(i, 3 | 6) {
            display.push(' ');
        }
        display.push(digit);
    }
    display
}

impl Desktop {
    pub(crate) fn observe_assist_id(
        remote: &Entity<InputState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(remote, window, |v, input, event: &InputEvent, w, cx| {
            if v.page != Page::Assist {
                return;
            }
            if matches!(event, InputEvent::PressEnter { .. }) && !v.busy() {
                // Enter validates the ID. The next stop is the mode group, never a call.
                match v.assist_target(cx) {
                    Ok(_) => w.focus_next(cx),
                    Err(INCOMPLETE) if input.read(cx).value().is_empty() => {
                        v.notice = INCOMPLETE.into();
                        cx.notify();
                    }
                    _ => {}
                }
                return;
            }
            if !matches!(event, InputEvent::Change | InputEvent::Blur) {
                return;
            }
            let state = input.read(cx);
            let raw = state.value();
            let parsed = digits(&raw);
            // Regrouping the same digits must not discard the chosen device's identity.
            if matches!(event, InputEvent::Change)
                && v.assist_choice
                    .as_ref()
                    .is_some_and(|(id, _)| parsed.as_ref() != Ok(id))
            {
                v.assist_choice = None;
            }
            // set_value moves the caret to the end. Let native editing handle
            // selection and backspace inside the number, regroup on blur.
            if (matches!(event, InputEvent::Blur)
                || (state.cursor() == raw.len() && state.selected_range().is_empty()))
                && let Ok(id) = parsed
                && !id.is_empty()
            {
                let display = grouped(&id);
                if display != raw.as_str() {
                    input.update(cx, |state, cx| state.set_value(display, w, cx));
                }
            }
            if matches!(event, InputEvent::Change)
                && matches!(
                    v.notice.as_str(),
                    INVALID
                        | INCOMPLETE
                        | LOCAL_TARGET
                        | CONTROLLER
                        | OFFLINE
                        | UNVERIFIED
                        | NO_ID
                        | CHANGED
                )
            {
                v.notice.clear();
            }
            cx.notify();
        })
        .detach();
    }

    pub(super) fn assist_target(&self, cx: &Context<Self>) -> Result<String, &'static str> {
        let id = digits(&self.remote.read(cx).value())?;
        if !account::valid_id(&id) {
            return Err(INCOMPLETE);
        }
        if self.is_local_id(&id, cx) {
            return Err(LOCAL_TARGET);
        }
        let peer = self.directory.devices.iter().find(|peer| peer.id == id);
        // A directory refresh between choosing a device and choosing a mode
        // must not turn an owned target into an arbitrary ID-only invitation.
        if let Some((chosen, row)) = &self.assist_choice {
            let Some(current) = peer.filter(|d| chosen == &id && d.row_id == Some(*row)) else {
                return Err(CHANGED);
            };
            if current.online.is_none() {
                return Err(UNVERIFIED);
            }
        }
        if let Some(peer) = peer {
            if !peer.can_host() {
                return Err(CONTROLLER);
            }
            if peer.online == Some(false) {
                return Err(OFFLINE);
            }
        }
        if let Some(reason) = self.connection_blocked() {
            return Err(reason);
        }
        Ok(id)
    }

    pub(super) fn paste_assist_id(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Assist || self.busy() || !self.remote.read(cx).value().is_empty() {
            return;
        }
        // Only inspect clipboard text on an explicit click. Never display a
        // fragment of an unrelated clipboard entry or initiate a connection.
        let id = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|raw| raw.len() <= 64)
            .and_then(|raw| digits(&raw).ok())
            .filter(|raw| account::valid_id(raw));
        if let Some(id) = id {
            self.assist_choice = None;
            self.remote.update(cx, |input, cx| {
                input.set_value(grouped(&id), w, cx);
                input.focus(w, cx);
            });
            self.notice.clear();
        } else {
            self.notice = NO_ID.into();
        }
        cx.notify();
    }

    fn assist_choices(&self, cx: &Context<Self>) -> Vec<&Device> {
        let mut choices = Vec::new();
        if self.page != Page::Assist || self.busy() || self.assist_guide {
            return choices;
        }
        let Ok(prefix) = digits(&self.remote.read(cx).value()) else {
            return choices;
        };
        if prefix.len() == 10 {
            return choices;
        }
        // Use the same owned rows as Recent. Never save a manually entered ID.
        for peer in self
            .recent
            .devices(&self.directory)
            .chain(pinned(&self.directory, false))
        {
            if peer.online == Some(true)
                && peer.can_host()
                && peer.row_id.is_some()
                && account::valid_id(&peer.id)
                && peer.id.starts_with(&prefix)
                && !self.is_local_id(&peer.id, cx)
                && !choices.iter().any(|d| d.id == peer.id)
            {
                choices.push(peer);
                if choices.len() == 6 {
                    break;
                }
            }
        }
        choices
    }

    fn choose_assist_id(
        &mut self,
        scope: &str,
        id: &str,
        row: Option<i32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An open menu can outlive a refresh, a transfer or a sign-out.
        if self.page != Page::Assist
            || self.busy()
            || self
                .session
                .as_ref()
                .is_none_or(|s| recent::scope(s) != scope)
        {
            return;
        }
        if self
            .assist_choices(cx)
            .iter()
            .any(|d| d.id == id && d.row_id == row)
        {
            self.assist_choice = row.map(|row| (id.to_owned(), row));
            self.remote.update(cx, |input, cx| {
                input.set_value(grouped(id), w, cx);
                input.focus(w, cx);
            });
            self.notice.clear();
        } else {
            self.notice = CHANGED.into();
        }
        cx.notify();
    }

    fn assist_menu(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let choices = self.assist_choices(cx);
        if choices.is_empty() {
            return None;
        }
        let scope = recent::scope(self.session.as_ref()?);
        let owner = cx.weak_entity();
        let choices: Vec<_> = choices
            .into_iter()
            .map(|d| {
                (
                    d.id.clone(),
                    d.row_id,
                    device_name(d),
                    self.directory.star(d),
                )
            })
            .collect();
        Some(
            Button::new("assist-choices")
                .ghost()
                .h(px(30.))
                .rounded_full()
                .icon(Glyph::ChevronDown)
                .label("常用设备")
                .tooltip("从最近打开和收藏中选择在线设备，仅填入 ID")
                // Open away from the mode buttons so a double click cannot call.
                .dropdown_menu_with_anchor(Anchor::BottomRight, move |mut menu, _, _| {
                    // The first press of ↓ selects row zero, even if it is a heading.
                    menu = menu.min_w(px(288.));
                    for (id, row, name, star) in &choices {
                        let mut short = name.chars().take(10).collect::<String>();
                        if short != *name {
                            short.push('…');
                        }
                        let label = format!("{}   ·   {short}", grouped(id));
                        let icon = if *star {
                            glyph(Glyph::StarFill, 0xe99c17)
                        } else {
                            chrome::extra_icon(Extra::Clock)
                        };
                        let owner = owner.clone();
                        let scope = scope.clone();
                        let (id, row) = (id.clone(), *row);
                        menu = menu.item(PopupMenuItem::new(label).icon(icon).on_click(
                            move |_, w, cx| {
                                let _ = owner.update(cx, |v, cx| {
                                    v.choose_assist_id(&scope, &id, row, w, cx);
                                });
                            },
                        ));
                    }
                    menu
                }),
        )
    }

    fn phone_guide(&self) -> Div {
        let steps = [
            "在 Android 手机上登录与本机相同的账号。",
            "打开「连接电脑」→「允许电脑连接」，保持页面打开。",
            "在下方输入手机 ID，发起请求后在手机上确认。",
        ];
        panel()
            .flex_none()
            .px_6()
            .py_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(platform_icon("Android", false))
                    .child(title("连接 Android 手机")),
            )
            .children(steps.into_iter().enumerate().map(|(i, step)| {
                h_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .justify_center()
                            .size(px(22.))
                            .rounded_full()
                            .flex_none()
                            .bg(rgb(0xedf4ff))
                            .text_color(rgb(0x225cca))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child((i + 1).to_string()),
                    )
                    .child(div().flex_1().min_w_0().text_size(px(13.)).child(step))
            }))
    }

    fn identity_card(&self, cx: &Context<Self>) -> Div {
        let id = self.local_device_id().map(grouped);
        let accepts = cfg!(any(windows, target_os = "macos"));
        let missing = self.mac_access.and_then(permissions::Status::missing);
        let color = if self.live.ready && accepts && missing.is_none() {
            0x087e60
        } else {
            0x86610d
        };
        let header = h_flex()
            .gap_2()
            .child(title("本设备 ID"))
            .child(div().size(px(6.)).rounded_full().bg(rgb(color)))
            .child(hint(self.local_status()).text_color(rgb(color)))
            .child(div().flex_1())
            .when(accepts, |row| {
                row.child(self.access_button("assist-access", cx))
            });
        let info = if !accepts {
            "此设备只能发起连接，暂时无法接收远程协助。"
        } else if missing.is_some() {
            "请在「访问设置」中检查屏幕录制和键鼠控制权限。"
        } else if self.live.allow {
            "同账号电脑可直接连接。手机和其他账号的请求需你确认。"
        } else {
            "仅向信任的人分享 ID。每次连接都需你确认。"
        };
        panel()
            .flex_none()
            .px_6()
            .py_4()
            .gap_3()
            .child(header)
            .child(div().w_full().h(px(1.)).bg(rgb(DIVIDER)))
            .child(
                h_flex()
                    .gap_3()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(32.))
                            .line_height(px(40.))
                            .font_weight(FontWeight::BOLD)
                            .child(id.unwrap_or_else(|| "等待分配".into())),
                    )
                    .child(
                        self.copy_local_button("assist-copy-id", cx)
                            .border_1()
                            .border_color(rgb(crate::ui::LINE))
                            .rounded_full()
                            .px_3(),
                    ),
            )
            .when(!self.live.ready && !self.live.status.is_empty(), |card| {
                card.child(hint(self.live.status.clone()).text_color(rgb(color)))
            })
            .child(hint(info))
    }

    pub(crate) fn assist_page(&self, cx: &Context<Self>) -> Div {
        let target = self.assist_target(cx);
        let disabled = self.busy() || target.is_err();
        let known = target
            .as_ref()
            .ok()
            .and_then(|id| self.directory.devices.iter().find(|peer| peer.id == *id));
        let refresh = matches!(target, Err(OFFLINE | UNVERIFIED))
            || known.is_some_and(|peer| peer.online.is_none());
        let feedback = match target {
            Ok(_) => match known {
                Some(peer) => {
                    let (state, color) = status(peer);
                    h_flex()
                        .gap_2()
                        .child(platform_badge(&peer.platform, peer.online.is_none(), 18.))
                        .child(
                            hint(device_name(peer))
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(INK)),
                        )
                        .child(hint(state).flex_none().text_color(rgb(color)))
                        .when(peer.online.is_some(), |row| {
                            row.child(hint("·  我的设备").flex_none())
                        })
                }
                None => hint("请核对设备 ID。选择「仅观看」不会发送键鼠操作。"),
            },
            Err(INCOMPLETE) if self.remote.read(cx).value().is_empty() => hint(if cfg!(windows) {
                "可连接电脑或同账号的 Android 手机。"
            } else {
                "输入对方的 10 位设备 ID，等待对方确认。"
            }),
            Err(INCOMPLETE) => {
                let count = digits(&self.remote.read(cx).value())
                    .unwrap_or_default()
                    .len();
                hint(format!("还差 {} 位，请补全设备 ID", 10 - count))
            }
            Err(reason) => hint(reason).text_color(rgb(0xaf4828)),
        };
        let input = Input::new(&self.remote)
            .large()
            .rounded(px(10.))
            .bg(rgb(WASH))
            .prefix(glyph(Glyph::Network, BLUE))
            .disabled(self.busy())
            .cleanable(true);
        let actions = h_flex()
            .id("assist-modes")
            .role(Role::Group)
            .aria_label("选择连接方式，按 Tab 选择仅观看或请求控制")
            .tab_index(0)
            .tab_stop(!disabled)
            .rounded(px(10.))
            .focus_visible(|s| s.bg(rgb(0xedf4ff)))
            .gap_2()
            .child(hint("连接方式").pl_2())
            .child(div().flex_1())
            .child(
                Button::new("assist-watch")
                    .h(px(38.))
                    .px_4()
                    .rounded_full()
                    .icon(Glyph::Eye)
                    .label("仅观看")
                    .tooltip("只查看对方的画面")
                    .disabled(disabled)
                    .on_click(cx.listener(|v, _, _, cx| v.launch(Target::Watch, cx))),
            )
            .child(
                Button::new("assist-start")
                    .primary()
                    .h(px(38.))
                    .px_4()
                    .rounded_full()
                    .icon(Glyph::ArrowRight)
                    .label("请求控制")
                    .tooltip("请求查看画面并操作对方设备")
                    .disabled(disabled)
                    .on_click(cx.listener(|v, _, _, cx| v.launch(Target::Web, cx))),
            );
        v_flex()
            .gap_4()
            .flex_none()
            .child(if self.assist_guide {
                self.phone_guide()
            } else {
                self.identity_card(cx)
            })
            .child(
                panel()
                    .flex_none()
                    .px_6()
                    .py_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .child(title("连接其他设备"))
                            .child(div().flex_1())
                            .children(self.assist_menu(cx))
                            .child(if refresh {
                                Button::new("assist-refresh")
                                    .ghost()
                                    .h(px(30.))
                                    .rounded_full()
                                    .label("刷新状态")
                                    .disabled(self.busy() || self.refreshing)
                                    .on_click(cx.listener(|v, _, _, cx| v.refresh(cx)))
                            } else {
                                Button::new("assist-paste")
                                    .ghost()
                                    .h(px(30.))
                                    .rounded_full()
                                    .label("粘贴 ID")
                                    .disabled(
                                        self.busy() || !self.remote.read(cx).value().is_empty(),
                                    )
                                    .tooltip("在空输入框中粘贴完整的设备编号")
                                    .on_click(cx.listener(|v, _, w, cx| v.paste_assist_id(w, cx)))
                            }),
                    )
                    .child(input)
                    .child(feedback)
                    .child(actions),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(hint("从我的设备选择"))
                    .child(div().flex_1())
                    .child(
                        Button::new("assist-devices")
                            .ghost()
                            .icon(Glyph::LayoutDashboard)
                            .label("全部设备")
                            .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
                    )
                    .child(
                        Button::new("assist-stars")
                            .ghost()
                            .icon(Glyph::Star)
                            .label("收藏设备")
                            .on_click(cx.listener(|v, _, _, cx| v.go(Page::Favorites, cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{digits, grouped};

    #[test]
    fn assist_ids_group_for_display_and_keep_the_wire_id() {
        for raw in ["1234567890", " 123 456 7890 ", "123-456-7890"] {
            let id = digits(raw).unwrap();
            assert_eq!(id, "1234567890");
            assert_eq!(grouped(&id), "123 456 7890");
        }
        assert_eq!(grouped("123456"), "123 456");
    }

    #[test]
    fn an_invalid_paste_never_turns_into_a_different_device() {
        for raw in [
            "0123456789",
            "12345678901",
            "123 456 7890 7",
            "123-45-67890",
            "1234567890x",
            "1234567890 / 1234567890",
            "１２３４５６７８９０",
        ] {
            assert!(digits(raw).is_err(), "{raw}");
        }
    }
}
