//! Offline video viewport. The pattern is the only source here. The BGRA inbox
//! and consumer are shared with the decoder path, independent of UI events.

mod frames;

use std::{sync::Arc, time::Duration};

use gpui_kit::*;
use lumapier_media::{Frame, Inbox, Ticket};

pub fn open(cx: &mut App) -> Result<(), String> {
    let bounds = Bounds::centered(None, size(px(920.), px(612.)), cx);
    open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(620.), px(380.))),
            ..Default::default()
        },
        cx,
        |window, cx| {
            window.set_window_title("LumaPier · 本地视频自检");
            cx.new(|cx| Viewport::new(window, cx))
        },
    )
    .map(|_| ())
    .map_err(|err| format!("无法打开视频自检窗口：{err}"))
}

#[derive(Clone, Copy)]
enum Action {
    Display(usize),
    Pause,
    Detach,
    Zoom,
    Fullscreen,
}

struct Viewport {
    focus: FocusHandle,
    inbox: Arc<Inbox>,
    producer: Option<Task<()>>,
    current: Option<(Ticket, Arc<RenderImage>)>,
    previous: Option<Arc<RenderImage>>,
    display: usize,
    paused: bool,
    detached: bool,
    zoom: bool,
}

impl Viewport {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut view = Self {
            focus,
            inbox: Arc::new(Inbox::new()),
            producer: None,
            current: None,
            previous: None,
            display: 0,
            paused: false,
            detached: false,
            zoom: false,
        };
        cx.on_release(|view, cx| {
            view.inbox.close();
            view.producer = None;
            if let Some((_, image)) = view.current.take() {
                cx.drop_image(image, None);
            }
            if let Some(image) = view.previous.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            view.sync_playback(window, cx);
        })
        .detach();
        view.sync_playback(window, cx);
        view
    }

    // The producer owns no view or window handles. Dropping its task cancels
    // the timer. A worker already drawing keeps its old generation ticket.
    fn sync_playback(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.detached || self.paused || !window.is_window_active() {
            if self.producer.take().is_some() {
                self.inbox.invalidate();
            }
        } else if self.producer.is_none() {
            let inbox = self.inbox.clone();
            let display = self.display;
            let next = self.current.as_ref().map_or(0, |(t, _)| t.sequence + 1);
            let mut ticket = inbox.ticket(display, next);
            self.producer = Some(cx.spawn(async move |view, cx| {
                let mut chart = cx
                    .background_executor()
                    .spawn(async move { frames::Chart::new(display) })
                    .await;
                loop {
                    let tick = cx
                        .background_executor()
                        .timer(Duration::from_nanos(1_000_000_000 / 30));
                    let target = inbox.clone();
                    let (source, accepted) = cx
                        .background_executor()
                        .spawn(async move {
                            let accepted = target.submit(chart.draw(ticket));
                            (chart, accepted)
                        })
                        .await;
                    if !accepted || view.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                    chart = source;
                    ticket.sequence += 1;
                    tick.await;
                }
            }));
        }
        cx.notify();
    }

    // GPUI's DirectX atlas deallocates the entire texture when its last tile
    // disappears. Keep one tile alive while its replacement is being painted
    // so both test frames can share the same 1024x1024 texture across ticks.
    fn retire_previous(&mut self, window: &mut Window) {
        if let Some(image) = self.previous.take()
            && let Err(err) = window.drop_image(image)
        {
            eprintln!("LumaPier: could not release the self-test image: {err}");
        }
    }

    fn present_if_ready(&mut self, window: &mut Window) {
        self.retire_previous(window);
        if let Some(frame) = self.inbox.take(self.display) {
            let ticket = frame.ticket;
            self.previous = self.current.take().map(|(_, image)| image);
            self.current = upload(frame).map(|image| (ticket, image));
        }
    }

    fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Display(display) => {
                if self.display == display && !self.detached {
                    return;
                }
                self.display = display;
                self.detached = false;
            }
            Action::Detach => self.detached = !self.detached,
            Action::Pause => {
                if !self.detached {
                    self.paused = !self.paused;
                    self.sync_playback(window, cx);
                }
                return;
            }
            Action::Zoom => {
                self.zoom = !self.zoom;
                cx.notify();
                return;
            }
            Action::Fullscreen => {
                window.toggle_fullscreen();
                return;
            }
        }
        self.paused = false;
        self.producer = None;
        self.inbox.invalidate();
        self.retire_previous(window);
        if let Some((_, image)) = self.current.take() {
            cx.drop_image(image, Some(window));
        }
        self.sync_playback(window, cx);
    }

    fn control(
        &self,
        label: &'static str,
        active: bool,
        action: Action,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id(label)
            .cursor_pointer()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(if active { 0x2469db } else { 0xeaf1fc }))
            .text_color(rgb(if active { 0xffffff } else { 0x254475 }))
            .hover(|el| el.bg(rgb(0x3679df)).text_color(rgb(0xffffff)))
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| this.act(action, window, cx)))
    }
}

