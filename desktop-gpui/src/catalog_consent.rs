//! Host approval is scoped to one pending request. Closing without an
//! explicit selection rejects it, including Escape and backdrop dismissal.
use super::*;
use component::{
    Disableable, IconName as Glyph, WindowExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    dialog::DialogEntrance,
    h_flex,
    scroll::ScrollableElement,
    v_flex,
};
use gpui_kit::prelude::*;

struct SharePicker {
    owner: WeakEntity<Desktop>,
    rid: String,
    icons: Vec<Option<Arc<Image>>>,
    watch: Option<Subscription>,
}

impl Desktop {
    pub(super) fn catalog_banner(&self, cx: &Context<Self>) -> Div {
        let Some((rid, peer, apps, _)) = self.catalog.offer() else {
            return div();
        };
        let reject = rid.to_owned();
        let review = rid.to_owned();
        let action = match apps {
            None => "正在查找应用…",
            Some([]) => "暂无可分享应用",
            Some(_) => "选择应用",
        };
        h_flex()
            .w_full()
            .flex_none()
            .px_4()
            .py_2()
            .gap_2()
            .bg(rgb(0xe5f0ff))
            .text_color(rgb(ui::INK))
            .child(ui::glyph(Glyph::LayoutDashboard, ui::BLUE))
            .child(div().min_w_0().truncate().child(peer.to_owned()))
            .child(div().flex_none().child("请求添加本机应用到快速启动"))
            .child(div().flex_1())
            .child(
                Button::new("reject-share")
                    .label("拒绝")
                    .on_click(cx.listener(move |v, _, _, cx| v.decide_share(&reject, false, cx))),
            )
            .child(
                Button::new("review-share")
                    .primary()
                    .label(action)
                    .disabled(apps.is_none_or(|apps| apps.is_empty()))
                    .on_click(cx.listener(move |v, _, w, cx| v.review_share(&review, w, cx))),
            )
    }

    fn review_share(&self, request: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some((rid, _, Some(apps), _)) = self.catalog.offer() else {
            return;
        };
        if rid != request || apps.is_empty() || w.has_active_dialog(cx) {
            return;
        }
        let desktop = cx.entity();
        let page = cx.new(|cx: &mut Context<SharePicker>| {
            let watch = cx.observe_in(&desktop, w, |picker, owner, w, cx| {
                // A withdrawal, session change or timeout must also dismiss
                // this sheet without touching a subsequent request.
                if owner
                    .read(cx)
                    .catalog
                    .offer()
                    .is_some_and(|(id, ..)| id == picker.rid)
                {
                    cx.notify();
                } else if picker.watch.take().is_some() {
                    w.close_dialog(cx);
                }
            });
            SharePicker {
                owner: desktop.downgrade(),
                rid: rid.to_owned(),
                icons: apps.iter().map(detail::app_icon).collect(),
                watch: Some(watch),
            }
        });
        let entrance = if self.settings.reduce_motion {
            DialogEntrance::None
        } else {
            DialogEntrance::FadeSlide
        };
        w.open_dialog(cx, move |dialog, _, _| {
            let picker = page.clone();
            dialog
                .w(px(500.))
                .p_0()
                .entrance(entrance)
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, _, cx| {
                    picker.update(cx, |p, cx| p.finish(false, cx));
                    true
                })
                .child(page.clone())
        });
    }
}

impl SharePicker {
    fn finish(&mut self, allow: bool, cx: &mut Context<Self>) {
        if self.watch.take().is_some() {
            let _ = self
                .owner
                .update(cx, |v, cx| v.decide_share(&self.rid, allow, cx));
        }
    }
}

// Keep the server-assigned ID visible even when a long device name truncates.
fn requester(peer: &str) -> Div {
    let (name, id) = peer
        .rsplit_once(" · ")
        .filter(|(_, id)| account::valid_id(id))
        .unwrap_or(("", peer));
    h_flex()
        .gap_2()
        .child(ui::hint("请求设备").flex_none())
        .when(!name.is_empty(), |row| {
            row.child(div().min_w_0().truncate().child(name.to_owned()))
        })
        .child(div().flex_none().child(id.to_owned()))
}

