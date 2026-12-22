//! Power is a request between two idle installations. The requesting peer
//! cannot click the local approval or send any input while it is pending.
use super::{Desktop, Page, account, known_apps};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        h_flex,
    },
    prelude::*,
    *,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Action {
    Restart,
    Shutdown,
}
impl Action {
    fn label(self) -> &'static str {
        if self == Self::Restart {
            "重启"
        } else {
            "关机"
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Event {
    #[serde(rename = "power_offer")]
    Offer {
        sid: String,
        id: String,
        peer: String,
        action: Action,
    },
    #[serde(rename = "power_waiting")]
    Waiting { sid: String },
    #[serde(rename = "power_ended")]
    Ended { sid: Option<String>, reason: String },
}

#[derive(Default)]
pub(super) enum Power {
    #[default]
    Idle,
    Confirm {
        id: String,
        peer: String,
        action: Action,
    },
    Waiting {
        sid: Option<String>,
    },
    Incoming {
        sid: String,
        peer: String,
        action: Action,
    },
    Approved {
        sid: String,
        action: Action,
    },
    Closing {
        sid: String,
    },
}
impl Power {
    pub(super) fn busy(&self) -> bool {
        !matches!(self, Self::Idle)
    }
    fn matches(&self, id: Option<&str>) -> bool {
        match self {
            Self::Waiting { sid } => sid.as_deref() == id,
            Self::Incoming { sid, .. } | Self::Approved { sid, .. } | Self::Closing { sid } => {
                Some(sid.as_str()) == id
            }
            _ => false,
        }
    }
}

impl Desktop {
    pub(super) fn ask_power(&mut self, restart: bool, cx: &mut Context<Self>) {
        if let Some((id, peer)) = self.selected_for_tool(true, cx) {
            let action = if restart {
                Action::Restart
            } else {
                Action::Shutdown
            };
            self.power = Power::Confirm { id, peer, action };
            cx.notify();
        }
    }
    fn request_power(&mut self, cx: &mut Context<Self>) {
        let Power::Confirm { id, action, .. } = &self.power else {
            return;
        };
        if self.page == Page::Device
            && !self.live.engaged()
            && !self.transfer.busy()
            && self
                .directory
                .selected()
                .is_some_and(|d| d.id == *id && d.online == Some(true))
            && self.transfer_send(json!({"type":"power_request","id":id,"action":action}))
        {
            self.power = Power::Waiting { sid: None };
        } else {
            self.notice = "设备已变化，请重新选择".into();
            self.power = Power::Idle;
        }
        cx.notify();
    }

    pub(super) fn receive_power(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Offer {
                sid,
                id,
                peer,
                action,
            } => {
                if self.task_busy()
                    || self.live.engaged()
                    || !self.live.ready
                    || !self.live.tools
                    || self.session.is_none()
                    || !cfg!(any(windows, target_os = "macos"))
                    || self.is_local_id(&id, cx)
                    || !account::valid_id(&id)
                    || uuid::Uuid::parse_str(&sid).is_err()
                {
                    self.transfer_send(json!({"type":"power_end","sid":sid}));
                    return;
                }
                self.power = Power::Incoming {
                    sid,
                    peer: format!("{} · {}", peer.chars().take(16).collect::<String>(), id),
                    action,
                };
                self.foreground(cx);
            }
            Event::Waiting { sid } => {
                if matches!(self.power, Power::Waiting { sid: None }) {
                    self.power = Power::Waiting { sid: Some(sid) };
                } else if !self.power.matches(Some(&sid)) {
                    self.transfer_send(json!({"type":"power_end","sid":sid}));
                }
            }
            Event::Ended { sid, reason } if self.power.matches(sid.as_deref()) => {
                let old = std::mem::take(&mut self.power);
                self.notice = match (old, reason.as_str()) {
                    (Power::Approved { action, .. }, "completed")
                        if self.active
                            && self.live.ready
                            && self.session.is_some()
                            && !self.live.engaged()
                            && !self.transfer.busy() =>
                    {
                        known_apps::confirm_power(action == Action::Restart)
                            .err()
                            .unwrap_or_else(|| {
                                format!("请在系统窗口中选择并确认{}", action.label())
                            })
                    }
                    (Power::Waiting { sid: Some(_) }, "completed") => {
                        "对方已同意，请等待对方在系统窗口确认".into()
                    }
                    (Power::Closing { .. }, _) => "请求已取消".into(),
                    (_, "timeout") => "等待确认超时".into(),
                    (_, "declined") => "对方未接受请求".into(),
                    (_, "busy") => "对方正在使用其他功能，请稍后重试".into(),
                    _ => "请求未完成，请确认设备在线并已升级".into(),
                };
            }
            _ => return,
        }
        cx.notify();
    }

    fn decide_power(&mut self, id: &str, allow: bool, cx: &mut Context<Self>) {
        if !self.power.matches(Some(id)) {
            return;
        }
        if let Power::Incoming { action, .. } = &self.power
            && allow
            && self.active
            && !self.live.engaged()
            && !self.transfer.busy()
            && self.session.is_some()
        {
            if self.transfer_send(json!({"type":"power_result","sid":id,"ok":true})) {
                self.power = Power::Approved {
                    sid: id.into(),
                    action: *action,
                };
            }
        } else if self.transfer_send(json!({"type":"power_end","sid":id})) {
            self.power = Power::Closing { sid: id.into() };
        } else {
            self.power = Power::Idle;
        }
        cx.notify();
    }
    pub(crate) fn power_banner(&self, cx: &Context<Self>) -> Div {
        let row = h_flex()
            .w_full()
            .flex_none()
            .px_4()
            .py_3()
            .gap_2()
            .bg(rgb(0xfff3dd))
            .text_color(rgb(0x804515));
        let caption = |text: String| div().flex_1().min_w_0().child(text);
        match &self.power {
            Power::Confirm { peer, action, .. } => row
                .child(caption(format!(
                    "请求「{}」{}？需要对方在电脑前确认。",
                    peer.chars().take(20).collect::<String>(),
                    action.label()
                )))
                .child(
                    Button::new("cancel-power")
                        .label("取消")
                        .on_click(cx.listener(|v, _, _, cx| {
                            if matches!(v.power, Power::Confirm { .. }) {
                                v.power = Power::Idle;
                                cx.notify();
                            }
                        })),
                )
                .child(
                    Button::new("request-power")
                        .primary()
                        .label("发送请求")
                        .on_click(cx.listener(|v, _, _, cx| v.request_power(cx))),
                ),
            Power::Incoming { sid, peer, action } => {
                let accept = sid.clone();
                let reject = sid.clone();
                row.child(caption(format!(
                    "{peer} 请求{}本机。请先保存工作，同意后将打开系统确认窗口。",
                    action.label()
                )))
                .child(
                    Button::new("decline-power").label("拒绝").on_click(
                        cx.listener(move |v, _, _, cx| v.decide_power(&reject, false, cx)),
                    ),
                )
                .child(
                    Button::new("agree-power")
                        .label("同意并打开系统窗口")
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.decide_power(&accept, true, cx)),
                        ),
                )
            }
            Power::Waiting { sid: Some(sid) } => {
                let key = sid.clone();
                row.child(caption("等待对方确认…".into())).child(
                    Button::new("withdraw-power")
                        .label("撤回")
                        .on_click(cx.listener(move |v, _, _, cx| v.decide_power(&key, false, cx))),
                )
            }
            _ => row.child("正在处理请求…"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, Power};
    #[test]
    fn power_requires_matching_request_and_cannot_carry_custom_actions() {
        let power = Power::Waiting {
            sid: Some("current".into()),
        };
        assert!(
            !power.matches(None) && !power.matches(Some("past")) && power.matches(Some("current"))
        );
        assert!(!Power::Idle.matches(None));
        assert!(
            serde_json::from_str::<Event>(
                r#"{"type":"power_offer","sid":"test","id":"test","peer":"name","action":"custom"}"#
            )
            .is_err()
        );
    }
}
