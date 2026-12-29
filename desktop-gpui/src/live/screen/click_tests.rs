use super::{Desktop, Scale};
use crate::live::{Outbound, Phase, Signal, Update, transport::tests::test_link};
use gpui_kit::{
    AnyWindowHandle, AppContext, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, RenderImage, point, px, size,
};
use std::sync::Arc;

fn draw(cx: &mut HeadlessAppContext, h: AnyWindowHandle) {
    cx.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
        .unwrap();
    cx.run_until_parked();
}

fn click(cx: &mut HeadlessAppContext, h: AnyWindowHandle, x: f32, y: f32) {
    counted_click(cx, h, x, y, 1);
}

fn counted_click(
    cx: &mut HeadlessAppContext,
    h: AnyWindowHandle,
    x: f32,
    y: f32,
    click_count: usize,
) {
    let position = point(px(x), px(y));
    let button = MouseButton::Left;
    for event in [
        MouseMoveEvent {
            position,
            modifiers: Default::default(),
            pressed_button: None,
        }
        .to_platform_input(),
        MouseDownEvent {
            position,
            button,
            click_count,
            first_mouse: false,
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseUpEvent {
            position,
            button,
            click_count,
            modifiers: Default::default(),
        }
        .to_platform_input(),
    ] {
        cx.update_window(h, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .unwrap();
        draw(cx, h);
    }
}

#[test]
fn native_size_distinguishes_final_physical_pixels_after_dpi_changes() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, events) = test_link();
    let handle = cx
        .open_window(size(px(921.), px(681.)), |w, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.active = true;
                v.live.phase = Phase::Viewing;
                v.live.link = Some(link);
                v.live.sid = "dpi".into();
                v.live.controls.scale = Scale::Pixels(100);
                v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(640, 360),
                )])));
                v
            })
        })
        .unwrap();
    for dpi in [1., 1.25, 1.5, 1.75, 2.] {
        handle
            .update(&mut cx, |_, w, cx| {
                w.set_scale_factor(dpi);
                cx.notify();
            })
            .unwrap();
        draw(&mut cx, handle.into());
        let origin = handle
            .update(&mut cx, |v, _, _| v.live.controls.bounds.get().origin)
            .unwrap();
        for i in [1u32, 0] {
            // Windows reports a physical device coordinate divided by DPI.
            let offset = |p: gpui_kit::Pixels, n: u32| {
                ((f32::from(p) * dpi).round() + (n - 1 - i) as f32) / dpi
            };
            click(
                &mut cx,
                handle.into(),
                offset(origin.x, 640),
                offset(origin.y, 360),
            );
            let mut seen = Vec::new();
            while let Ok(msg) = events.try_recv() {
                if let Outbound::Input {
                    event: crate::live::Input::Button { x, y, down, .. },
                    ..
                } = msg
                {
                    seen.push((x, y, down));
                }
            }
            let norm = |n: u32| (65535. * (n - 1 - i) as f32 / (n - 1) as f32).round() as u16;
            let (x, y) = (norm(640), norm(360));
            assert_eq!(seen, [(x, y, true), (x, y, false)], "dpi={dpi} i={i}");
        }
    }
}

#[test]
fn portrait_phone_controls_route_only_approved_actions_and_profiles() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, events) = test_link();
    let view = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.active = true;
                v.settings.reduce_motion = true;
                v.live.phase = Phase::Viewing;
                v.live.same = true;
                v.live.modern = true;
                v.live.mobile.mobile = true;
                v.live.mobile.mobile_lan = true;
                v.live.mobile.control = true;
                v.live.sid = "phone-session".into();
                v.live.link = Some(link);
                v.live.profile = v.live.session_profile(Default::default());
                v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(720, 1280),
                )])));
                v
            })
        })
        .unwrap();
    let h = view.into();
    draw(&mut cx, h);
    click(&mut cx, h, 250., 363.);
    assert!(events.is_empty(), "letterbox must not be tappable");
    for (y, key) in [(307., "escape"), (363., "home"), (419., "end")] {
        click(&mut cx, h, 685., y);
        for pressed in [true, false] {
            assert!(
                matches!(
                    events.try_recv(),
                    Ok(Outbound::Input { event: crate::live::Input::Key { key: k, down }, .. })
                        if k == key && down == pressed
                ),
                "missing {key} down={pressed}"
            );
        }
    }
    click(&mut cx, h, 460., 363.);
    for pressed in [true, false] {
        assert!(matches!(
            events.try_recv(),
            Ok(Outbound::Input { event: crate::live::Input::Button { x, y, down, button: 0 }, .. })
                if x.abs_diff(32768) < 100 && y.abs_diff(32768) < 100 && down == pressed
        ));
    }
    click(&mut cx, h, 760., 20.);
    click(&mut cx, h, 630., 71.);
    for (y, height, quality, fps, auto) in [
        (196., 540, 72, 15, true),
        (138., 540, 85, 15, true),
        (365., 540, 85, 5, true),
        (397., 540, 85, 5, false),
        (438., 720, 72, 15, true),
    ] {
        if y == 138. {
            click(&mut cx, h, 630., 112.);
        }
        click(&mut cx, h, 340., y);
        let Ok(Outbound::Signal(p)) = events.try_recv() else {
            panic!("profile missing at {y}")
        };
        assert_eq!(
            p,
            serde_json::json!({
                "type": "profile", "sid": "phone-session", "height": height, "quality": quality, "fps": fps, "auto": auto
            })
        );
    }
    click(&mut cx, h, 50., 300.);
    view.update(&mut cx, |v, _, cx| {
        let summary = v.diagnostics_summary(cx);
        assert!(summary.contains("Android · 手机 · 竖屏") && summary.contains("重试直连"));
        assert!(!summary.contains("QUIC") && !summary.contains("phone-session"));
        v.live.stats.path = crate::live::MediaPath::Lan;
        let direct = v.diagnostics_summary(cx);
        assert!(direct.contains("局域网直连") && !direct.contains("重试直连"));
        v.live.mobile.control = false;
        v.live.watch = true;
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, h);
    click(&mut cx, h, 685., 363.);
    click(&mut cx, h, 460., 363.);
    assert!(events.is_empty());
}

