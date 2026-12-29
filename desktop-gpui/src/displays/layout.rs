//! Coordinates are logical desktop units, not panel resolutions. In particular,
//! Windows can report overlapping rectangles when monitors use different DPI.
use super::{BLUE, INK, card, heading, hint, ui};
use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
        h_flex,
    },
    prelude::*,
    *,
};

const WIDTH: f32 = 392.;
const HEIGHT: f32 = 96.;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn from_bounds(bounds: Bounds<Pixels>) -> Option<Self> {
        let rect = Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            w: bounds.size.width.into(),
            h: bounds.size.height.into(),
        };
        let valid = [
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            rect.x + rect.w,
            rect.y + rect.h,
        ]
        .into_iter()
        .all(f32::is_finite);
        (valid && rect.w >= 1. && rect.h >= 1.).then_some(rect)
    }

    fn overlaps(self, b: Self) -> bool {
        self.x.max(b.x) + 0.5 < (self.x + self.w).min(b.x + b.w)
            && self.y.max(b.y) + 0.5 < (self.y + self.h).min(b.y + b.h)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Screen {
    id: DisplayId,
    primary: bool,
    area: Option<Rect>,
}

fn inventory(cx: &App) -> Vec<Screen> {
    let main = cx.primary_display().map(|d| d.id());
    let mut screens = cx
        .displays()
        .into_iter()
        .map(|d| Screen {
            id: d.id(),
            primary: Some(d.id()) == main,
            area: Rect::from_bounds(d.bounds()),
        })
        .collect::<Vec<_>>();
    // Keep numbers stable across changes in platform enumeration order.
    screens.sort_by_key(|d| (!d.primary, u64::from(d.id)));
    screens
}

struct Layout {
    frames: Vec<(usize, Rect)>,
    overlapping: bool,
}

fn fit(screens: &[Screen]) -> Layout {
    let mut frames: Vec<_> = screens
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.area.map(|r| (i, r)))
        .collect();
    let mut x0 = f32::INFINITY;
    let mut y0 = f32::INFINITY;
    let mut x1 = f32::NEG_INFINITY;
    let mut y1 = f32::NEG_INFINITY;
    let mut overlapping = false;
    for (i, (_, r)) in frames.iter().enumerate() {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.w);
        y1 = y1.max(r.y + r.h);
        overlapping |= frames[..i].iter().any(|(_, b)| b.overlaps(*r));
    }
    let (w, h) = (x1 - x0, y1 - y0);
    if !w.is_finite() || !h.is_finite() || w < 1. || h < 1. {
        return Layout {
            frames: vec![],
            overlapping: false,
        };
    }
    let scale = (WIDTH / w).min(HEIGHT / h);
    for (_, r) in &mut frames {
        r.x = (r.x - x0) * scale + (WIDTH - w * scale) * 0.5;
        r.y = (r.y - y0) * scale + (HEIGHT - h * scale) * 0.5;
        r.w *= scale;
        r.h *= scale;
    }
    Layout {
        frames,
        overlapping,
    }
}

struct Choice {
    id: Option<DisplayId>,
    #[cfg(target_os = "windows")]
    labels: identify::Labels,
}

impl Choice {
    fn current(&self, screens: &[Screen]) -> usize {
        screens
            .iter()
            .position(|screen| Some(screen.id) == self.id)
            .unwrap_or(0)
    }
}

