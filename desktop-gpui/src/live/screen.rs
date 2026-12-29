//! Remote viewport. Use the image's actual GPUI layout for hit testing, including
//! letterboxing, window decoration and DPI changes. Black bars are not targets.
#[cfg(all(test, windows))]
mod click_tests;
mod handle;
mod panel;
mod phone;
#[cfg(all(test, windows))]
mod pointer_tests;
mod prepaint;
mod toolbar;

use super::{Input, Profile, Stats};
use crate::{
    Desktop,
    ui::{INK, MUTED},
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
    device_pixel: Cell<Option<Pixels>>,
    prepaint: prepaint::Prepaint,
    #[cfg(all(windows, target_arch = "x86_64"))]
    refresh: super::fit::Refresh,
    menu: bool,
    handle: handle::Handle,
    section: Option<panel::Section>,
    hover: Option<(panel::Section, Task<()>)>,
    paused: bool,
    preset: bool,
    copied: bool,
    diagnostics: bool,
    diagnostics_collapsed: bool,
    dismissed_at: Option<Point<Pixels>>,
    stats_copied: bool,
    scale: Scale,
    pan: Point<f32>,
    grab: Option<(Point<Pixels>, Point<f32>)>,
    adjusting: bool,
    fullscreen_key: bool,
    keys: HashSet<String>,
    buttons: [bool; 3],
    drag_position: (u16, u16),
    wheel: f32,
    last_move: Option<Instant>,
    pending: Option<(u16, u16)>,
    flush: Option<Task<()>>,
}

const BAR: f32 = 46.;

