//! Remote viewport. Use the image's actual GPUI layout for hit testing, including
//! letterboxing, window decoration and DPI changes. Black bars are not targets.
use super::Input;
use crate::{
    Desktop,
    ui::{INK, LINE, MUTED},
};
use gpui_kit::{
    component::{h_flex, v_flex},
    prelude::*,
    *,
};
use std::{
    cell::Cell,
    collections::HashSet,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Controls {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    keys: HashSet<String>,
    buttons: [bool; 3],
    wheel: f32,
    last_move: Option<Instant>,
    pending: Option<(u16, u16)>,
    flush: Option<Task<()>>,
}

impl Controls {
    fn reset_motion(&mut self) {
        self.pending = None;
        self.flush = None;
        self.last_move = Some(Instant::now());
    }

    fn position(&self, pos: Point<Pixels>, clamp: bool) -> Option<(u16, u16)> {
        let bounds = self.bounds.get();
        if (!clamp && !bounds.contains(&pos))
            || bounds.size.width < px(1.)
            || bounds.size.height < px(1.)
        {
            return None;
        }
        let axis = |offset: Pixels, extent: Pixels| {
            ((offset / (extent - px(1.)).max(px(1.))).clamp(0., 1.) * f32::from(u16::MAX)).round()
                as u16
        };
        let delta = pos - bounds.origin;
        Some((
            axis(delta.x, bounds.size.width),
            axis(delta.y, bounds.size.height),
        ))
    }

    fn scroll(&mut self, delta: ScrollDelta) -> i16 {
        self.wheel += match delta {
            ScrollDelta::Pixels(p) => p.y / px(48.),
            ScrollDelta::Lines(lines) => lines.y / 3.,
        };
        let ticks = self.wheel.trunc().clamp(-10., 10.) as i16;
        self.wheel = self.wheel.fract();
        ticks
    }
}

fn key_name(key: &str) -> Option<(String, bool)> {
    // GPUI can fold shift into the character and clear its modifier bit.
    let shifted = r#"~!@#$%^&*()_+{}|:"<>?"#;
    let plain = r#"`1234567890-=[]\;',./"#;
    if key.len() == 1 {
        if let Some(index) = shifted.find(key) {
            return Some((plain[index..index + 1].into(), true));
        }
        let ch = key.as_bytes()[0];
        if ch.is_ascii_alphanumeric() || plain.contains(key) {
            return Some((key.to_ascii_lowercase(), ch.is_ascii_uppercase()));
        }
    }
    match key {
        "enter" | "space" | "backspace" | "tab" | "escape" | "delete" | "insert" | "home"
        | "end" | "pageup" | "pagedown" | "up" | "down" | "left" | "right" | "f1" | "f2" | "f3"
        | "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f10" | "f11" | "f12" => {
            Some((key.into(), false))
        }
        _ => None,
    }
}

impl Desktop {
    fn can_control(&self) -> bool {
        self.active && !self.live.watch && self.live.image.is_some()
    }

    pub(crate) fn release_live_input(&mut self) {
        let controls = &mut self.live.controls;
        let held = !controls.keys.is_empty() || controls.buttons.contains(&true);
        controls.keys.clear();
        controls.buttons.fill(false);
        controls.wheel = 0.;
        controls.reset_motion();
        if held && !self.live.watch && self.live.image.is_some() {
            self.live.send_input(Input::Release);
        }
    }

    fn send_key(&mut self, key: &str, down: bool, repeat: bool) {
        let keys = &mut self.live.controls.keys;
        let changed = if down {
            keys.insert(key.into())
        } else {
            keys.remove(key)
        };
        if changed || (down && repeat) {
            self.live.send_input(Input::Key {
                key: key.into(),
                down,
            });
        }
    }

    fn sync_modifiers(&mut self, m: Modifiers) {
        for (key, down) in [
            ("shift", m.shift),
            ("control", m.control),
            ("alt", m.alt),
            ("meta", m.platform),
        ] {
            self.send_key(key, down, false);
        }
    }

    pub(crate) fn live_modifiers(&mut self, event: &ModifiersChangedEvent) {
        if self.can_control() {
            self.sync_modifiers(event.modifiers);
        }
    }

    fn live_key(&mut self, stroke: &Keystroke, down: bool, cx: &mut Context<Self>) {
        if self.can_control()
            && let Some((key, shift)) = key_name(&stroke.key)
        {
            let mut modifiers = stroke.modifiers;
            if down {
                modifiers.shift |= shift;
                self.sync_modifiers(modifiers);
            }
            self.send_key(&key, down, true);
            if !down && !shift {
                self.sync_modifiers(modifiers);
            }
            cx.stop_propagation();
        }
    }

    pub(crate) fn live_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        self.live_key(&event.keystroke, true, cx);
    }

    pub(crate) fn live_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        self.live_key(&event.keystroke, false, cx);
    }

    // Collapse bursts without losing the final pointer position. Clicks and
    // scrolls already carry a position and supersede any delayed move.
    fn live_motion(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.can_control() {
            return;
        }
        let controls = &mut self.live.controls;
        let dragging = controls.buttons.contains(&true);
        let Some((x, y)) = controls.position(event.position, dragging) else {
            return;
        };
        let interval = Duration::from_millis(12);
        if let Some(delay) = controls
            .last_move
            .and_then(|last| interval.checked_sub(last.elapsed()))
        {
            controls.pending = Some((x, y));
            if controls.flush.is_none() {
                controls.flush = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(delay).await;
                    let _ = view.update(cx, |v, _| {
                        if v.can_control()
                            && let Some((x, y)) = v.live.controls.pending.take()
                        {
                            v.live.controls.reset_motion();
                            v.live.send_input(Input::Move { x, y });
                        }
                    });
                }));
            }
        } else {
            controls.reset_motion();
            self.live.send_input(Input::Move { x, y });
        }
    }

    fn live_button(&mut self, pos: Point<Pixels>, button: u8, down: bool, modifiers: Modifiers) {
        if !self.can_control() {
            return;
        }
        let controls = &mut self.live.controls;
        let Some((x, y)) = controls.position(pos, !down) else {
            return;
        };
        if controls.buttons[button as usize] == down {
            return;
        }
        controls.buttons[button as usize] = down;
        controls.reset_motion();
        self.sync_modifiers(modifiers);
        self.live.send_input(Input::Button { x, y, button, down });
    }

    fn live_wheel(&mut self, event: &ScrollWheelEvent) {
        if !self.can_control() {
            return;
        }
        let controls = &mut self.live.controls;
        let Some((x, y)) = controls.position(event.position, false) else {
            return;
        };
        let delta = controls.scroll(event.delta);
        if delta != 0 {
            controls.reset_motion();
            self.sync_modifiers(event.modifiers);
            self.live.send_input(Input::Scroll { x, y, delta });
        }
    }

    pub(crate) fn live_screen(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut stage = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(rgb(0x101721))
            .text_color(rgb(0xc3d4ec));
        let label = if let Some(image) = &self.live.image {
            let dimensions = image.size(0);
            let bounds = self.live.controls.bounds.clone();
            stage = stage
                .child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .on_children_prepainted(move |children, _, _| {
                    if let Some(&rect) = children.first() {
                        bounds.set(ObjectFit::Contain.get_bounds(rect, dimensions));
                    }
                });
            if !self.live.watch {
                stage = stage
                    .on_mouse_move(cx.listener(|v, event, _, cx| v.live_motion(event, cx)))
                    .on_scroll_wheel(cx.listener(|v, event, _, _| v.live_wheel(event)));
                for (button, code) in [
                    (MouseButton::Left, 0),
                    (MouseButton::Right, 1),
                    (MouseButton::Middle, 2),
                ] {
                    let release = move |v: &mut Self,
                                        event: &MouseUpEvent,
                                        _: &mut Window,
                                        _: &mut Context<Self>| {
                        v.live_button(event.position, code, false, event.modifiers);
                    };
                    stage = stage
                        .on_mouse_down(
                            button,
                            cx.listener(move |v, event: &MouseDownEvent, window, cx| {
                                window.focus(&v.focus, cx);
                                window.prevent_default();
                                v.live_button(event.position, code, true, event.modifiers);
                            }),
                        )
                        .on_mouse_up(button, cx.listener(release))
                        .on_mouse_up_out(button, cx.listener(release));
                }
            }
            format!("{} × {}", dimensions.width.0, dimensions.height.0)
        } else {
            stage = stage.child("正在等待对方的桌面画面…");
            "连接中".into()
        };
        let mode = if self.live.watch {
            "仅观看"
        } else {
            "远程控制"
        };
        let tools = h_flex()
            .h(px(44.))
            .flex_shrink_0()
            .px_4()
            .gap_3()
            .bg(white())
            .border_t_1()
            .border_color(rgb(LINE))
            .text_size(px(13.))
            .text_color(rgb(INK))
            .child(
                div()
                    .rounded_md()
                    .bg(rgb(0xe7f3ff))
                    .text_color(rgb(0x215ecc))
                    .px_2()
                    .py_1()
                    .child(mode),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.live.peer.clone()),
            )
            .child(div().text_color(rgb(MUTED)).child(label))
            .child(
                div()
                    .id("live-disconnect")
                    .rounded_md()
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .bg(rgb(0xffedef))
                    .text_color(rgb(0xbc2937))
                    .hover(|s| s.bg(rgb(0xffdbdf)))
                    .child("断开连接")
                    .on_click(cx.listener(|v, _, _, cx| v.stop_live(cx))),
            );
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(tools)
            .child(stage)
    }
}

