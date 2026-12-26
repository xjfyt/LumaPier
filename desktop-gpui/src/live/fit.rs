//! Downsample to the actual viewer pixels on the decoder worker. The original
//! stays intact for region decoding, immediate 1:1 zoom and resize fallback.
mod area;
use super::{Desktop, Live};
use gpui_kit::{
    Bounds, Context, DevicePixels, ObjectFit, Pixels, RenderImage, Size, Subscription, Task,
    Window, point, px, size,
};
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Viewport(Mutex<Option<(Bounds<Pixels>, f32)>>);

fn stage(window: &Window, bar: f32) -> Bounds<Pixels> {
    let view = window.viewport_size();
    let top = window.pixel_snap(px(bar));
    Bounds::new(
        point(px(0.), top),
        size(
            window.pixel_snap(view.width),
            window.pixel_snap(view.height - top),
        ),
    )
}

impl Viewport {
    fn update(&self, window: &Window, bar: f32, fit: bool) {
        let rect = stage(window, bar);
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) =
            (fit && window.is_visible() && rect.size.height > px(0.) && rect.size.width > px(0.))
                .then_some((rect, window.scale_factor()));
    }

    fn target(&self, source: Size<DevicePixels>) -> Option<(usize, usize)> {
        let (rect, dpi) = (*self.0.lock().unwrap_or_else(|e| e.into_inner()))?;
        let (w, h) = (source.width.0 as usize, source.height.0 as usize);
        if w == 0 || h == 0 || w * h > 1920 * 1080 || !is_x86_feature_detected!("avx2") {
            return None;
        }
        let picture = ObjectFit::Contain.get_bounds(rect, source);
        // GPUI rounds half-pixel ties towards zero at each edge separately.
        let snap = |x: Pixels| (f32::from(x) * dpi - 0.5).ceil();
        let dw = (snap(picture.right()) - snap(picture.left())) as usize;
        let dh = (snap(picture.bottom()) - snap(picture.top())) as usize;
        // At exactly 50%, a bilinear sample already averages 2×2.
        let suitable = |src, dst| dst >= 8 && dst <= src && dst * 3 >= src && dst * 5 <= src * 4;
        (suitable(w, dw) && suitable(h, dh) && (dw * 2 != w || dh * 2 != h)).then_some((dw, dh))
    }
}

struct Pending {
    key: [usize; 3],
    _task: Task<()>,
}

#[derive(Default)]
pub(super) struct Refresh {
    visibility: OnceCell<Subscription>,
    job: Rc<RefCell<Option<Pending>>>,
}

impl Refresh {
    pub(super) fn update(
        &self,
        live: &Live,
        window: &Window,
        bar: f32,
        fit: bool,
        cx: &mut Context<Desktop>,
    ) {
        let Some(link) = &live.link else { return };
        let view = &link.viewport;
        self.visibility.get_or_init(|| {
            let view = view.clone();
            let job = self.job.clone();
            window.observe_window_visibility(move |state, window, _| {
                if !state.is_visible() {
                    *view.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    job.take();
                } else {
                    window.refresh();
                }
            })
        });
        view.update(window, bar, fit);
        let mut job = self.job.borrow_mut();
        let Some(image) = live.image.as_ref() else {
            return;
        };
        let source = image.size(0);
        let target = view.target(source);
        let Some((dw, dh)) = target.filter(|&(dw, dh)| {
            live.fitted.as_ref().is_none_or(|small| {
                let s = small.size(0);
                (s.width.0 as usize, s.height.0 as usize) != (dw, dh)
            })
        }) else {
            *job = None;
            return;
        };
        // A stationary desktop may not send another picture for 45 seconds.
        // Refit it once after the resize, never hold up a newer network frame.
        let key = [image.id.0, dw, dh];
        if job.as_ref().is_some_and(|old| old.key == key) {
            return;
        }
        let original = Arc::downgrade(image);
        let view = view.clone();
        *job = Some(Pending {
            key,
            _task: cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let worker = view.clone();
                let small = cx
                    .background_executor()
                    .spawn(async move { Filter::default().preview(&*original.upgrade()?, &worker) })
                    .await;
                if let Some(small) = small
                    && view.target(source) == target
                {
                    let _ = this.update(cx, |v, cx| {
                        if v.live.viewing()
                            && v.live
                                .image
                                .as_ref()
                                .is_some_and(|full| full.id.0 == key[0])
                        {
                            if let Some(old) = v.live.fitted.replace(small) {
                                cx.drop_image(old, None);
                            }
                            cx.notify();
                        }
                    });
                }
            }),
        });
    }
}

#[derive(Default)]
pub(super) struct Filter {
    plan: Option<([usize; 4], area::Plan)>,
    backlog: Option<Instant>,
}

impl Filter {
    // Predictive frames still need to be decoded in order. When half of
    // the four-slot queue is waiting, leave time for the reference chain.
    // Stay on the native sampler through the burst to avoid alternating
    // between filters on successive frames. Static refits use a fresh Filter.
    pub(super) fn streaming(
        &mut self,
        original: &RenderImage,
        viewport: &Viewport,
        queued: usize,
    ) -> Option<Arc<RenderImage>> {
        if self.congested(queued, Instant::now()) {
            return None;
        }
        self.preview(original, viewport)
    }

    fn congested(&mut self, queued: usize, now: Instant) -> bool {
        if queued >= 2 {
            self.backlog = Some(now);
        }
        self.backlog
            .is_some_and(|last| now.duration_since(last) < Duration::from_millis(1500))
    }

    pub(super) fn preview(
        &mut self,
        original: &RenderImage,
        viewport: &Viewport,
    ) -> Option<Arc<RenderImage>> {
        let source = original.size(0);
        let (w, h) = (source.width.0 as usize, source.height.0 as usize);
        let (dw, dh) = viewport.target(source)?;
        let key = [w, h, dw, dh];
        if self.plan.as_ref().is_none_or(|(old, _)| *old != key) {
            self.plan = Some((key, area::Plan::new(w, h, dw, dh)?));
        }
        let bytes = self.plan.as_mut()?.1.render(original.as_bytes(0)?)?;
        let small = image::RgbaImage::from_raw(dw as u32, dh as u32, bytes)?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(small)])))
    }
}

// The window may have moved to another monitor while the worker was busy.
pub(super) fn placement(
    window: &Window,
    bar: f32,
    source: Size<DevicePixels>,
    preview: &RenderImage,
) -> Option<Bounds<Pixels>> {
    let stage = stage(window, bar);
    let rect = ObjectFit::Contain.get_bounds(stage, source);
    let mut visible = Bounds::from_corners(
        window.pixel_snap_point(rect.origin),
        window.pixel_snap_point(rect.bottom_right()),
    );
    let physical = visible
        .size
        .map(|p| DevicePixels((f32::from(p) * window.scale_factor()).round() as i32));
    visible.origin.y -= stage.origin.y;
    (physical == preview.size(0)).then_some(visible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avoid_extra_processing_until_the_decode_queue_stays_clear() {
        let mut filter = Filter::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!filter.congested(0, at(0)));
        assert!(!filter.congested(1, at(1)));
        assert!(filter.congested(2, at(2)));
        assert!(filter.congested(0, at(100)));
        assert!(filter.congested(4, at(500)));
        assert!(filter.congested(1, at(1999)));
        assert!(!filter.congested(0, at(2000)));
    }
}
