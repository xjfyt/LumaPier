//! Distinct decoded images reaching GPUI prepaint, before GPU presentation.
use gpui_kit::{App, DevicePixels, Pixels, Size, Subscription, Window, px};
use std::{
    cell::{OnceCell, RefCell},
    collections::VecDeque,
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Prepaint {
    sample: Rc<RefCell<Sample>>,
    visibility: OnceCell<Subscription>,
}

impl Prepaint {
    pub(super) fn observer(
        &self,
        window: &Window,
        id: usize,
        source: Size<DevicePixels>,
    ) -> impl Fn(Size<Pixels>, &Window, &App) + use<> {
        // A minimized window may never prepaint until restored. Discard its
        // previous rate immediately, even when it is hidden for less than 1s.
        self.visibility.get_or_init(|| {
            let sample = self.sample.clone();
            window.observe_window_visibility(move |visibility, _, _| {
                if !visibility.is_visible() {
                    sample.borrow_mut().hide();
                }
            })
        });
        let sample = self.sample.clone();
        move |picture, window, cx| {
            if window.is_visible() {
                sample.borrow_mut().record(
                    id,
                    picture,
                    source,
                    window.scale_factor(),
                    cx.background_executor().now(),
                );
            }
        }
    }

    pub(super) fn report(&self, cx: &App) -> (usize, String) {
        self.sample
            .borrow_mut()
            .report(cx.background_executor().now())
    }
}

#[derive(Default)]
struct Sample {
    last_image: Option<usize>,
    frames: VecDeque<Instant>,
    zoom: Option<(f32, f32)>,
}

impl Sample {
    fn hide(&mut self) {
        self.frames.clear();
        self.zoom = None;
    }

    fn expire(&mut self, now: Instant) {
        while self
            .frames
            .front()
            .is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(1))
        {
            self.frames.pop_front();
        }
    }

    fn record(
        &mut self,
        id: usize,
        picture: Size<Pixels>,
        source: Size<DevicePixels>,
        dpi: f32,
        now: Instant,
    ) {
        if picture.width <= px(0.)
            || picture.height <= px(0.)
            || source.width.0 <= 0
            || source.height.0 <= 0
        {
            self.hide();
            return;
        }
        // Zoom can change while the same static frame stays on screen.
        let percent = |length: Pixels, pixels: DevicePixels| {
            (f32::from(length) * dpi * 1000. / pixels.0 as f32).round() / 10.
        };
        self.zoom = Some((
            percent(picture.width, source.width),
            percent(picture.height, source.height),
        ));
        if self.last_image.replace(id) != Some(id) {
            self.expire(now);
            self.frames.push_back(now);
        }
    }

    fn report(&mut self, now: Instant) -> (usize, String) {
        self.expire(now);
        let zoom = match self.zoom {
            // Per-edge pixel snapping can put an aspect-preserving fit
            // one tenth apart. Keep separate percentages for real stretch.
            Some((x, y)) if (x - y).abs() > 0.15 => format!("{x}%×{y}%"),
            Some((x, _)) => format!("{x}%"),
            None => "—".to_owned(),
        };
        (self.frames.len(), zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::size;

    #[test]
    fn visible_frames_expire_even_when_resizing_or_restoring_a_static_image() {
        let mut sample = Sample::default();
        let start = Instant::now();
        let source = size(DevicePixels(1920), DevicePixels(1080));
        let native = size(px(1536.), px(864.));
        sample.record(0, native, source, 1.25, start);
        assert_eq!(sample.report(start), (1, "100%".into()));

        let later = start + Duration::from_millis(600);
        let stretch = size(px(1152.), px(432.));
        sample.record(0, stretch, source, 1.25, later);
        assert_eq!(sample.report(later), (1, "75%×50%".into()));
        sample.record(1, stretch, source, 1.25, later);
        assert_eq!(sample.report(later).0, 2);
        assert_eq!(sample.report(start + Duration::from_secs(1)).0, 1);
        let idle = start + Duration::from_secs(2);
        sample.record(1, stretch, source, 1.25, idle);
        assert_eq!(sample.report(idle), (0, "75%×50%".into()));

        sample.record(2, native, source, 1.25, idle);
        sample.hide();
        assert_eq!(sample.report(idle), (0, "—".into()));
        sample.record(2, native, source, 1.25, idle);
        assert_eq!(sample.report(idle), (0, "100%".into()));
        sample.record(3, native, source, 1.25, idle);
        assert_eq!(sample.report(idle), (1, "100%".into()));
        sample.record(3, size(px(920.), px(518.)), source, 1., idle);
        assert_eq!(sample.report(idle), (1, "47.9%".into()));
    }
}
