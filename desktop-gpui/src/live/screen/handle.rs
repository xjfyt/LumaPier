//! A local control surface for fullscreen. Only the visible tab intercepts
//! input, except while its drag is active. Keep its dock proportional on resize.
use super::*;

const SIZE: f32 = 44.;
const PEEK: f32 = 14.;

#[derive(Clone, Copy)]
enum Dock {
    Top(f32),
    Bottom(f32),
    Left(f32),
    Right(f32),
}

fn limits(w: &Window) -> Point<f32> {
    let view = w.viewport_size();
    let axis = |v: Pixels| (f32::from(v) - SIZE).max(0.);
    point(axis(view.width), axis(view.height))
}

impl Dock {
    fn nearest(pos: Point<f32>, limit: Point<f32>) -> Self {
        let horizontal = pos.x / limit.x.max(1.);
        let vertical = pos.y / limit.y.max(1.);
        let right = limit.x - pos.x;
        let bottom = limit.y - pos.y;
        if pos.y.min(bottom) <= pos.x.min(right) {
            if pos.y <= bottom {
                Self::Top(horizontal)
            } else {
                Self::Bottom(horizontal)
            }
        } else if pos.x <= right {
            Self::Left(vertical)
        } else {
            Self::Right(vertical)
        }
    }

    fn origin(self, limit: Point<f32>, reveal: f32) -> Point<f32> {
        let hidden = (SIZE - PEEK) * (1. - reveal);
        match self {
            Self::Top(x) => point(x * limit.x, -hidden),
            Self::Bottom(x) => point(x * limit.x, limit.y + hidden),
            Self::Left(y) => point(-hidden, y * limit.y),
            Self::Right(y) => point(limit.x + hidden, y * limit.y),
        }
    }

    fn grip(self) -> Div {
        let grip = div().absolute().rounded(px(2.)).bg(rgb(0x748398));
        match self {
            Self::Top(_) => grip.w(px(18.)).h(px(3.)).bottom(px(6.)),
            Self::Bottom(_) => grip.w(px(18.)).h(px(3.)).top(px(6.)),
            Self::Left(_) => grip.h(px(18.)).w(px(3.)).right(px(6.)),
            Self::Right(_) => grip.h(px(18.)).w(px(3.)).left(px(6.)),
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    start: Point<Pixels>,
    origin: Point<f32>,
    current: Point<f32>,
    moved: bool,
}

impl Drag {
    fn update(&mut self, pos: Point<Pixels>, limit: Point<f32>) {
        let delta = pos - self.start;
        let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
        self.moved |= dx * dx + dy * dy > 16.;
        if self.moved {
            self.current = point(
                (self.origin.x + dx).clamp(0., limit.x),
                (self.origin.y + dy).clamp(0., limit.y),
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Handle {
    hot: bool,
    dock: Option<Dock>,
    drag: Option<Drag>,
}

impl Handle {
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.hot = false;
        self.drag = None;
    }
}

impl Desktop {
    fn release_handle(&mut self, event: &MouseUpEvent, w: &mut Window, cx: &mut Context<Self>) {
        let handle = &mut self.live.controls.handle;
        if let Some(mut drag) = handle.drag.take() {
            cx.stop_propagation();
            let limit = limits(w);
            drag.update(event.position, limit);
            if drag.moved {
                handle.dock = Some(Dock::nearest(drag.current, limit));
                handle.hot = false;
                cx.notify();
            } else {
                self.show_center(true, w, cx);
            }
        }
    }

    pub(super) fn fullscreen_handle(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let handle = &self.live.controls.handle;
        let limit = limits(w);
        let dock = handle
            .dock
            .unwrap_or(Dock::Top((1. - 120. / limit.x.max(1.)).max(0.)));
        let drag = handle.drag;
        let open = handle.hot || self.live.controls.menu || drag.is_some();
        let desktop = cx.weak_entity();
        let tab = h_flex()
            .absolute()
            .size(px(SIZE))
            .justify_center()
            .rounded(px(12.))
            .bg(rgba(0xf6f8fcf5))
            .shadow_md()
            .occlude()
            .cursor_pointer()
            .id("fullscreen-controls")
            .role(Role::Button)
            .aria_label("控制中心")
            .aria_description("点击打开控制中心，拖动可停靠在屏幕边缘")
            .on_a11y_action(AccessibleAction::Click, move |_, w, cx| {
                let _ = desktop.update(cx, |v, cx| v.show_center(true, w, cx));
            })
            .on_hover(cx.listener(|v, inside: &bool, _, cx| {
                let handle = &mut v.live.controls.handle;
                if !handle.dragging() && handle.hot != *inside {
                    handle.hot = *inside;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, event: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    v.release_live_input();
                    let origin = dock.origin(limit, 1.);
                    v.live.controls.handle.drag = Some(Drag {
                        start: event.position,
                        origin,
                        current: origin,
                        moved: false,
                    });
                    cx.notify();
                }),
            )
            // Also cover down + up delivered before the next frame.
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_handle))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_handle))
            .when_else(
                open,
                |tab| {
                    tab.child(
                        svg()
                            .data(toolbar::CENTER)
                            .size(px(20.))
                            .text_color(rgb(INK)),
                    )
                },
                |tab| tab.child(dock.grip()),
            );

        let place = move |tab: Stateful<Div>, reveal: f32| {
            let pos = drag.map_or_else(|| dock.origin(limit, reveal), |d| d.current);
            tab.left(px(pos.x)).top(px(pos.y))
        };
        let target = if open { 1. } else { 0. };
        let tab = if self.settings.reduce_motion || drag.is_some() {
            place(tab, target).into_any_element()
        } else {
            tab.with_spring("fullscreen-peek", crate::ui::move_to(target), place)
                .into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(tab)
            .when(drag.is_some(), |layer| {
                layer.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor(CursorStyle::ClosedHand)
                        .on_mouse_move(cx.listener(|v, event: &MouseMoveEvent, w, cx| {
                            cx.stop_propagation();
                            let handle = &mut v.live.controls.handle;
                            if event.pressed_button != Some(MouseButton::Left) {
                                handle.cancel();
                            } else if let Some(drag) = &mut handle.drag {
                                drag.update(event.position, limits(w));
                            }
                            cx.notify();
                        }))
                        .on_mouse_up(MouseButton::Left, cx.listener(Self::release_handle)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{Dock, point};

    #[test]
    fn released_tab_stays_on_its_edge_across_resizes() {
        let limit = point(400., 200.);
        let larger = point(800., 400.);
        for (pos, docked, hidden) in [
            (point(100., 5.), point(200., 0.), point(200., -30.)),
            (point(300., 193.), point(600., 400.), point(600., 430.)),
            (point(6., 50.), point(0., 100.), point(-30., 100.)),
            (point(395., 150.), point(800., 300.), point(830., 300.)),
        ] {
            let dock = Dock::nearest(pos, limit);
            assert_eq!(dock.origin(larger, 1.), docked);
            assert_eq!(dock.origin(larger, 0.), hidden);
        }
    }
}
