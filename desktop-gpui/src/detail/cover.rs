//! The cover is the bundled landscape, never an image of the remote screen.
use super::*;

#[derive(Default)]
pub(super) struct Cover {
    pub(super) hovered: bool,
    soft: Option<Arc<RenderImage>>,
    preparation: Option<Task<()>>,
}

fn height(width: Pixels) -> Pixels {
    ((width - px(2.)) * (6.6 / 16.)).round().max(px(1.))
}

// Cache a small, slightly enlarged version. The GPU only blends the two
// textures during hover, even when moving rapidly across the card.
fn soften(bytes: &[u8]) -> image::ImageResult<Arc<RenderImage>> {
    let source = image::load_from_memory(bytes)?;
    let scaled = source.resize_to_fill(324, 134, image::imageops::FilterType::Triangle);
    let mut pixels = scaled
        .crop_imm(12, 5, 300, 124)
        .fast_blur(10.6)
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2); // GPUI render images use BGRA.
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

fn caption(label: &'static str, icon: Option<Glyph>, hover: Option<bool>) -> Div {
    let place = move |row: Div, t: f32| {
        let t = t.clamp(0., 1.);
        row.gap(px(18. + 10. * t))
            .when(icon.is_some(), |row| row.pr(px(10. - 10. * t)))
            .opacity(0.9 + t * 0.1)
            .child(label)
            .when_some(icon, |row, icon| {
                row.child(glyph(icon, 0xffffff).size(px(20.)))
            })
    };
    let row = h_flex()
        .text_size(px(17.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(white());
    let content = match hover {
        Some(active) => row
            .with_spring(
                "cover-caption",
                ui::move_to(if active { 1. } else { 0. }),
                place,
            )
            .into_any_element(),
        None => place(row, 0.).into_any_element(),
    };
    h_flex()
        .absolute()
        .top(relative(0.8))
        .mt(px(-21.))
        .w_full()
        .justify_center()
        .child(content)
}

fn full_button(id: &'static str, label: &'static str, cx: &App) -> Button {
    Button::new(id)
        .custom(
            ButtonCustomVariant::new(cx)
                .foreground(white())
                .hover(rgba(0xffffff09).into())
                .active(rgba(0x00000025).into()),
        )
        .p_0()
        .size_full()
        .rounded_t(px(13.))
        .rounded_b(px(0.))
        .accessibility_label(label)
}

pub(crate) fn banner_action(
    id: &'static str,
    label: &'static str,
    icon: Glyph,
    cx: &App,
) -> Button {
    full_button(id, label, cx).child(caption(label, Some(icon), None))
}

impl Desktop {
    fn hover_cover(&mut self, hovered: bool, cx: &mut Context<Self>) {
        let cover = &mut self.details.cover;
        cover.hovered = hovered;
        if hovered && cover.preparation.is_none() && !self.settings.reduce_motion {
            let landscape = self.landscape.clone();
            let work = cx
                .background_executor()
                .spawn(async move { soften(&landscape.bytes) });
            cover.preparation = Some(cx.spawn(async move |view, cx| match work.await {
                Ok(image) => {
                    let _ = view.update(cx, |view, cx| {
                        view.details.cover.soft = Some(image);
                        if view.details.cover.hovered {
                            cx.notify();
                        }
                    });
                }
                Err(error) => eprintln!("无法加载设备封面柔焦效果，继续显示原图：{error}"),
            }));
        }
        cx.notify();
    }

    pub(super) fn remote_cover_action(&self, d: &Device, cx: &Context<Self>) -> Stateful<Div> {
        let action = Tool::banner_target(d.online);
        let reason = self.tool_disabled_reason(action, d);
        let enabled = reason.is_none();
        let (id, label, icon) = match d.online {
            Some(true) if !d.can_host() => ("detail-enter", "此设备仅可主控", Glyph::ArrowRight),
            Some(true) => (
                "detail-enter",
                reason.unwrap_or("进入桌面"),
                Glyph::ArrowRight,
            ),
            _ => ("detail-refresh", "刷新状态", Glyph::RefreshCw),
        };
        let animated = enabled && action == Tool::Desktop && !self.settings.reduce_motion;
        let button = full_button(id, label, cx)
            .disabled(!enabled)
            .when(enabled, |button| button.cursor_pointer())
            .when(d.online != Some(true), |button| {
                button.tooltip(if d.online.is_none() {
                    "暂未收到在线状态"
                } else {
                    "设备离线，请确认已开机并联网"
                })
            })
            .child(caption(
                label,
                enabled.then_some(icon),
                animated.then_some(self.details.cover.hovered),
            ))
            .on_click(cx.listener(move |v, _, w, cx| v.perform_tool(action, w, cx)));
        // Keep observing pointer exits if a status refresh disables the button.
        div()
            .id("remote-cover")
            .size_full()
            .on_hover(cx.listener(move |v, hovered: &bool, _, cx| {
                let focused = *hovered && animated;
                if v.details.cover.hovered != focused {
                    v.hover_cover(focused, cx);
                }
            }))
            .child(button)
    }

    pub(crate) fn device_hero(&self, offline: bool, content: impl IntoElement, bar: Div) -> Div {
        let cover = &self.details.cover;
        let mut banner = div()
            .relative()
            .w_full()
            .h(height(self.details.content_width))
            .flex_none()
            .rounded_t(px(13.))
            .overflow_hidden()
            .bg(rgb(0x1a3146))
            .child(
                img(self.landscape.clone())
                    .size_full()
                    .grayscale(offline)
                    .rounded_t(px(13.))
                    .object_fit(ObjectFit::Cover),
            );
        if self.page == Page::Device && !offline && !self.settings.reduce_motion {
            // Start the first fade once the background task has produced a texture.
            let target =
                if cover.hovered && cover.soft.is_some() && self.connection_blocked().is_none() {
                    1.
                } else {
                    0.
                };
            let image = cover.soft.clone();
            banner = banner.child(div().absolute().inset_0().with_spring(
                "cover-focus",
                ui::move_to(target),
                move |layer, t| {
                    layer.when_some(image.filter(|_| t > 0.), |layer, image| {
                        layer.opacity(t.clamp(0., 1.)).child(
                            img(image)
                                .size_full()
                                .rounded_t(px(13.))
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                },
            ));
        }
        let overlay = div()
            .absolute()
            .inset_0()
            .rounded_t(px(13.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgba(if offline { 0x16181d33 } else { 0x16181d00 }), 0.3),
                linear_color_stop(rgba(if offline { 0x16181d94 } else { 0x16181d70 }), 1.),
            ))
            .child(content);
        v_flex()
            .flex_none()
            .w_full()
            .max_w(px(980.))
            .rounded(px(14.))
            .border_1()
            .border_color(rgb(LINE))
            .bg(white())
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), rgba(0x1018280a).into()).blur_radius(px(12.)),
            ])
            .child(banner.child(overlay))
            .child(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::{height, px, soften};

    #[test]
    fn cover_respects_the_frame_and_width_at_each_breakpoint() {
        for (width, expected) in [(443., 182.), (623., 256.), (647., 266.), (980., 403.)] {
            assert_eq!(height(px(width)), px(expected));
        }
        assert_eq!(height(px(0.)), px(1.));
    }

    #[test]
    fn cover_blur_tolerates_a_missing_wallpaper() {
        assert!(soften(&[]).is_err());
        assert!(soften(include_bytes!("../../assets/lumapier-landscape.webp")).is_ok());
    }
}
