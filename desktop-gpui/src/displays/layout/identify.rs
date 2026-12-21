//! Windows honours PopUp positioning without activation. On platforms where
//! compositors decide window placement we only show the logical map.
use super::{Choice, Rect, Screen, inventory};
use gpui_kit::{
    component::{Sizable, button::Button, v_flex},
    prelude::*,
    *,
};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Labels {
    pub(super) incomplete: bool,
    windows: Vec<WindowHandle<Tag>>,
    timer: Option<Task<()>>,
    _watch: Option<Subscription>,
}

pub(super) fn install_cleanup(cx: &mut Context<Choice>) -> Labels {
    cx.on_release(|choice, cx| choice.labels.remove_windows(cx))
        .detach();
    let state = cx.weak_entity();
    let watch = cx.observe_displays(move |_, app| {
        let _ = state.update(app, |choice, cx| {
            choice.labels.timer = None;
            choice.labels.remove_windows(cx);
            choice.labels.incomplete = false;
            cx.notify();
        });
    });
    Labels {
        _watch: Some(watch),
        ..Default::default()
    }
}

impl Labels {
    fn show(&mut self, screens: &[Screen], cx: &mut App) {
        self.incomplete = false;
        // Windows uses monitor handles as IDs. Two displays with different DPI
        // may have identical logical bounds, but still need separate windows.
        let displays = cx.displays();
        for (i, screen) in screens.iter().enumerate() {
            let Some(bounds) = displays
                .iter()
                .find(|d| d.id() == screen.id && screen.area.is_some())
                .and_then(|d| Rect::from_bounds(d.visible_bounds()))
                .and_then(marker_area)
            else {
                self.incomplete = true;
                continue;
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                display_id: Some(screen.id),
                focus: false,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                ..Default::default()
            };
            match cx.open_window(options, |_, app| app.new(|_| Tag(i + 1))) {
                Ok(handle) => self.windows.push(handle),
                Err(_) => self.incomplete = true,
            }
        }
    }

    fn remove_windows(&mut self, cx: &mut App) {
        for handle in self.windows.drain(..) {
            cx.defer(move |app| {
                let _ = handle.update(app, |_, window, _| window.remove_window());
            });
        }
    }
}

struct Tag(usize);
impl Render for Tag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(rgb(0x172c4e))
            .text_color(white())
            .items_center()
            .justify_center()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(38.))
                    .child(self.0.to_string()),
            )
            .child(div().text_size(px(13.)).child("LumaPier"))
    }
}

fn marker_area(work: Rect) -> Option<Bounds<Pixels>> {
    let (w, h) = (154., 100.);
    if work.w < w || work.h < h {
        return None;
    }
    Some(Bounds::new(
        point(
            px(work.x + (work.w - w) * 0.5),
            px(work.y + (work.h - h) * 0.5),
        ),
        size(px(w), px(h)),
    ))
}

pub(super) fn button(
    screens: &[Screen],
    state: &Entity<Choice>,
    window: &Window,
    cx: &App,
) -> Button {
    let screens = screens.to_vec();
    let active = !state.read(cx).labels.windows.is_empty();
    Button::new("identify-screens")
        .small()
        .label(if active {
            "隐藏编号"
        } else {
            "识别屏幕"
        })
        .tooltip("在屏幕上显示 LumaPier 编号，3 秒后自动隐藏")
        .on_click(window.listener_for(state, move |choice, _, _, cx| {
            let labels = &mut choice.labels;
            labels.timer = None;
            if !labels.windows.is_empty() {
                labels.remove_windows(cx);
            } else if inventory(cx) != screens {
                labels.incomplete = true;
            } else {
                labels.show(&screens, cx);
                if !labels.windows.is_empty() {
                    labels.timer = Some(cx.spawn(async move |weak, cx| {
                        cx.background_executor().timer(Duration::from_secs(3)).await;
                        let _ = weak.update(cx, |choice, cx| {
                            choice.labels.remove_windows(cx);
                            cx.notify();
                        });
                    }));
                }
            }
            cx.notify();
        }))
}

#[cfg(test)]
mod tests {
    use super::{Rect, marker_area};
    #[test]
    fn marker_stays_inside_negative_offset_work_area() {
        let work = Rect {
            x: -1200.,
            y: -864.,
            w: 1100.,
            h: 824.,
        };
        let r = Rect::from_bounds(marker_area(work).unwrap()).unwrap();
        assert_eq!(r.x + r.w * 0.5, -650.);
        assert_eq!(r.y + r.h * 0.5, -452.);
        assert!(marker_area(Rect { w: 50., ..work }).is_none());
    }
}