// Keep the standard window controls available while connecting. Once a
// fullscreen picture arrives, rendering and input share the entire viewport.
fn toolbar_height(w: &Window, has_image: bool) -> f32 {
    if w.is_fullscreen() && has_image {
        0.
    } else {
        BAR
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Scale {
    #[default]
    Fit,
    Pixels(u16),
    Stretch,
}

impl Controls {
    fn remember_dismissal(&mut self, event: &ClickEvent) {
        self.dismissed_at = match event {
            ClickEvent::Mouse(click) => Some(click.down.position),
            _ => None,
        };
    }

    fn reset_motion(&mut self) {
        self.pending = None;
        self.flush = None;
        self.last_move = Some(Instant::now());
    }

    fn position(&self, pos: Point<Pixels>, clamp: bool) -> Option<(u16, u16)> {
        let bounds = self.bounds.get();
        // The last addressable point is one physical pixel before the
        // far edge. Events and bounds are both in logical coordinates.
        let pixel = self.device_pixel.get().unwrap_or(px(1.));
        // At fractional DPI, adding the origin to the extent can round
        // past the first pixel of the far letterbox. Compare offsets.
        let delta = pos - bounds.origin;
        if (!clamp && !Bounds::new(Point::default(), bounds.size).contains(&delta))
            || bounds.size.width < pixel
            || bounds.size.height < pixel
        {
            return None;
        }
        let axis = |offset: Pixels, extent: Pixels| {
            ((offset / (extent - pixel).max(pixel)).clamp(0., 1.) * f32::from(u16::MAX)).round()
                as u16
        };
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
        self.active
            && self.live.input_permitted()
            && !self.live.controls.paused
            && !self.live.controls.menu
            && !self.live.controls.handle.dragging()
            && self.live.image.is_some()
    }

    pub(super) fn clear_live_input(&mut self) -> bool {
        let controls = &mut self.live.controls;
        let held = !controls.keys.is_empty() || controls.buttons.contains(&true);
        controls.grab = None;
        controls.handle.cancel();
        controls.adjusting = false;
        controls.keys.clear();
        controls.buttons.fill(false);
        controls.wheel = 0.;
        controls.reset_motion();
        held
    }

    pub(crate) fn release_live_input(&mut self) {
        if self.clear_live_input() && self.live.input_permitted() && self.live.image.is_some() {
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
        if self.live.android_host() {
            return;
        }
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
        if self.live.android_host() {
            let m = stroke.modifiers;
            if self.can_control()
                && phone::navigation_key(&stroke.key)
                && (!down || !(m.control || m.alt || m.platform || m.shift))
            {
                self.send_key(&stroke.key, down, false);
                cx.stop_propagation();
            }
            return;
        }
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

    pub(crate) fn live_key_down(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.live.controls.menu && event.keystroke.key == "escape" {
            self.live.controls.hover = None;
            if self.live.controls.section.take().is_some() {
                cx.notify();
            } else {
                self.show_center(false, w, cx);
            }
            cx.stop_propagation();
            return;
        }
        let mods = event.keystroke.modifiers;
        if event.keystroke.key.eq_ignore_ascii_case("f")
            && mods.control
            && mods.alt
            && !mods.shift
            && !mods.platform
            && !event.prefer_character_input
        {
            if !event.is_held {
                self.live.controls.fullscreen_key = true;
                self.show_center(false, w, cx);
                w.toggle_fullscreen();
            }
            cx.stop_propagation();
            return;
        }
        self.live_key(&event.keystroke, true, cx);
    }

    pub(crate) fn live_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        if self.live.controls.fullscreen_key && event.keystroke.key.eq_ignore_ascii_case("f") {
            self.live.controls.fullscreen_key = false;
            cx.stop_propagation();
            return;
        }
        self.live_key(&event.keystroke, false, cx);
    }

    // Collapse bursts without losing the final pointer position. Clicks and
    // scrolls already carry a position and supersede any delayed move.
    fn live_motion(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.can_control() || self.live.controls.adjusting {
            return;
        }
        // An up event can be missed when capture changes. Release at the last
        // held point before moving, or the next hover would extend the drag.
        if event.pressed_button.is_none() && self.live.controls.buttons.contains(&true) {
            let controls = &mut self.live.controls;
            let (x, y) = controls.drag_position;
            let held = std::mem::take(&mut controls.buttons);
            controls.reset_motion();
            for (button, pressed) in held.into_iter().enumerate() {
                if pressed {
                    self.live.send_input(Input::Button {
                        x,
                        y,
                        button: button as u8,
                        down: false,
                    });
                }
            }
        }
        let dragging = self.live.controls.buttons.contains(&true);
        // A touchscreen has no hover state. Avoid filling the link with
        // movements while the user just points at an item on the phone.
        if self.live.android_host() && !dragging {
            return;
        }
        let controls = &mut self.live.controls;
        let Some((x, y)) = controls.position(event.position, dragging) else {
            return;
        };
        if dragging {
            controls.drag_position = (x, y);
        }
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
        controls.drag_position = (x, y);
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

    fn toggle_input_pause(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.live.viewing() && self.live.input_permitted() {
            self.live.controls.paused = !self.live.controls.paused;
            // Release any held keys and restore viewport focus even when the
            // action came directly from a toolbar instead of the menu.
            self.show_center(false, w, cx);
        }
    }

    pub(crate) fn show_center(&mut self, show: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.release_live_input();
        self.live.controls.menu = show;
        self.live.controls.section = None;
        self.live.controls.hover = None;
        if !show {
            self.live.controls.preset = false;
            self.live.controls.copied = false;
            self.live.controls.stats_copied = false;
            self.live.profile_notice = None;
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(crate) fn live_screen(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let controls = &self.live.controls;
        let bar = toolbar_height(w, self.live.image.is_some());
        let passive = !self.live.input_permitted() || controls.paused;
        #[cfg(all(windows, target_arch = "x86_64"))]
        controls
            .refresh
            .update(&self.live, w, bar, controls.scale == Scale::Fit, cx);
        let mut stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .bg(rgb(0x101721))
            .text_color(rgb(0xc3d4ec));
        let mut navigator = None;
        if let Some(image) = &self.live.image {
            let dimensions = image.size(0);
            controls.device_pixel.set(Some(px(1. / w.scale_factor())));
            let bounds = controls.bounds.clone();
            let observe = controls.prepaint.observer(w, image.id.0, dimensions);
            let scale = controls.scale;
            let mut picture = img(image.clone()).size_full();
            #[cfg(all(windows, target_arch = "x86_64"))]
            let fitted = if scale == Scale::Fit
                && let Some(small) = &self.live.fitted
                && let Some(rect) = super::fit::placement(w, bar, dimensions, small)
            {
                picture = img(small.clone())
                    .absolute()
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .w(rect.size.width)
                    .h(rect.size.height);
                true
            } else {
                false
            };
            if let Scale::Pixels(percent) = scale {
                let factor = f32::from(percent) / (100. * w.scale_factor());
                let view = size(
                    w.viewport_size().width,
                    (w.viewport_size().height - px(bar)).max(px(1.)),
                );
                let source = size(
                    px(dimensions.width.0 as f32 * factor),
                    px(dimensions.height.0 as f32 * factor),
                );
                let geometry = native_bounds(source, view, controls.pan);
                picture = picture
                    .absolute()
                    .left(geometry.origin.x)
                    .top(geometry.origin.y)
                    .w(source.width)
                    .h(source.height);
                if source.width > view.width || source.height > view.height {
                    navigator = Some(self.navigator(view, source, cx));
                    if passive && !controls.menu {
                        stage = stage
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|v, e: &MouseDownEvent, w, cx| {
                                    w.focus(&v.focus, cx);
                                    w.prevent_default();
                                    v.live.controls.grab = Some((e.position, v.live.controls.pan));
                                }),
                            )
                            .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                                let ctl = &mut v.live.controls;
                                if e.pressed_button != Some(MouseButton::Left) {
                                    ctl.grab = None;
                                    return;
                                }
                                if let Some((start, original)) = ctl.grab {
                                    let delta = e.position - start;
                                    let axis = |p: f32, d: Pixels, extent: Pixels| {
                                        (p - d / extent.max(px(1.))).clamp(0., 1.)
                                    };
                                    ctl.pan = point(
                                        axis(original.x, delta.x, source.width - view.width),
                                        axis(original.y, delta.y, source.height - view.height),
                                    );
                                    cx.notify();
                                }
                            }))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|v, _, _, _| v.live.controls.grab = None),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|v, _, _, _| v.live.controls.grab = None),
                            );
                    }
                }
            }
            let fit = move || match scale {
                #[cfg(all(windows, target_arch = "x86_64"))]
                Scale::Fit if fitted => ObjectFit::Fill,
                Scale::Fit => ObjectFit::Contain,
                Scale::Stretch | Scale::Pixels(_) => ObjectFit::Fill,
            };
            #[cfg(feature = "office-observer")]
            let office = self.live.office.clone();
            stage = stage
                .child(picture.object_fit(fit()))
                .on_children_prepainted(move |children, window, cx| {
                    if let Some(&rect) = children.first() {
                        let picture = fit().get_bounds(rect, dimensions);
                        // Contain can leave fractional bars. GPUI paints by snapping
                        // opposite corners independently, not the size.
                        bounds.set(if scale == Scale::Fit {
                            Bounds::from_corners(
                                window.pixel_snap_point(picture.origin),
                                window.pixel_snap_point(picture.bottom_right()),
                            )
                        } else {
                            picture
                        });
                        observe(bounds.get().size, window, cx);
                        #[cfg(feature = "office-observer")]
                        if window.is_visible()
                            && picture.size.width > px(0.)
                            && picture.size.height > px(0.)
                        {
                            office.prepaint();
                        }
                    }
                });
            if !passive && !controls.menu {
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
                                // Closing a local overlay exposes the remote image. Only
                                // swallow a continuation of that click, never a fresh one.
                                if let Some(origin) = v.live.controls.dismissed_at.take()
                                    && button == MouseButton::Left
                                    && event.click_count > 1
                                    && (event.position - origin).magnitude() <= 12.
                                {
                                    return;
                                }
                                v.live_button(event.position, code, true, event.modifiers);
                            }),
                        )
                        .on_mouse_up(button, cx.listener(release))
                        .on_mouse_up_out(button, cx.listener(release));
                }
            }
        } else {
            let waiting = h_flex()
                .gap(px(9.))
                .px_4()
                .py_3()
                .rounded(px(10.))
                .bg(rgba(0xffffff0e))
                .text_size(px(13.))
                .child(img(self.logo.clone()).size(px(18.)))
                .child(self.live.startup_label());
            stage = if self.settings.reduce_motion {
                stage.child(waiting)
            } else {
                // Don't flash a progress message on quick connections.
                stage.child(waiting.with_animation(
                    "session-startup",
                    Animation::new(Duration::from_millis(500)),
                    |view, t| view.opacity(((t - 0.6) / 0.4).clamp(0., 1.)),
                ))
            };
        }

        let canvas = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(stage)
            .children(navigator)
            .children(self.phone_dock(w, bar, cx))
            .when(
                passive && !controls.menu && self.live.image.is_some(),
                |c| c.child(self.zoom_tools(bar == 0., cx)),
            )
            .when(controls.diagnostics && !controls.menu, |c| {
                c.child(self.stats_overlay(cx))
            })
            .when_some(self.live.app_notice.as_ref(), |c, (_, text)| {
                c.child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .top_3()
                        .w_full()
                        .justify_center()
                        .child(
                            div()
                                .occlude()
                                .max_w(px(380.))
                                .rounded_lg()
                                .bg(rgba(0x101721ec))
                                .text_color(white())
                                .text_size(px(13.))
                                .px_4()
                                .py_2()
                                .child(text.clone()),
                        ),
                )
            })
            .when(bar == 0., |c| c.child(self.fullscreen_handle(w, cx)))
            .when(controls.menu, |c| c.child(self.center_panel(w, cx)));
        v_flex()
            .size_full()
            .min_h_0()
            .when(bar > 0., |v| v.child(self.session_bar(w, cx)))
            .child(canvas)
    }

    // Use a small, local navigation pad to move a 1:1 image without stealing
    // the wheel or altering the position of the remote cursor.
    fn navigator(
        &self,
        view: Size<Pixels>,
        source: Size<Pixels>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let factor = (px(124.) / source.width).min(px(86.) / source.height);
        let width = source.width * factor;
        let height = source.height * factor;
        let pan = self.live.controls.pan;
        let frame = size(
            (view.width * factor).min(width),
            (view.height * factor).min(height),
        );
        let rect = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let read = rect.clone();
        let drag = move |v: &mut Self, pos: Point<Pixels>, cx: &mut Context<Self>| {
            let p = pos - read.get().origin;
            let axis = |a: Pixels, full: Pixels, part: Pixels| {
                ((a - part / 2.) / (full - part).max(px(1.))).clamp(0., 1.)
            };
            v.live.controls.pan = point(
                axis(p.x, width, frame.width),
                axis(p.y, height, frame.height),
            );
            cx.notify();
        };
        let press = drag.clone();
        div()
            .absolute()
            .left_3()
            .bottom_3()
            .bg(rgba(0x101721d0))
            .rounded_md()
            .p_2()
            .occlude()
            .child(
                div()
                    .relative()
                    .w(width)
                    .h(height)
                    .bg(rgba(0xffffff30))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.live.controls.adjusting = false),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|v, _, _, _| v.live.controls.adjusting = false),
                    )
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                            w.prevent_default();
                            v.live.controls.reset_motion();
                            v.live.controls.adjusting = true;
                            press(v, e.position, cx);
                        }),
                    )
                    .on_mouse_move(cx.listener(move |v, e: &MouseMoveEvent, _, cx| {
                        if v.live.controls.adjusting && e.pressed_button == Some(MouseButton::Left)
                        {
                            drag(v, e.position, cx);
                        }
                    }))
                    .child(div().absolute().top_0().left_0().size_full())
                    .child(
                        div()
                            .absolute()
                            .left((width - frame.width) * pan.x)
                            .top((height - frame.height) * pan.y)
                            .w(frame.width)
                            .h(frame.height)
                            .border_1()
                            .border_color(white())
                            .bg(rgba(0x4287ff65)),
                    )
                    .on_children_prepainted(move |items, _, _| {
                        if let Some(bounds) = items.first() {
                            rect.set(*bounds)
                        }
                    }),
            )
    }
}