#[test]
fn minimal_window_pause_and_network_controls_stay_local() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, events) = test_link();
    let view = cx
        .open_window(size(px(740.), px(560.)), |w, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.active = true;
                v.settings.reduce_motion = true;
                v.live.phase = Phase::Viewing;
                v.live.sid = "window-controls".into();
                v.live.peer = "长设备名称".repeat(8);
                v.live.link = Some(link);
                v.live.modern = true;
                v.live.controls.scale = Scale::Stretch;
                v.live.controls.diagnostics = true;
                v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(640, 360),
                )])));
                v
            })
        })
        .unwrap();
    let h = view.into();
    draw(&mut cx, h);
    for collapsed in [true, false, true] {
        click(&mut cx, h, 683., 532.);
        view.update(&mut cx, |v, _, _| {
            assert!(v.live.controls.diagnostics);
            assert_eq!(v.live.controls.diagnostics_collapsed, collapsed);
        })
        .unwrap();
    }
    let buttons = || {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                Outbound::Input {
                    event: super::Input::Button { down, .. },
                    ..
                } => Some(down),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    click(&mut cx, h, 710., 532.);
    counted_click(&mut cx, h, 711., 532., 2);
    assert!(
        buttons().is_empty(),
        "HUD close double-click reached the peer"
    );
    view.update(&mut cx, |v, _, _| {
        assert!(!v.live.controls.diagnostics);
        assert!(events.is_empty());
        v.send_key("a", true, false);
    })
    .unwrap();
    assert!(matches!(
        events.try_recv(),
        Ok(Outbound::Input {
            event: super::Input::Key { down: true, .. },
            ..
        })
    ));
    click(&mut cx, h, 482., 22.);
    assert!(matches!(
        events.try_recv(),
        Ok(Outbound::Input {
            event: super::Input::Release,
            ..
        })
    ));
    click(&mut cx, h, 370., 260.);
    view.update(&mut cx, |v, w, cx| {
        assert!(v.live.controls.paused && !v.can_control());
        assert!(v.live.controls.keys.is_empty() && events.is_empty());
        w.toggle_fullscreen();
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, h);
    click(&mut cx, h, 265., 529.);
    counted_click(&mut cx, h, 265., 529., 2);
    assert!(buttons().is_empty(), "resume double-click reached the peer");
    // A new double-click at the same spot still belongs to the remote app.
    for count in [1, 2] {
        counted_click(&mut cx, h, 265., 529., count);
        assert_eq!(buttons(), [true, false]);
    }
    view.update(&mut cx, |v, w, cx| {
        assert!(v.can_control());
        assert!(events.is_empty());
        w.toggle_fullscreen();
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, h);
    for paused in [true, false] {
        click(&mut cx, h, 482., 22.);
        view.update(&mut cx, |v, _, _| {
            assert_eq!(v.live.controls.paused, paused)
        })
        .unwrap();
    }
    view.update(&mut cx, |v, _, cx| {
        v.live.watch = true;
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, h);
    click(&mut cx, h, 482., 22.);
    click(&mut cx, h, 370., 260.);
    view.update(&mut cx, |v, _, _| {
        assert!(!v.can_control() && !v.live.controls.paused)
    })
    .unwrap();
    assert!(events.is_empty());
}

#[test]
fn fullscreen_handle_opens_locally_and_restores_the_whole_viewport() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, events) = test_link();
    let view = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.active = true;
                v.settings.reduce_motion = true;
                v.live.phase = Phase::Viewing;
                v.live.sid = "fullscreen".into();
                v.live.link = Some(link);
                v.live.controls.scale = Scale::Stretch;
                v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(640, 360),
                )])));
                w.toggle_fullscreen();
                v
            })
        })
        .unwrap();
    let h = view.into();
    draw(&mut cx, h);
    view.update(&mut cx, |v, w, _| {
        let bounds = v.live.controls.bounds.get();
        assert_eq!(bounds.origin, point(px(0.), px(0.)));
        assert_eq!(bounds.size, w.viewport_size());
    })
    .unwrap();
    click(&mut cx, h, 780., 8.);
    view.update(&mut cx, |v, _, _| assert!(v.live.controls.menu))
        .unwrap();
    click(&mut cx, h, 80., 120.);
    view.update(&mut cx, |v, _, _| assert!(!v.live.controls.menu))
        .unwrap();
    assert!(events.is_empty());
    // A drag across the remote image docks on the left without generating
    // a remote drag or opening the menu on button-up.
    let button = MouseButton::Left;
    let position = point(px(6.), px(280.));
    for event in [
        MouseMoveEvent {
            position: point(px(780.), px(8.)),
            pressed_button: None,
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseDownEvent {
            position: point(px(780.), px(8.)),
            button,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseMoveEvent {
            position,
            pressed_button: Some(button),
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseUpEvent {
            position,
            button,
            click_count: 1,
            modifiers: Default::default(),
        }
        .to_platform_input(),
    ] {
        cx.update_window(h, |_, w, cx| {
            w.dispatch_event(event, cx);
        })
        .unwrap();
        draw(&mut cx, h);
    }
    view.update(&mut cx, |v, _, _| {
        assert!(!v.live.controls.menu);
        assert!(!v.live.controls.handle.dragging());
    })
    .unwrap();
    click(&mut cx, h, 6., 280.);
    view.update(&mut cx, |v, _, _| assert!(v.live.controls.menu))
        .unwrap();
    click(&mut cx, h, 80., 120.);
    assert!(events.is_empty());
    click(&mut cx, h, 460., 0.);
    let mut seen = vec![];
    while let Ok(Outbound::Input { event, .. }) = events.try_recv() {
        if let crate::live::Input::Button { y, down, .. } = event {
            seen.push((y, down));
        }
    }
    assert_eq!(seen, [(0, true), (0, false)]);
}

#[test]
fn fullscreen_viewer_restores_window_on_disconnect_or_close() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let h = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            cx.new(|cx| Desktop::new(w, cx))
        })
        .unwrap();
    for event in [
        Some(Update::Message(Signal::Ended {
            sid: Some("test-session".into()),
            reason: "closed".into(),
        })),
        Some(Update::Failed("disconnected".into())),
        None,
    ] {
        h.update(&mut cx, |v, w, cx| {
            v.live.phase = Phase::Viewing;
            v.live.sid = "test-session".into();
            w.toggle_fullscreen();
            cx.notify();
        })
        .unwrap();
        if let Some(event) = event {
            h.update(&mut cx, |v, _, cx| v.receive_live(event, cx))
                .unwrap();
        } else {
            draw(&mut cx, h.into());
            click(&mut cx, h.into(), 869., 20.);
            h.update(&mut cx, |v, w, cx| {
                assert!(v.live.viewing() && !w.is_fullscreen());
                w.toggle_fullscreen();
                cx.notify();
            })
            .unwrap();
            draw(&mut cx, h.into());
            click(&mut cx, h.into(), 903., 20.);
        }
        cx.run_until_parked();
        h.update(&mut cx, |v, w, _| {
            assert!(!v.live.engaged());
            assert!(!w.is_fullscreen());
        })
        .unwrap();
    }
}