fn upload(frame: Frame) -> Option<Arc<RenderImage>> {
    // GPUI RenderImage expects BGRA despite the image crate's RGBA wrapper.
    let pixels = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Render for Viewport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.present_if_ready(window);
        let mut tools = div()
            .flex()
            .items_center()
            .gap_2()
            .child(self.control("横屏", self.display == 0, Action::Display(0), cx))
            .child(self.control("竖屏", self.display == 1, Action::Display(1), cx))
            .child(self.control(
                if self.detached {
                    "恢复显示"
                } else {
                    "模拟断屏"
                },
                self.detached,
                Action::Detach,
                cx,
            ));
        if !self.detached {
            tools = tools
                .child(self.control(
                    if self.paused { "继续" } else { "暂停" },
                    self.paused,
                    Action::Pause,
                    cx,
                ))
                .child(self.control(
                    if self.zoom {
                        "适应窗口"
                    } else {
                        "填满窗口"
                    },
                    self.zoom,
                    Action::Zoom,
                    cx,
                ));
        }
        tools = tools.child(self.control(
            if window.is_fullscreen() {
                "退出全屏"
            } else {
                "全屏"
            },
            false,
            Action::Fullscreen,
            cx,
        ));
        let mut stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x091728))
            .text_color(rgb(0xe6f0ff))
            .overflow_hidden();
        if let Some((ticket, image)) = &self.current {
            let dimensions = image.size(0);
            let label = if self.paused {
                "已暂停"
            } else {
                "测试图"
            };
            stage = stage
                .child(img(image.clone()).size_full().object_fit(if self.zoom {
                    ObjectFit::Cover
                } else {
                    ObjectFit::Contain
                }))
                .child(
                    div()
                        .absolute()
                        .bottom_3()
                        .left_3()
                        .rounded_md()
                        .px_3()
                        .py_1()
                        .bg(rgba(0x091728dd))
                        .child(format!(
                            "{label}   {} × {}    代际 {}    帧序号 {}",
                            dimensions.width.0,
                            dimensions.height.0,
                            ticket.generation,
                            ticket.sequence
                        )),
                );
        } else {
            stage = stage.child(if self.detached {
                "显示器已断开，点击「恢复显示」重新生成画面"
            } else {
                "等待本地测试帧…"
            });
        }
        div().track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let action = match event.keystroke.key.as_str() {
                    "1" => Action::Display(0),
                    "2" => Action::Display(1),
                    "space" => Action::Pause,
                    "escape" if window.is_fullscreen() => Action::Fullscreen,
                    _ => return,
                };
                this.act(action, window, cx);
                cx.stop_propagation();
            }))
            .flex().flex_col().size_full().bg(rgb(0xf3f7fd)).text_color(rgb(0x2b496f)).text_size(px(14.))
            .child(div().p_3().child(tools))
            .child(stage)
            .child(div().px_4().py_2().text_size(px(13.)).child(
                "本地生成 BGRA 测试图 · 不采集桌面、不联网     1 / 2 切屏    空格 暂停或继续    Esc 退出全屏"))
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Viewport, frames::Chart};
    use gpui_kit::TestAppContext;

    #[test]
    fn generating_frames_follows_window_activation() {
        let mut app = TestAppContext::single();
        app.skip_drawing();
        let (entity, cx) = app.add_window_view(Viewport::new);
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, cx| {
            entity.update(cx, |view, _| {
                view.present_if_ready(window);
                assert!(view.producer.is_some() && view.current.is_some());
            });
        });
        cx.deactivate_window();
        cx.update(|_, cx| assert!(entity.read(cx).producer.is_none()));
        drop(entity);
        cx.update(|window, _| window.remove_window());
    }

    #[test]
    fn viewport_presents_latest_bgra_and_rejects_late_frames() {
        let mut app = TestAppContext::single();
        app.skip_drawing();
        let (entity, cx) = app.add_window_view(Viewport::new);
        let inbox = cx.update(|window, cx| {
            entity.update(cx, |view, cx| {
                let inbox = view.inbox.clone();
                let chart = Chart::new(0);
                let late = chart.draw(inbox.ticket(0, 14));
                assert!(inbox.submit(chart.draw(inbox.ticket(0, 10))));
                let newest = chart.draw(inbox.ticket(0, 11));
                let ptr = newest.pixels.as_ptr();
                assert!(inbox.submit(newest));
                view.present_if_ready(window);
                let (ticket, image) = view.current.as_ref().unwrap();
                assert_eq!(ticket.sequence, 11);
                assert_eq!(image.as_bytes(0).unwrap().as_ptr(), ptr);
                let original = std::sync::Arc::downgrade(image);
                for seq in 12..=13 {
                    assert!(inbox.submit(chart.draw(inbox.ticket(0, seq))));
                    view.present_if_ready(window);
                    assert_eq!(original.upgrade().is_some(), seq == 12);
                }

                view.act(Action::Pause, window, cx);
                assert!(view.paused && view.current.is_some() && view.producer.is_none());
                view.act(Action::Detach, window, cx);
                assert!(view.detached && view.current.is_none() && view.previous.is_none());
                view.act(Action::Detach, window, cx);
                assert!(!view.detached && !view.paused);
                assert!(!inbox.submit(late));
                view.act(Action::Display(1), window, cx);
                assert!(inbox.submit(Chart::new(1).draw(inbox.ticket(1, 0))));
                view.present_if_ready(window);
                assert_eq!(view.current.as_ref().unwrap().0.display, 1);
                inbox
            })
        });
        drop(entity);
        cx.update(|window, _| window.remove_window());
        assert!(!inbox.is_current(inbox.ticket(1, 1)));
    }
}