#[derive(IntoElement)]
pub(super) struct DisplayMap {
    #[cfg(windows)]
    pub(super) outputs: Option<super::Outputs>,
}
impl RenderOnce for DisplayMap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let screens = inventory(cx);
        let mut panel = card();
        let header = h_flex()
            .gap_2()
            .child(heading("本机显示器"))
            .child(hint(format!("共 {} 块", screens.len())))
            .child(div().flex_1());
        if screens.is_empty() {
            return panel
                .child(header)
                .child(hint("暂未读取到显示器，请检查系统显示设置后刷新。"));
        }
        let state = window.use_keyed_state("display-selection", cx, |_, _cx| Choice {
            id: None,
            #[cfg(target_os = "windows")]
            labels: identify::install_cleanup(_cx),
        });
        let active = state.read(cx).current(&screens);
        #[cfg(target_os = "windows")]
        let header = header.child(identify::button(&screens, &state, window, cx));
        let Layout {
            mut frames,
            overlapping,
        } = fit(&screens);
        let mut map = div().relative().w(px(WIDTH)).h(px(HEIGHT));
        // Paint the selection last, so a mirrored screen cannot obscure it.
        frames.sort_by_key(|(i, _)| *i == active);
        for (i, rect) in frames {
            let selected = active == i;
            let id = screens[i].id;
            map = map.child(
                h_flex()
                    .id(("display-map", i))
                    .role(Role::Button)
                    .aria_label(format!("选择显示器 {}", i + 1))
                    .aria_selected(selected)
                    .absolute()
                    .left(px(rect.x + 1.))
                    .top(px(rect.y + 1.))
                    .w(px((rect.w - 2.).max(1.)))
                    .h(px((rect.h - 2.).max(1.)))
                    .overflow_hidden()
                    .justify_center()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(if selected { BLUE } else { 0xc2c7d0 }))
                    .bg(rgb(if selected { BLUE } else { ui::RAIL }))
                    .text_color(rgb(if selected { 0xffffff } else { INK }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px((rect.w.min(rect.h) * 0.42).clamp(12., 28.)))
                    .when(rect.w >= 18. && rect.h >= 20., |e| {
                        e.child((i + 1).to_string())
                    })
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.86))
                    .active(|s| s.opacity(0.72))
                    .on_click(window.listener_for(&state, move |choice, _, _, cx| {
                        choice.id = Some(id);
                        cx.notify()
                    })),
            );
        }
        panel = panel.child(header).child(
            h_flex()
                .w_full()
                .justify_center()
                .py_2()
                .bg(rgb(ui::WASH))
                .rounded(px(10.))
                .child(map),
        );
        if screens.len() > 1 {
            let mut keys = h_flex().gap_1().flex_wrap();
            for (i, screen) in screens.iter().enumerate() {
                let id = screen.id;
                keys = keys.child(
                    Button::new(("display-number", i))
                        .small()
                        .label((i + 1).to_string())
                        .accessibility_label(format!("选择显示器 {}", i + 1))
                        .when(i == active, |b| b.primary())
                        .on_click(window.listener_for(&state, move |choice, _, _, cx| {
                            choice.id = Some(id);
                            cx.notify()
                        })),
                );
            }
            panel = panel.child(keys);
        }
        let current = screens[active];
        let mut info = h_flex().gap_2().flex_wrap().child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{} 号屏", active + 1)),
        );
        if screens.iter().any(|d| d.primary) {
            info = info.child(
                div()
                    .px(px(6.))
                    .line_height(px(20.))
                    .rounded(px(6.))
                    .bg(rgb(0xeaf3ff))
                    .text_color(rgb(BLUE))
                    .text_size(px(12.))
                    .child(if current.primary { "主屏" } else { "副屏" }),
            );
        }
        if let Some(r) = current.area {
            let orientation = if r.h > r.w {
                "纵向"
            } else if r.h < r.w {
                "横向"
            } else {
                "方形"
            };
            info = info
                .child(hint(format!(
                    "逻辑尺寸 {:.0} × {:.0} · {orientation}",
                    r.w, r.h
                )))
                .child(div().flex_1())
                .child(hint(format!("位置 ({:.0}, {:.0})", r.x, r.y)));
        } else {
            info = info.child(hint("系统未提供可用的显示区域"));
        }
        panel = panel.child(info);
        #[cfg(windows)]
        if let Some(outputs) = self.outputs {
            panel = panel.child(hint(outputs.description(current.id, current.primary)));
        }
        if overlapping {
            panel = panel.child(hint(
                "逻辑区域重叠，可能使用了镜像或不同缩放比例。请按编号切换查看。",
            ));
        }
        #[cfg(target_os = "windows")]
        if state.read(cx).labels.incomplete {
            panel = panel.child(hint("部分屏幕无法显示编号，请刷新后重试。"));
        }
        panel
    }
}

#[cfg(target_os = "windows")]
mod identify;

#[cfg(test)]
mod tests {
    use super::{Choice, DisplayId, HEIGHT, Rect, Screen, WIDTH, fit};
    use gpui_kit::{Bounds, point, px, size};

    fn screen(n: u64, x: f32, y: f32, w: f32, h: f32) -> Screen {
        Screen {
            id: DisplayId::new(n),
            primary: n == 1,
            area: Rect::from_bounds(Bounds::new(point(px(x), px(y)), size(px(w), px(h)))),
        }
    }

    #[test]
    fn adjacent_negative_and_rotated_displays_keep_a_common_scale() {
        let main = screen(1, 0., 0., 1920., 1080.);
        let left = screen(2, -1080., -100., 1080., 1920.);
        let above = screen(3, 0., -1440., 2560., 1440.);
        let fitted = fit(&[main, left, above]);
        assert!(!fitted.overlapping);
        let (_, a) = fitted.frames[0];
        let (_, b) = fitted.frames[1];
        let (_, c) = fitted.frames[2];
        assert!((a.x - b.x - b.w).abs() < 0.001 && (a.y - c.y - c.h).abs() < 0.001);
        assert!((a.h - b.w).abs() < 0.001 && (a.w - b.h).abs() < 0.001);
        for (_, r) in fitted.frames {
            assert!(
                r.x >= -0.001
                    && r.y >= -0.001
                    && r.x + r.w <= WIDTH + 0.001
                    && r.y + r.h <= HEIGHT + 0.001
            );
        }
    }

    #[test]
    fn mirrors_remain_individually_selectable_and_unplug_falls_back_to_primary() {
        let main = screen(1, 0., 0., 1535.98, 864.);
        let mirror = screen(2, 0., 0., 1535.98, 864.);
        let group = [main, mirror];
        let fitted = fit(&group);
        assert!(fitted.overlapping);
        assert_eq!(fitted.frames[0].1, fitted.frames[1].1);
        let choice = Choice {
            id: Some(mirror.id),
            #[cfg(target_os = "windows")]
            labels: Default::default(),
        };
        assert_eq!(choice.current(&group), 1);
        assert_eq!(choice.current(&[main]), 0);
        assert!(fit(&[main, screen(3, 1100., -15., 1920., 1080.)]).overlapping);
    }

    #[test]
    fn bad_dimensions_do_not_distort_the_other_screens() {
        for value in [0., -1., f32::NAN, f32::INFINITY] {
            assert!(screen(2, 0., 0., value, 900.).area.is_none());
            assert!(screen(2, 0., 0., 1600., value).area.is_none());
        }
        let missing = screen(2, f32::INFINITY, 0., 1600., 900.);
        assert!(fit(&[missing]).frames.is_empty());
        let fitted = fit(&[missing, screen(1, 0., 0., 1920., 1080.)]);
        assert_eq!(fitted.frames[0].0, 1);
        assert!((fitted.frames[0].1.h - HEIGHT).abs() < 0.01);
    }
}