#[test]
fn disconnect_during_close_press_needs_a_new_click_to_close_the_app() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let h = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.live.phase = Phase::Viewing;
                v.live.sid = "ending-session".into();
                v
            })
        })
        .unwrap();
    draw(&mut cx, h.into());
    let position = point(px(903.), px(21.));
    let press = || {
        MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        }
        .to_platform_input()
    };
    let release = || {
        MouseUpEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            modifiers: Default::default(),
        }
        .to_platform_input()
    };
    cx.update_window(h.into(), |_, w, cx| w.dispatch_event(press(), cx))
        .unwrap();
    h.update(&mut cx, |v, _, cx| {
        v.receive_live(Update::Failed("disconnected".into()), cx)
    })
    .unwrap();
    draw(&mut cx, h.into());
    cx.update_window(h.into(), |_, w, cx| w.dispatch_event(release(), cx))
        .unwrap();
    draw(&mut cx, h.into());
    h.update(&mut cx, |v, _, _| assert!(!v.live.engaged()))
        .unwrap();
    // No tray in this test and no preceding mouse move over the caption.
    cx.update_window(h.into(), |_, w, cx| {
        w.dispatch_event(press(), cx);
        assert!(!w.dispatch_event(release(), cx).propagate);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(h.update(&mut cx, |_, _, _| ()).is_err());
}

#[test]
fn control_center_updates_the_live_session_without_forwarding_clicks() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, actions) = test_link();
    let mut desktop = None;
    let h: AnyWindowHandle = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            let app = cx.new(|cx| {
                let mut v = Desktop::new(w, cx);
                v.active = true;
                v.live.phase = Phase::Viewing;
                v.live.link = Some(link);
                v.live.modern = true;
                v.settings.reduce_motion = true;
                v.live.atlas = true;
                v.live.stats.received_any = true;
                v.live.regions = true;
                v.live.sid = "test-session".into();
                v.live.source_size = Some((2560, 1440));
                v.live.peer = "Test".into();
                v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(2560, 1440),
                )])));
                v
            });
            desktop = Some(app.clone());
            cx.new(|cx| gpui_base::Root::new(app, w, cx))
        })
        .unwrap()
        .into();
    let app = desktop.unwrap();
    cx.update(|cx| {
        let text = app.read(cx).diagnostics_summary(cx);
        assert!(!text.contains("test-session") && !text.contains("Test"));
        assert!(text.contains("多区域与滚动") && text.contains("接收"));
        assert!(!text.contains("视频状态"));
        assert!(text.contains("中转原因　原因未知"));
        app.update(cx, |v, cx| {
            v.live.stats.relay_reason = Some(crate::live::lan::TIMEOUT);
            assert!(v.diagnostics_summary(cx).contains("中转原因　直连握手超时"));
            v.live.stats.negotiating = true;
            assert!(!v.diagnostics_summary(cx).contains("中转原因"));
            v.live.stats.negotiating = false;
            v.live.stats.path = crate::live::MediaPath::Lan;
            assert!(!v.diagnostics_summary(cx).contains("中转原因"));
            assert!(v.quiet_note().is_none());
            v.live.stats.elapsed = 2;
            let quiet = v.diagnostics_summary(cx);
            assert!(quiet.contains("最近解码 —") && quiet.contains("静止时可能没有新帧"));
            v.live.stats.received_fps = 12.;
            assert!(v.quiet_note().is_none());
            assert!(v.diagnostics_summary(cx).contains("最近解码 —"));
            v.live.stats.fps = 10.;
            v.live.stats.decode_ms = 8.5;
            assert!(v.diagnostics_summary(cx).contains("最近解码 8.5 ms"));
            #[cfg(windows)]
            {
                v.live.stats.video_decoder = crate::live::VideoDecoder::D3d11;
                assert!(!v.diagnostics_summary(cx).contains("视频状态"));
                v.live.stats.avc = true;
                assert!(
                    v.diagnostics_summary(cx)
                        .contains("视频状态　D3D11 纹理解码")
                );
                v.live.stats.video_decoder = crate::live::VideoDecoder::SystemMemory;
                assert!(v.diagnostics_summary(cx).contains("视频状态　系统内存解码"));
                v.live.stats.avc = false;
                assert!(!v.diagnostics_summary(cx).contains("视频状态"));
            }
            v.live.stats.video_decoder = crate::live::VideoDecoder::Stopped;
            assert!(v.diagnostics_summary(cx).contains("本次连接已停用 H.264"));
            v.live.stats.avc = true;
            v.live.stats.fps = 0.;
            v.live.stats.received_fps = 0.;
            let waiting = v.diagnostics_summary(cx);
            assert_eq!(v.frame_summary(), "2560 × 1440 · 等待 JPEG");
            assert!(waiting.contains("传输格式　等待 JPEG"));
            assert!(!waiting.contains("静止时可能没有新帧"));
            v.live.stats.avc = false;
            assert_eq!(v.frame_summary(), "2560 × 1440 · JPEG");
            assert!(v.diagnostics_summary(cx).contains("JPEG · 多区域与滚动"));
            assert!(v.quiet_note().is_some());
            v.live.stats = Default::default();
            let previous = v.live.image.take();
            assert_eq!(v.frame_summary(), "等待画面");
            assert!(v.diagnostics_summary(cx).contains("传输格式　等待画面"));
            v.live.image = previous;
            assert_eq!(v.frame_summary(), "2560 × 1440");
            let early = v.diagnostics_summary(cx);
            assert!(early.contains("传输格式　等待统计") && !early.contains("JPEG"));
            v.live.stats.relay_reason = Some("error user@example.invalid 192.0.2.1:12345");
        });
    });
    // A 920-pixel logical stage at the headless window's 2x DPI fits a
    // 2560-pixel picture at 71.875%. UI redraws keep the same image ID.
    draw(&mut cx, h);
    draw(&mut cx, h);
    cx.update(|cx| {
        let text = app.read(cx).diagnostics_summary(cx);
        assert!(text.contains("窗口预绘 1 fps · 显示缩放 71.9%"), "{text}");
    });
    cx.advance_clock(std::time::Duration::from_secs(1));
    draw(&mut cx, h);
    cx.update(|cx| {
        let text = app.read(cx).diagnostics_summary(cx);
        assert!(text.contains("窗口预绘 0 fps · 显示缩放 71.9%"), "{text}");
    });
    click(&mut cx, h, 760., 20.);
    cx.update(|cx| assert!(app.read(cx).live.controls.menu));
    click(&mut cx, h, 630., 240.);
    click(&mut cx, h, 340., 240.);
    cx.update(|cx| {
        let copied = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(copied.contains("中转原因　原因未知"));
        assert!(copied.contains("窗口预绘 0 fps · 显示缩放 71.9%"));
        for private in [
            "test-session",
            "Test",
            "error",
            "user@",
            "192.0.2.1",
            "12345",
        ] {
            assert!(!copied.contains(private));
        }
    });
    click(&mut cx, h, 630., 71.);
    for (y, value) in [(190., 1440), (222., 1080), (318., 540)] {
        click(&mut cx, h, 340., y);
        let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(msg["type"], "profile");
        assert_eq!(msg["sid"], "test-session");
        assert_eq!(msg["height"], value);
        assert_eq!(msg["auto"], true);
    }
    click(&mut cx, h, 630., 112.);
    click(&mut cx, h, 340., 112.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["quality"], 95);
    assert_eq!(msg["mbps"], 30);
    assert_eq!(msg["auto"], false);
    click(&mut cx, h, 340., 281.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["fps"], 60);
    click(&mut cx, h, 630., 175.);
    click(&mut cx, h, 340., 265.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["mbps"], 2);
    assert_eq!(msg["fps"], 60);
    click(&mut cx, h, 630., 112.);
    click(&mut cx, h, 340., 482.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert!(msg.get("mbps").is_none());
    assert_eq!(msg["height"], 1080);
    assert_eq!(msg["auto"], true);
    for paused in [true, false] {
        click(&mut cx, h, 630., 208.);
        click(&mut cx, h, 340., 208.);
        cx.update(|cx| assert_eq!(app.read(cx).live.controls.paused, paused));
        if paused {
            click(&mut cx, h, 460., 363.);
            assert!(actions.is_empty());
        }
        click(&mut cx, h, 760., 20.);
    }
    click(&mut cx, h, 630., 144.);
    click(&mut cx, h, 340., 208.);
    cx.update(|cx| {
        let v = app.read(cx);
        assert!(v.live.controls.scale == Scale::Pixels(125));
        assert!(v.diagnostics_summary(cx).contains("显示缩放 125%"));
    });
    click(&mut cx, h, 760., 20.);
    click(&mut cx, h, 50., 300.);
    cx.update(|cx| assert!(!app.read(cx).live.controls.menu));
    assert!(actions.is_empty());
    click(&mut cx, h, 460., 363.);
    let mut buttons = Vec::new();
    while let Ok(Outbound::Input { event, .. }) = actions.try_recv() {
        if let crate::live::Input::Button { x, y, down, .. } = event {
            buttons.push((x, y, down));
        }
    }
    assert_eq!(buttons.len(), 2);
    assert!(buttons[0].2 && !buttons[1].2);
    assert!(buttons[0].0.abs_diff(32768) < 80);
    assert!(buttons[0].1.abs_diff(32768) < 80);
    cx.update(|cx| {
        app.update(cx, |v, cx| {
            v.live.controls.diagnostics = true;
            v.live.app_notice = Some((std::time::Instant::now(), "测试用临时消息".into()));
            cx.notify();
        })
    });
    draw(&mut cx, h);
    for (label, x, y) in [
        ("HUD", 860., 610.),
        ("notice", 460., 65.),
        ("viewport", 460., 363.),
    ] {
        click(&mut cx, h, x, y);
        if label == "viewport" {
            assert!(!actions.is_empty());
            while actions.try_recv().is_ok() {}
        } else {
            assert!(actions.is_empty(), "{label} passed input to the remote");
        }
    }
    // A legacy connection can store a preference, never send one.
    let path = std::env::temp_dir().join(format!("lp-legacy-{}.json", uuid::Uuid::new_v4()));
    cx.update(|cx| {
        app.update(cx, |v, cx| {
            v.live.modern = false;
            v.live.atlas = false;
            v.live.regions = false;
            v.live.tools = true;
            v.live.source_size = None;
            v.live.preference = Some(path.clone());
            v.live.controls.diagnostics = false;
            v.live.app_notice = None;
            cx.notify();
        })
    });
    draw(&mut cx, h);
    click(&mut cx, h, 760., 20.);
    click(&mut cx, h, 630., 71.);
    click(&mut cx, h, 330., 195.);
    cx.update(|cx| assert!(app.read(cx).live.controls.preset));
    click(&mut cx, h, 330., 292.);
    let data = crate::settings::read_config(&path).unwrap();
    assert_eq!(data["profile"]["height"], 540);
    std::fs::remove_file(path).unwrap();
    click(&mut cx, h, 50., 300.);
    assert!(actions.is_empty());
    cx.update(|cx| {
        app.update(cx, |v, cx| {
            v.live.watch = true;
            cx.notify();
        })
    });
    draw(&mut cx, h);
    click(&mut cx, h, 464., 650.);
    cx.update(|cx| {
        assert!(
            app.read(cx).live.controls.scale == Scale::Pixels(150),
            "zoom in"
        )
    });
    click(&mut cx, h, 521., 650.);
    cx.update(|cx| assert!(app.read(cx).live.controls.scale == Scale::Fit, "fit"));
    assert!(actions.is_empty());
    click(&mut cx, h, 464., 650.);
    cx.update(|cx| {
        assert!(
            app.read(cx).live.controls.scale == Scale::Pixels(100),
            "1:1"
        )
    });
    let button = MouseButton::Left;
    for event in [
        MouseDownEvent {
            position: point(px(420.), px(320.)),
            button,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseMoveEvent {
            position: point(px(380.), px(290.)),
            pressed_button: Some(button),
            modifiers: Default::default(),
        }
        .to_platform_input(),
        MouseUpEvent {
            position: point(px(380.), px(290.)),
            button,
            click_count: 1,
            modifiers: Default::default(),
        }
        .to_platform_input(),
    ] {
        cx.update_window(h, |_, w, cx| {
            w.dispatch_event(event, cx);
        })
        .unwrap();
        draw(&mut cx, h);
    }
    cx.update(|cx| {
        let pos = app.read(cx).live.controls.pan;
        assert!(pos.x > 0.5 && pos.y > 0.5, "pan {pos:?}")
    });
    assert!(actions.is_empty());
    click(&mut cx, h, 760., 20.);
    let image = cx.update(|cx| app.read(cx).live.image.clone().unwrap());
    cx.update_window(h, |_, w, _| assert!(w.has_image_atlas_entry(&image)))
        .unwrap();
    click(&mut cx, h, 630., 321.);
    cx.update_window(h, |_, w, _| assert!(!w.has_image_atlas_entry(&image)))
        .unwrap();
    let Outbound::Signal(end) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(end["type"], "end");
    assert_eq!(end["sid"], "test-session");
    cx.update(|cx| {
        let v = app.read(cx);
        assert!(!v.live.engaged());
        assert!(
            v.diagnostics_summary(cx)
                .contains("窗口预绘 0 fps · 显示缩放 —")
        );
    });
    assert!(actions.is_empty());

    // Reconnect and jump straight from the previous menu to X, without a
    // preceding mouse-move over the caption or a native WM_CLOSE.
    cx.update(|cx| {
        app.update(cx, |v, cx| {
            v.live.phase = Phase::Viewing;
            v.live.sid = "reconnected".into();
            cx.notify();
        });
    });
    draw(&mut cx, h);
    let position = point(px(903.), px(21.));
    cx.update_window(h, |_, w, cx| {
        let down = MouseDownEvent {
            position,
            button,
            click_count: 1,
            first_mouse: false,
            modifiers: Default::default(),
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count: 1,
            modifiers: Default::default(),
        };
        w.dispatch_event(down.to_platform_input(), cx);
        assert!(!w.dispatch_event(up.to_platform_input(), cx).propagate);
    })
    .unwrap();
    cx.update(|cx| assert!(!app.read(cx).live.engaged()));
    assert!(
        matches!(actions.try_recv(), Ok(Outbound::Signal(msg)) if msg["type"] == "end" && msg["sid"] == "reconnected")
    );
    assert!(actions.is_empty());
}

#[test]
#[ignore = "离线检查控制中心和兼容模式在两种窗口尺寸下的布局，需要 GPU"]
fn center_gallery() {
    use gpui_kit::PlatformHeadlessRenderer;
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
        || {
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn PlatformHeadlessRenderer>))
        },
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let out = std::env::temp_dir().join(format!("lumapier-center-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&out).unwrap();
    println!("控制中心预览 {}", out.display());
    for (width, height) in [(920, 680), (740, 560)] {
        let handle = cx
            .open_window(size(px(width as f32), px(height as f32)), |w, cx| {
                cx.new(|cx| Desktop::new(w, cx))
            })
            .unwrap();
        use super::panel::Section::*;
        for (mode, modern, preset, section) in [
            ("hd", true, false, Display),
            ("q", true, false, Quality),
            ("s", true, false, Sizing),
            ("bw", true, false, Bandwidth),
            ("tools", true, false, Tools),
            ("more", true, false, More),
            ("hud-stopped", true, false, More),
            ("hud-wait", true, false, More),
            ("hud-video", true, false, More),
            ("hud-compact", true, false, More),
            ("legacy", false, false, Display),
            ("preset", false, true, Display),
            ("fullscreen", true, false, Tools),
            ("fullscreen-paused", true, false, Tools),
            ("fullscreen-menu", true, false, Tools),
            ("phone", true, false, Tools),
            ("phone-paused", true, false, Tools),
            ("phone-tools", true, false, Tools),
            ("phone-quality", true, false, Quality),
            ("phone-relay", true, false, More),
        ] {
            handle
                .update(&mut cx, |v, w, cx| {
                    if mode.starts_with("fullscreen") != w.is_fullscreen() {
                        w.toggle_fullscreen();
                    }
                    v.settings.reduce_motion = true;
                    v.active = true;
                    v.live.phase = Phase::Viewing;
                    let phone = mode.starts_with("phone");
                    v.live.peer = if phone {
                        "测试手机"
                    } else {
                        "设计工作站"
                    }
                    .into();
                    v.live.mobile.mobile = phone;
                    v.live.mobile.control = phone;
                    v.live.mobile.mobile_lan = phone;
                    v.live.same = phone;
                    v.live.profile = v.live.session_profile(Default::default());
                    v.live.stats = crate::live::Stats::default();
                    v.live.stats.received_any = true;
                    if phone {
                        v.live.stats.fps = 15.;
                        v.live.stats.received_fps = 15.;
                        if mode == "phone-relay" {
                            v.live.stats.relay_reason = Some(crate::live::lan::TIMEOUT);
                        } else {
                            v.live.stats.path = crate::live::MediaPath::Lan;
                        }
                    }
                    if mode == "more" {
                        v.live.stats.path = crate::live::MediaPath::Tailnet;
                        v.live.stats.region_pct = Some(80);
                    }
                    let hud = mode.starts_with("hud-");
                    if hud {
                        let stats = &mut v.live.stats;
                        stats.elapsed = 46;
                        stats.avc = mode != "hud-stopped";
                        if matches!(mode, "hud-video" | "hud-compact") {
                            stats.path = crate::live::MediaPath::Lan;
                            stats.rtt_ms = Some(12);
                            stats.kbps = 4100.;
                            stats.loss = Some(0.);
                            stats.received_fps = 30.;
                            stats.fps = 29.;
                            #[cfg(windows)]
                            {
                                stats.video_decoder = crate::live::VideoDecoder::SystemMemory;
                            }
                        } else {
                            stats.video_decoder = crate::live::VideoDecoder::Stopped;
                            stats.relay_reason = Some(crate::live::lan::TIMEOUT);
                            stats.region_pct = (!stats.avc).then_some(80);
                        }
                    }
                    v.live.modern = modern;
                    v.live.regions = modern && !phone;
                    v.live.atlas = modern && !phone;
                    v.live.controls.section = Some(section);
                    v.live.tools = true;
                    v.live.source_size = (modern && !phone).then_some((1920, 1080));
                    v.live.controls.paused = mode.ends_with("-paused");
                    v.live.controls.menu =
                        !hud && mode != "fullscreen" && mode != "phone" && !v.live.controls.paused;
                    v.live.controls.diagnostics = hud;
                    v.live.controls.diagnostics_collapsed = mode == "hud-compact";
                    v.live.controls.preset = preset;
                    let page = if phone {
                        image::RgbaImage::from_pixel(720, 1280, image::Rgba([91, 64, 39, 255]))
                    } else {
                        let (w, h) = if modern { (1920, 1080) } else { (1600, 900) };
                        image::RgbaImage::from_pixel(w, h, image::Rgba([103, 77, 43, 255]))
                    };
                    v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(page)])));
                    cx.notify();
                })
                .unwrap();
            for _ in 0..3 {
                draw(&mut cx, handle.into());
            }
            let image = cx.capture_screenshot(handle.into()).unwrap();
            assert!(image.width() >= width && image.height() >= height);
            image::imageops::thumbnail(&image, width, height)
                .save(out.join(format!("{mode}-{width}.png")))
                .unwrap();
        }
    }
}

