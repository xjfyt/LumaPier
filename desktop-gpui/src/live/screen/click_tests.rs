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
            click_count: 1,
            first_mouse: false,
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
        cx.update_window(h, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .unwrap();
        draw(cx, h);
    }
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
        assert!(text.contains("中转原因　原因未知"));
        app.update(cx, |v, cx| {
            v.live.stats.relay_reason = Some(crate::live::lan::TIMEOUT);
            assert!(v.diagnostics_summary(cx).contains("中转原因　直连握手超时"));
            v.live.stats.negotiating = true;
            assert!(!v.diagnostics_summary(cx).contains("中转原因"));
            v.live.stats.negotiating = false;
            v.live.stats.path = crate::live::MediaPath::Lan;
            assert!(!v.diagnostics_summary(cx).contains("中转原因"));
            v.live.stats = Default::default();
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
    click(&mut cx, h, 630., 230.);
    click(&mut cx, h, 340., 514.);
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
    click(&mut cx, h, 630., 61.);
    for (y, value) in [(180., 1440), (212., 1080), (308., 540)] {
        click(&mut cx, h, 340., y);
        let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!(msg["type"], "profile");
        assert_eq!(msg["sid"], "test-session");
        assert_eq!(msg["height"], value);
        assert_eq!(msg["auto"], true);
    }
    click(&mut cx, h, 630., 102.);
    click(&mut cx, h, 340., 102.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["quality"], 95);
    assert_eq!(msg["mbps"], 30);
    assert_eq!(msg["auto"], false);
    click(&mut cx, h, 340., 271.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["fps"], 60);
    click(&mut cx, h, 630., 165.);
    click(&mut cx, h, 340., 255.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(msg["mbps"], 2);
    assert_eq!(msg["fps"], 60);
    click(&mut cx, h, 630., 102.);
    click(&mut cx, h, 340., 472.);
    let Outbound::Signal(msg) = actions.try_recv().unwrap() else {
        panic!()
    };
    assert!(msg.get("mbps").is_none());
    assert_eq!(msg["height"], 1080);
    assert_eq!(msg["auto"], true);
    for paused in [true, false] {
        click(&mut cx, h, 630., 198.);
        click(&mut cx, h, 340., 198.);
        cx.update(|cx| assert_eq!(app.read(cx).live.controls.paused, paused));
        if paused {
            click(&mut cx, h, 460., 360.);
            assert!(actions.is_empty());
        }
        click(&mut cx, h, 760., 20.);
    }
    click(&mut cx, h, 630., 134.);
    click(&mut cx, h, 340., 198.);
    cx.update(|cx| {
        let v = app.read(cx);
        assert!(v.live.controls.scale == Scale::Pixels(125));
        assert!(v.diagnostics_summary(cx).contains("显示缩放 125%"));
    });
    click(&mut cx, h, 760., 20.);
    click(&mut cx, h, 50., 300.);
    cx.update(|cx| assert!(!app.read(cx).live.controls.menu));
    assert!(actions.is_empty());
    click(&mut cx, h, 460., 360.);
    let mut buttons = Vec::new();
    while let Ok(Outbound::Signal(msg)) = actions.try_recv() {
        if msg["event"]["kind"] == "button" {
            buttons.push(msg["event"].clone());
        }
    }
    assert_eq!(buttons.len(), 2);
    assert_eq!(buttons[0]["down"], true);
    assert_eq!(buttons[1]["down"], false);
    for a in ["x", "y"] {
        assert!(buttons[0][a].as_u64().unwrap().abs_diff(32768) < 80);
    }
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
        ("viewport", 460., 360.),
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
    click(&mut cx, h, 630., 61.);
    click(&mut cx, h, 330., 222.);
    cx.update(|cx| assert!(app.read(cx).live.controls.preset));
    click(&mut cx, h, 330., 282.);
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
    click(&mut cx, h, 630., 311.);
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
            ("legacy", false, false, Display),
            ("preset", false, true, Display),
        ] {
            handle
                .update(&mut cx, |v, _, cx| {
                    v.settings.reduce_motion = true;
                    v.active = true;
                    v.live.phase = Phase::Viewing;
                    v.live.peer = "设计工作站".into();
                    v.live.stats = crate::live::Stats::default();
                    if mode == "more" {
                        v.live.stats.path = crate::live::MediaPath::Tailnet;
                        v.live.stats.region_pct = Some(80);
                    }
                    v.live.modern = modern;
                    v.live.regions = modern;
                    v.live.atlas = modern;
                    v.live.controls.section = Some(section);
                    v.live.tools = true;
                    v.live.source_size = modern.then_some((1920, 1080));
                    v.live.controls.menu = true;
                    v.live.controls.preset = preset;
                    let (w, h) = if modern { (1920, 1080) } else { (1600, 900) };
                    v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                        image::RgbaImage::new(w, h),
                    )])));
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