impl Render for SharePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.upgrade();
        let offer = owner.as_ref().and_then(|v| v.read(cx).catalog.offer());
        let Some((_, peer, Some(apps), checked)) = offer.filter(|(rid, ..)| *rid == self.rid)
        else {
            return div();
        };
        let mut list = v_flex().gap_1().pr_3();
        for (i, app) in apps.iter().enumerate() {
            let id = app.id.clone();
            let selected = checked.contains(&id);
            let icon = self.icons.get(i).cloned().flatten();
            list = list.child(
                Checkbox::new(("share-app", i))
                    .checked(selected)
                    .accessibility_label(app.name.clone())
                    .tooltip(app.name.clone())
                    .flex_none()
                    .w_full()
                    .h(px(44.))
                    .px_3()
                    .gap_3()
                    .items_center()
                    .rounded_md()
                    .when(selected, |row| row.bg(rgb(0xeaf3ff)))
                    .child(detail::app_badge(app, icon, 28.))
                    .child(div().min_w_0().truncate().child(app.name.clone()))
                    .on_change(cx.listener(move |p, _, _, cx| {
                        let _ = p.owner.update(cx, |v, cx| v.toggle_share(&p.rid, &id, cx));
                    })),
            );
        }
        let footer = h_flex()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(rgb(ui::LINE))
            .child(ui::hint(format!("已选 {} / {}", checked.len(), apps.len())).flex_1())
            .child(
                Button::new("decline-share")
                    .label("拒绝")
                    .on_click(cx.listener(|p, _, w, cx| {
                        p.finish(false, cx);
                        w.close_dialog(cx);
                    })),
            )
            .child(
                Button::new("approve-share")
                    .label("确认分享")
                    .primary()
                    .disabled(checked.is_empty())
                    .on_click(cx.listener(|p, _, w, cx| {
                        p.finish(true, cx);
                        w.close_dialog(cx);
                    })),
            );
        let explanation = "该设备可查看所选应用的名称和图标，进入远程控制后可在本机打开。授权持续有效，可在「设置 → 安全」中撤销。";
        v_flex()
            .w_full()
            .flex_none()
            .p_5()
            .gap_3()
            .text_color(rgb(ui::INK))
            .text_size(px(14.))
            .child(ui::title("选择可分享的本机应用").text_size(px(19.)))
            .child(requester(peer))
            .child(ui::hint(explanation))
            .child(
                list.h(px((apps.len().min(5) * 48) as f32))
                    .overflow_y_scrollbar()
                    .id("share-apps"),
            )
            .child(footer)
    }
}

#[cfg(all(windows, test))]
#[::core::prelude::v1::test]
fn withdrew_or_replaced_offer_closes_only_its_picker() {
    use crate::catalog::{AppEntry, Catalog};
    let mut cx = HeadlessAppContext::with_asset_source(
        Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
        Arc::new(gpui_kit_assets::Assets),
    );
    cx.allow_parking();
    cx.update(gpui_kit::init);
    cx.update(ui::apply_theme);
    let mut desktop = None;
    let h: AnyWindowHandle = cx
        .open_window(size(px(740.), px(560.)), |w, cx| {
            let app = cx.new(|cx| Desktop::new(w, cx));
            desktop = Some(app.clone());
            cx.new(|cx| gpui_base::Root::new(app, w, cx))
        })
        .unwrap()
        .into();
    let app = desktop.unwrap();
    let offer = |rid: &str| Catalog::Offer {
        rid: rid.into(),
        peer: "1234567890".into(),
        label: "工作站 · 1234567890".into(),
        apps: Some(
            (0..48)
                .map(|i| AppEntry {
                    id: format!("{i:032x}"),
                    name: format!("应用 {i}"),
                    icon: String::new(),
                })
                .collect(),
        ),
        checked: vec![],
    };
    cx.update_window(h, |_, w, cx| {
        app.update(cx, |v, cx| {
            v.settings.reduce_motion = true;
            v.session = Some(account::fixture_session());
            v.go(Page::Directory, cx);
            v.catalog = offer("first");
            v.review_share("stale", w, cx);
            assert!(!w.has_active_dialog(cx));
            v.review_share("first", w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, w, cx| {
        w.draw(cx).clear(cx);
        assert!(w.has_active_dialog(cx));
        app.update(cx, |v, cx| {
            v.toggle_share("first", &format!("{:032x}", 47), cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, w, cx| {
        assert!(w.has_active_dialog(cx));
        assert_eq!(app.read(cx).catalog.offer().unwrap().3.len(), 1);
        app.update(cx, |v, cx| {
            v.catalog = offer("second");
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h, |_, w, cx| {
        assert!(!w.has_active_dialog(cx));
        let (rid, _, _, ids) = app.read(cx).catalog.offer().unwrap();
        assert_eq!(rid, "second");
        assert!(ids.is_empty());
    })
    .unwrap();
}