#[test]
#[ignore = "使用无头 GPU 验证实际大小、物理像素与平移，未连接远程设备"]
fn native_size_keeps_one_pixel_strokes_at_fractional_dpi() {
    use gpui_kit::PlatformHeadlessRenderer;
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
        || {
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn PlatformHeadlessRenderer>))
        },
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let handle = cx
        .open_window(size(px(921.), px(681.)), |w, cx| {
            cx.new(|cx| Desktop::new(w, cx))
        })
        .unwrap();
    // Check phase as well as sharpness. Gray avoids a channel-order dependency.
    let value = |x: u32, y: u32| {
        let black = (x ^ y ^ (x / 13) ^ (y / 23)) & 1 == 0;
        if black { 0u8 } else { 255 }
    };
    for (width, height) in [(640, 360), (1920, 1440)] {
        let source = image::RgbaImage::from_fn(width, height, |x, y| {
            let shade = value(x, y);
            image::Rgba([shade, shade, shade, 255])
        });
        let frame = Arc::new(RenderImage::new(vec![image::Frame::new(source)]));
        for (dpi, pan) in [
            (1., 0.5),
            (1.25, 0.5),
            (1.25, 0.317),
            (1.5, 0.647),
            (1.75, 0.5),
            (2., 0.81),
        ] {
            handle
                .update(&mut cx, |v, w, cx| {
                    w.set_scale_factor(dpi);
                    v.settings.reduce_motion = true;
                    v.active = true;
                    v.live.phase = Phase::Viewing;
                    v.live.controls.scale = Scale::Pixels(100);
                    v.live.controls.pan = point(pan, pan);
                    v.live.image = Some(frame.clone());
                    cx.notify();
                })
                .unwrap();
            for _ in 0..2 {
                draw(&mut cx, handle.into());
            }
            let b = handle
                .update(&mut cx, |v, w, _| {
                    assert_eq!(w.scale_factor(), dpi);
                    v.live.controls.bounds.get()
                })
                .unwrap();
            let integer = |p: gpui_kit::Pixels| {
                let physical = f32::from(p) * dpi;
                assert!(
                    (physical - physical.round()).abs() < 0.001,
                    "{dpi} {pan} {b:?}"
                );
                physical.round() as i32
            };
            let left = integer(b.origin.x);
            let top = integer(b.origin.y);
            assert_eq!(
                (integer(b.size.width), integer(b.size.height)),
                (width as i32, height as i32)
            );
            // The test backbuffer remains 2x. Read the interior of the actual
            // scaled scene in device coordinates without resizing the result.
            let image = cx.capture_screenshot(handle.into()).unwrap();
            let mut worst = 0;
            let mut mismatches = 0u32;
            let mid_x = (921. * dpi * 0.5) as i32;
            let mid_y = (681. * dpi * 0.5) as i32;
            for y in mid_y - 96..mid_y + 96 {
                for x in mid_x - 96..mid_x + 96 {
                    let expected = value((x - left) as u32, (y - top) as u32);
                    let actual = image.get_pixel(x as u32, y as u32)[0];
                    let delta = actual.abs_diff(expected);
                    worst = worst.max(delta);
                    mismatches += u32::from(delta > 2);
                }
            }
            println!(
                "source={width}x{height} dpi={dpi} pan={pan} origin={left},{top} worst={worst} mismatches={mismatches}"
            );
            assert_eq!(
                mismatches, 0,
                "unexpected interpolation or shift at {dpi}x and pan {pan}"
            );
        }
    }
}

