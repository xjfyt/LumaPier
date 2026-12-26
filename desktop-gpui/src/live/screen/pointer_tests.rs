use super::Desktop;
use crate::live::{Outbound, Phase, transport::tests::test_link};
use gpui_kit::{
    AppContext, Bounds, Context, HeadlessAppContext, Modifiers, MouseButton, MouseMoveEvent,
    RenderImage, point, px, size,
};
use serde_json::{Value, json};
use std::sync::Arc;

fn inputs(run: impl FnOnce(&mut Desktop, &mut Context<Desktop>)) -> Vec<Value> {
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
    while let Ok(Outbound::Signal(msg)) = actions.try_recv() {
        events.push(msg["event"].clone());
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
