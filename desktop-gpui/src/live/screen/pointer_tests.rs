use super::Desktop;
use crate::live::{MediaPath, Outbound, Phase, Stats, Update, transport::tests::test_link};
use gpui_kit::{
    AppContext, Bounds, Context, HeadlessAppContext, Keystroke, Modifiers, MouseButton,
    MouseMoveEvent, RenderImage, point, px, size,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn inputs(run: impl FnOnce(&mut Desktop, &mut Context<Desktop>)) -> Vec<Value> {
    packets(run).into_iter().map(|(_, event)| event).collect()
}

fn packets(run: impl FnOnce(&mut Desktop, &mut Context<Desktop>)) -> Vec<(u64, Value)> {
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(crate::ui::apply_theme);
    let (link, actions) = test_link();
    let window = cx
        .open_window(size(px(920.), px(680.)), |w, cx| {
            cx.new(|cx| Desktop::new(w, cx))
        })
        .unwrap();
    window
        .update(&mut cx, |v, _, cx| {
            v.active = true;
            v.live.phase = Phase::Viewing;
            v.live.link = Some(link);
            v.live.image = Some(Arc::new(RenderImage::new(vec![image::Frame::new(
                image::RgbaImage::new(101, 101),
            )])));
            v.live
                .controls
                .bounds
                .set(Bounds::new(point(px(0.), px(0.)), size(px(101.), px(101.))));
            run(v, cx);
        })
        .unwrap();
    let mut events = Vec::new();
    while let Ok(Outbound::Input { event, epoch, .. }) = actions.try_recv() {
        events.push((epoch, json!(event)));
    }
    events
}

fn motion(x: f32, pressed_button: Option<MouseButton>) -> MouseMoveEvent {
    MouseMoveEvent {
        position: point(px(x), px(100. - x)),
        pressed_button,
        modifiers: Modifiers::default(),
    }
}

fn button(x: u16, button: u8, down: bool) -> Value {
    json!({"kind":"button","x":x,"y":u16::MAX - x,"button":button,"down":down})
}

#[test]
fn android_shortcuts_ignore_typing_and_hover_and_respect_the_grant() {
    let events = inputs(|v, cx| {
        v.live.same = true;
        v.live.modern = true;
        v.live.mobile.mobile = true;
        v.live.mobile.control = true;
        let shortcut = Keystroke {
            key: "escape".into(),
            ..Default::default()
        };
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        v.live_motion(&motion(50., None), cx);
        for stroke in [
            Keystroke {
                key: "a".into(),
                ..Default::default()
            },
            Keystroke {
                key: "home".into(),
                modifiers: ctrl,
                ..Default::default()
            },
            shortcut.clone(),
        ] {
            v.live_key(&stroke, true, cx);
            v.live_key(&stroke, true, cx);
            v.live_key(&stroke, false, cx);
        }
        let wheel = gpui_kit::ScrollWheelEvent {
            position: point(px(100.), px(0.)),
            delta: gpui_kit::ScrollDelta::Lines(point(0., -3.)),
            modifiers: ctrl,
            ..Default::default()
        };
        v.live_wheel(&wheel);
        v.live.mobile.control = false;
        v.live_key(&shortcut, true, cx);
        v.live_wheel(&wheel);
    });
    assert_eq!(
        events,
        [
            json!({"kind":"key","key":"escape","down":true}),
            json!({"kind":"key","key":"escape","down":false}),
            json!({"kind":"scroll","x":65535,"y":0,"delta":-1})
        ]
    );
}

#[test]
fn cutover_cancels_a_drag_and_resyncs_ctrl_on_the_next_shortcut() {
    let events = packets(|v, cx| {
        v.live.sid = "current".into();
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        v.live_button(point(px(0.), px(100.)), 0, true, ctrl);
        v.live.controls.pending = Some((123, 456));
        v.receive_live(Update::InputReset("stale".into(), 1), cx);
        let stats = Stats {
            path: MediaPath::Lan,
            ..Default::default()
        };
        v.receive_live(Update::Stats("current".into(), stats), cx);
        assert_eq!(v.live.input_epoch, 0);
        assert!(v.live.controls.buttons[0]);
        v.receive_live(Update::InputReset("current".into(), 1), cx);
        assert!(v.live.controls.pending.is_none());
        assert!(!v.live.controls.buttons[0]);
        // This up belongs to the abandoned drag, not a new click.
        v.live_button(point(px(100.), px(0.)), 0, false, ctrl);
        v.receive_live(Update::InputReset("current".into(), 2), cx);
        assert_eq!(v.live.input_epoch, 2);
        let stroke = Keystroke {
            key: "c".into(),
            modifiers: ctrl,
            ..Default::default()
        };
        v.live_key(&stroke, true, cx);
        v.live_key(&stroke, false, cx);
    });
    let ctrl = json!({"kind":"key","key":"control","down":true});
    assert_eq!(
        events,
        [
            (0, ctrl.clone()),
            (0, button(0, 0, true)),
            (2, ctrl),
            (2, json!({"kind":"key","key":"c","down":true})),
            (2, json!({"kind":"key","key":"c","down":false})),
        ]
    );
}

#[test]
fn unpressed_motion_recovers_the_old_position_before_the_next_click() {
    let mut events = inputs(|v, cx| {
        v.live_button(point(px(100.), px(0.)), 0, true, Modifiers::default());
        let moved = motion(0., None);
        v.live_motion(&moved, cx);
        v.live_button(moved.position, 0, true, moved.modifiers);
        v.live_button(moved.position, 0, false, moved.modifiers);
    });
    // The move can be sent immediately or coalesced into the next click.
    if events.len() == 5 {
        assert_eq!(events.remove(2), json!({"kind":"move","x":0,"y":65535}));
    }
    assert_eq!(
        events,
        [
            button(u16::MAX, 0, true),
            button(u16::MAX, 0, false),
            button(0, 0, true),
            button(0, 0, false),
        ]
    );
}

#[test]
fn held_motion_and_duplicate_down_do_not_split_a_drag() {
    let events = inputs(|v, cx| {
        let drag = motion(100., Some(MouseButton::Left));
        v.live_button(point(px(0.), px(100.)), 0, true, drag.modifiers);
        v.live_button(drag.position, 0, true, drag.modifiers);
        v.live.controls.last_move = None;
        v.live_motion(&drag, cx);
        v.live_button(drag.position, 0, false, drag.modifiers);
        v.live_button(drag.position, 0, false, drag.modifiers);
    });
    assert_eq!(
        events,
        [
            button(0, 0, true),
            json!({"kind":"move","x":65535,"y":0}),
            button(u16::MAX, 0, false),
        ]
    );
}

#[test]
fn recovery_releases_only_mouse_buttons_at_the_last_drag_point() {
    let events = inputs(|v, cx| {
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        for button in [0, 1] {
            v.live_button(point(px(0.), px(100.)), button, true, shift);
        }
        v.live.controls.last_move = None;
        v.live_motion(&motion(100., Some(MouseButton::Left)), cx);
        assert_eq!(v.live.controls.buttons, [true, true, false]);
        v.live_motion(&motion(150., None), cx);
        assert!(v.live.controls.pending.is_none());
        assert!(v.live.controls.keys.contains("shift"));
    });
    assert_eq!(
        events,
        [
            json!({"kind":"key","key":"shift","down":true}),
            button(0, 0, true),
            button(0, 1, true),
            json!({"kind":"move","x":65535,"y":0}),
            button(u16::MAX, 0, false),
            button(u16::MAX, 1, false),
        ]
    );
}