#[test]
fn fit_clicks_follow_the_rendered_edges_not_the_fractional_letterbox() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    // With the 46-pixel toolbar, 920×680 fits 16:9 at y=104.25..621.75,
    // painted on rows 104..=621. One extra row shifts the top to 105.
    for (height, wide, dpi, first, end) in [
        (680., true, 1., 104., 622.),
        (681., true, 1., 105., 622.),
        (680., false, 1., 37., 883.),
        (681., false, 1., 37., 883.),
        (738., true, 1.25, 166., 813.),
    ] {
        let (link, events) = test_link();
        let (w, h) = if wide { (1920, 1080) } else { (1280, 960) };
        let view = cx
            .open_window(size(px(920.), px(height)), |window, cx| {
                cx.new(|cx| {
                    let mut v = Desktop::new(window, cx);
                    v.active = true;
                    v.live.phase = Phase::Viewing;
                    v.live.link = Some(link);
                    v.live.sid = "fit".into();
                    v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                        image::RgbaImage::new(w, h),
                    )])));
                    v
                })
            })
            .unwrap();
        view.update(&mut cx, |_, window, cx| {
            window.set_scale_factor(dpi);
            cx.notify();
        })
        .unwrap();
        draw(&mut cx, view.into());
        for p in [first - 1., first, end - 1., end] {
            let (x, y) = if wide {
                (460., p / dpi)
            } else {
                (p / dpi, 340.)
            };
            click(&mut cx, view.into(), x, y);
            let mut seen = Vec::new();
            while let Ok(msg) = events.try_recv() {
                if let Outbound::Input {
                    event: crate::live::Input::Button { x, y, down, .. },
                    ..
                } = msg
                {
                    seen.push((if wide { y } else { x }, down));
                }
            }
            let expected = if p == first {
                vec![(0, true), (0, false)]
            } else if p == end - 1. {
                vec![(u16::MAX, true), (u16::MAX, false)]
            } else {
                Vec::new()
            };
            assert_eq!(seen, expected, "height={height} wide={wide} p={p}");
        }
    }
}