fn native_bounds(source: Size<Pixels>, view: Size<Pixels>, pan: Point<f32>) -> Bounds<Pixels> {
    let offset = |delta: Pixels, pos: f32| {
        if delta >= px(0.) {
            delta / 2.
        } else {
            delta * pos.clamp(0., 1.)
        }
    };
    Bounds::new(
        point(
            offset(view.width - source.width, pan.x),
            offset(view.height - source.height, pan.y),
        ),
        source,
    )
}

#[cfg(test)]
mod tests {
    use super::{Controls, key_name, native_bounds, toolbar};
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
    fn native_size_centers_small_axes_and_preserves_panned_edges() {
        let controls = Controls::default();
        let view = size(px(800.), px(600.));
        let source = size(px(1920.), px(540.));
        let bounds = native_bounds(source, view, point(1., 0.));
        assert_eq!(bounds.origin, point(px(-1120.), px(30.)));
        controls.bounds.set(bounds);
        assert_eq!(controls.position(point(px(0.), px(20.)), false), None);
        assert_eq!(
            controls.position(point(px(799.), px(569.)), false),
            Some((65535, 65535))
        );
        controls
            .bounds
            .set(native_bounds(source, view, point(0., 1.)));
        assert_eq!(
            controls.position(point(px(0.), px(30.)), false),
            Some((0, 0))
        );
    }

    #[test]
    fn telemetry_formats_elapsed_time_and_leaves_unknown_values_empty() {
        let stats = Default::default();
        assert_eq!(toolbar::loss(&stats), "—");
        assert_eq!(toolbar::latency(&stats), "测量中");
        assert_eq!(toolbar::elapsed(3661), "01:01:01");
        assert_eq!(toolbar::bitrate(1500.), "1.5 Mbps");
        assert_eq!(toolbar::bitrate(450.), "450 Kbps");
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