#[cfg(test)]
mod tests {
    use super::{Controls, key_name};
    use gpui_kit::{Bounds, DevicePixels, ObjectFit, point, px, size};

    #[test]
    fn input_uses_only_visible_picture_in_window_coordinates() {
        let controls = Controls::default();
        let rect = Bounds::new(point(px(50.), px(80.)), size(px(800.), px(600.)));
        controls
            .bounds
            .set(ObjectFit::Contain.get_bounds(rect, size(DevicePixels(1600), DevicePixels(900))));
        assert_eq!(controls.position(point(px(50.), px(100.)), false), None);
        assert_eq!(
            controls.position(point(px(50.), px(155.)), false),
            Some((0, 0))
        );
        assert_eq!(
            controls.position(point(px(849.), px(604.)), false),
            Some((65535, 65535))
        );
        assert_eq!(
            controls.position(point(px(901.), px(0.)), true),
            Some((65535, 0))
        );
    }

    #[test]
    fn keyboard_transmits_supported_physical_keys() {
        assert_eq!(key_name("F"), Some(("f".into(), true)));
        assert_eq!(key_name("@"), Some(("2".into(), true)));
        assert_eq!(key_name("?"), Some(("/".into(), true)));
        assert_eq!(key_name("f12"), Some(("f12".into(), false)));
        assert_eq!(key_name("f13"), None);
        assert_eq!(key_name("重"), None);
    }
}