// The WGPU headless atlas doesn't implement SpriteAtlas::contains.
// Exercise disposal on GPUI's inspectable test atlas instead.
#[cfg(target_arch = "x86_64")]
#[test]
fn fit_uses_only_the_current_preview_and_releases_both_textures() {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let image = |w, h| {
        Arc::new(RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(w, h),
        )]))
    };
    let full = image(1920, 1080);
    let small = image(920, 518);
    let view = cx
        .open_window(size(px(920.), px(680.)), |window, cx| {
            cx.new(|cx| {
                let mut v = Desktop::new(window, cx);
                v.active = true;
                v.live.phase = Phase::Viewing;
                v.live.sid = "fit".into();
                v
            })
        })
        .unwrap();
    view.update(&mut cx, |v, w, cx| {
        w.set_scale_factor(1.);
        for sid in ["stale", "fit"] {
            v.receive_live(
                Update::Fitted(sid.into(), full.clone(), small.clone(), None),
                cx,
            );
            assert_eq!(v.live.fitted.is_some(), sid == "fit");
        }
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, view.into());
    view.update(&mut cx, |_, w, cx| {
        assert!(w.has_image_atlas_entry(&small) && !w.has_image_atlas_entry(&full));
        w.set_scale_factor(1.25);
        cx.notify();
    })
    .unwrap();
    draw(&mut cx, view.into());
    view.update(&mut cx, |v, w, cx| {
        assert!(w.has_image_atlas_entry(&full));
        v.live.end(cx);
    })
    .unwrap();
    cx.run_until_parked();
    view.update(&mut cx, |_, w, _| {
        assert!(!w.has_image_atlas_entry(&small) && !w.has_image_atlas_entry(&full));
    })
    .unwrap();
}

#[cfg(target_arch = "x86_64")]
#[test]
fn fit_restores_a_static_image_if_hidden_during_resize() {
    use gpui_kit::{TestAppContext, TestDispatcher, WindowVisibility};
    if !is_x86_feature_detected!("avx2") {
        return;
    }
    let mut cx = TestAppContext::build_with_text_system(
        TestDispatcher::new(0),
        None,
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
    );
    cx.dispatcher.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, _) = test_link();
    let viewport = link.viewport.clone();
    let full = Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::new(1920, 1080),
    )]));
    let view = cx.open_window(size(px(920.), px(680.)), |window, cx| {
        let mut v = Desktop::new(window, cx);
        v.active = true;
        v.live.phase = Phase::Viewing;
        v.live.link = Some(link);
        v.live.image = Some(full.clone());
        v
    });
    let draw = |cx: &mut TestAppContext| {
        cx.update_window(view.into(), |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        cx.run_until_parked();
    };
    view.update(&mut cx, |_, w, cx| {
        w.set_scale_factor(1.);
        cx.notify();
    })
    .unwrap();
    draw(&mut cx);
    cx.simulate_window_visibility_change(view.into(), WindowVisibility::Hidden);
    cx.dispatcher
        .advance_clock(std::time::Duration::from_millis(250));
    assert!(
        crate::live::fit::Filter::default()
            .preview(&full, &viewport)
            .is_none()
    );
    view.update(&mut cx, |v, _, _| assert!(v.live.fitted.is_none()))
        .unwrap();
    cx.simulate_window_visibility_change(view.into(), WindowVisibility::Visible);
    draw(&mut cx);
    cx.dispatcher
        .advance_clock(std::time::Duration::from_millis(250));
    draw(&mut cx);
    view.update(&mut cx, |v, w, _| {
        let fitted = v.live.fitted.as_ref().unwrap();
        assert_eq!(fitted.size(0).width.0, 920);
        assert!(w.has_image_atlas_entry(fitted));
        assert!(Arc::ptr_eq(v.live.image.as_ref().unwrap(), &full));
    })
    .unwrap();
}

#[cfg(target_arch = "x86_64")]
#[test]
#[ignore = "使用无头 GPU 验证小窗滤波和原图切换"]
fn fitted_preview_matches_the_uploaded_pixels_and_keeps_the_source() {
    use crate::live::fit::Filter;
    use gpui_kit::PlatformHeadlessRenderer;
    if !is_x86_feature_detected!("avx2") {
        return;
    }
    let mut cx = HeadlessAppContext::with_platform(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
        || {
            gpui_wgpu::WgpuHeadlessRenderer::new()
                .map(|r| Some(Box::new(r) as Box<dyn PlatformHeadlessRenderer>))
        },
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let mut filter = Filter::default();
    let page = image::RgbaImage::from_fn(1920, 1080, |x, y| {
        let v = if (x ^ y ^ (x / 7) ^ (y / 5)) & 1 == 0 {
            22
        } else {
            245
        };
        image::Rgba([v, v, v, 255])
    });
    let full = Arc::new(RenderImage::new(vec![image::Frame::new(page)]));
    for (height, dpi) in [
        (680., 1.),
        (681., 1.),
        (680., 1.25),
        (738., 1.25),
        (681., 1.5),
    ] {
        let (link, _) = test_link();
        let viewport = link.viewport.clone();
        let handle = cx
            .open_window(size(px(920.), px(height)), |window, cx| {
                cx.new(|cx| {
                    let mut v = Desktop::new(window, cx);
                    v.active = true;
                    v.live.phase = Phase::Viewing;
                    v.live.sid = "fit".into();
                    v.live.link = Some(link);
                    v.live.image = Some(full.clone());
                    v
                })
            })
            .unwrap();
        handle
            .update(&mut cx, |_, w, cx| {
                w.set_scale_factor(dpi);
                cx.notify();
            })
            .unwrap();
        draw(&mut cx, handle.into());
        let raw = cx.capture_screenshot(handle.into()).unwrap();
        let before = handle
            .update(&mut cx, |v, _, _| v.live.controls.bounds.get())
            .unwrap();
        let small = filter.preview(&full, &viewport).unwrap();
        handle
            .update(&mut cx, |v, _, cx| {
                v.receive_live(
                    Update::Fitted(
                        "fit".into(),
                        full.clone(),
                        small.clone(),
                        Some((1920, 1080)),
                    ),
                    cx,
                );
                cx.notify();
            })
            .unwrap();
        draw(&mut cx, handle.into());
        let b = handle
            .update(&mut cx, |v, _, _| {
                assert!(Arc::ptr_eq(v.live.fitted.as_ref().unwrap(), &small));
                assert_eq!(v.frame_size_label(), "1920 × 1080");
                v.live.controls.bounds.get()
            })
            .unwrap();
        let phys = |p: gpui_kit::Pixels| (f32::from(p) * dpi).round() as u32;
        assert_eq!(before.map(phys), b.map(phys));
        let (left, top) = (phys(b.origin.x), phys(b.origin.y));
        let (width, height) = (phys(b.size.width), phys(b.size.height));
        assert_eq!(width as i32, small.size(0).width.0);
        assert_eq!(height as i32, small.size(0).height.0);
        let rendered = cx.capture_screenshot(handle.into()).unwrap();
        let pixels = small.as_bytes(0).unwrap();
        let mut old_error = 0u64;
        let mut worst = 0;
        for y in 0..height {
            for x in 0..width {
                let expected = pixels[((y * width + x) * 4) as usize];
                old_error += u64::from(raw.get_pixel(left + x, top + y)[0].abs_diff(expected));
                worst = worst.max(rendered.get_pixel(left + x, top + y)[0].abs_diff(expected));
            }
        }
        println!(
            "fit={width}×{height} dpi={dpi} raw_mae={:.2} fitted_max={worst}",
            old_error as f64 / f64::from(width * height)
        );
        assert!(worst <= 1, "second scaling or pixel offset at {dpi}x");
        handle
            .update(&mut cx, |v, _, cx| {
                v.live.controls.scale = Scale::Pixels(100);
                cx.notify();
            })
            .unwrap();
        draw(&mut cx, handle.into());
        assert!(filter.preview(&full, &viewport).is_none());
        handle
            .update(&mut cx, |v, _, cx| {
                assert!(Arc::ptr_eq(v.live.image.as_ref().unwrap(), &full));
                v.live.end(cx);
                assert!(v.live.fitted.is_none());
            })
            .unwrap();
        cx.run_until_parked();
    }
}
