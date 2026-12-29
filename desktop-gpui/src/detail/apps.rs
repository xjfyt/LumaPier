//! Quick launch only uses the app list shared by the selected device.
//! The picker owns its draft so cancelling never mutates shortcuts.
use super::layout::{LIMIT, Listed};
use super::palette::{Sortable, arrows, dialog_height, grip, move_row, sortable};
use super::*;
use component::{WindowExt, checkbox::Checkbox, dialog::DialogEntrance};

const TILE_GAP: f32 = 8.;
const TILE_MAX_WIDTH: f32 = 195.;

pub(crate) fn columns(width: Pixels, empty: bool) -> u16 {
    if empty {
        return 1;
    }
    // Leave the same gaps on a partial last row as on the full rows above.
    ((f32::from(width) + TILE_GAP) / (TILE_MAX_WIDTH + TILE_GAP))
        .ceil()
        .max(1.) as u16
}

pub(crate) fn shortcut_tile(button: Button, enabled: bool, add: bool) -> Div {
    div()
        .min_w_0()
        .h(px(126.))
        .rounded(px(14.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(white())
        .when(add, |tile| tile.group("shortcut-add").border_dashed())
        .when(enabled, |tile| {
            tile.hover(|style| style.border_color(rgb(BLUE)))
        })
        .when(!enabled, |tile| tile.opacity(0.55))
        .child(
            button
                .ghost()
                .disabled(!enabled)
                .when(enabled, |button| button.cursor_pointer())
                .size_full()
                .min_w_0()
                .rounded(px(13.))
                .p_0(),
        )
}

#[derive(PartialEq)]
enum Stage {
    Confirm,
    Waiting,
    Ready,
    AllAdded,
    Failed(String),
    Manage,
    Changed,
}

pub(super) struct Picker {
    owner: WeakEntity<Desktop>,
    scope: String,
    stage: Stage,
    query: Entity<InputState>,
    draft: Layout,
    original: Vec<String>,
    choices: Vec<Arc<Listed>>,
    selected: HashSet<String>,
}

impl Desktop {
    fn shortcut_disabled_reason(&self, d: &Device) -> Option<&'static str> {
        self.tool_disabled_reason(Tool::Desktop, d)
            .or((!self.live.catalog).then_some("请先升级服务端以使用快速启动"))
    }

    pub(super) fn shortcut_area(&self, d: &Device, layout: &Layout, cx: &Context<Self>) -> Div {
        let empty = layout.apps.is_empty();
        let reason = self.shortcut_disabled_reason(d);
        let enabled = reason.is_none();
        let heading = h_flex()
            .h(px(28.))
            .justify_between()
            .child(
                div()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(INK))
                    .child("快速启动"),
            )
            .child(
                Button::new("manage")
                    .compact()
                    .ghost()
                    .h_full()
                    .disabled(empty)
                    .label("应用管理")
                    .on_click(cx.listener(|v, _, w, cx| v.open_picker(true, w, cx))),
            );
        let mut body = div()
            .grid()
            .w_full()
            .grid_cols(columns(self.details.content_width, empty))
            .gap(px(TILE_GAP));
        let scope = self.detail_scope();
        for (i, app) in layout.apps.iter().enumerate() {
            let target = scope.clone();
            let item = app.clone();
            let name = &app.entry.name;
            body = body.child(shortcut_tile(
                Button::new(("app", i))
                    .tooltip(reason.map_or_else(
                        || format!("在{}上打开{name}", device_name(d)),
                        str::to_owned,
                    ))
                    .accessibility_label(format!("在对方电脑上打开{name}"))
                    .child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .px(px(8.))
                            .items_center()
                            .gap(px(4.))
                            .child(app.badge(36.))
                            .child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(INK))
                                    .child(name.clone()),
                            ),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.detail_scope() == target
                            && v.directory
                                .selected()
                                .is_some_and(|d| v.shortcut_disabled_reason(d).is_none())
                        {
                            v.open_remote_app(item.entry.clone(), cx)
                        }
                    })),
                enabled,
                false,
            ));
        }
        if layout.apps.len() < LIMIT {
            body = body.child(shortcut_tile(
                Button::new("shortcut-add")
                    .accessibility_label("添加远程应用")
                    .tooltip(reason.unwrap_or("添加快速启动应用"))
                    .child(
                        v_flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(INK))
                            .child(
                                h_flex()
                                    .justify_center()
                                    .size(px(44.))
                                    .rounded_full()
                                    .bg(rgb(WASH))
                                    .text_color(rgb(MUTED))
                                    .when(enabled, |ring| {
                                        ring.group_hover("shortcut-add", |ring| {
                                            ring.bg(rgb(0xeaf1ff)).text_color(rgb(BLUE))
                                        })
                                    })
                                    .child(Icon::new(Glyph::Plus).size(px(22.))),
                            )
                            .child("添加"),
                    )
                    .on_click(cx.listener(|v, _, w, cx| v.open_picker(false, w, cx))),
                enabled,
                true,
            ));
        }
        v_flex()
            .w_full()
            .max_w(px(980.))
            .flex_none()
            .gap(px(12.))
            .child(heading)
            .child(body)
    }

    fn open_picker(&mut self, manage: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(scope) = self.detail_scope() else {
            return;
        };
        let draft = self.details.layout(&scope);
        let skip = draft.skip;
        let owner = cx.entity();
        let page = cx.new(|cx| {
            let query = cx.new(|cx| InputState::new(w, cx).placeholder("查找应用"));
            cx.subscribe(&query, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            cx.observe(&owner, |p: &mut Picker, v, cx| {
                if p.stage != Stage::Changed && v.read(cx).detail_scope().as_ref() != Some(&p.scope)
                {
                    if p.stage == Stage::Waiting {
                        v.update(cx, |v, cx| v.cancel_catalog(cx));
                    }
                    p.stage = Stage::Changed;
                    p.draft = Layout::default();
                    p.choices.clear();
                    cx.notify();
                }
            })
            .detach();
            Picker {
                owner: owner.downgrade(),
                scope,
                query,
                stage: if manage {
                    Stage::Manage
                } else {
                    Stage::Confirm
                },
                original: draft.apps.iter().map(|a| a.entry.id.clone()).collect(),
                draft,
                choices: vec![],
                selected: HashSet::new(),
            }
        });
        self.details.picker = Some(page.downgrade());
        self.details.menu = false;
        if !manage && skip {
            let pending = self.request_catalog(cx);
            page.update(cx, |p, cx| {
                p.stage = if pending {
                    Stage::Waiting
                } else {
                    Stage::Failed(self.notice.clone())
                };
                cx.notify();
            });
        }
        let entrance = if self.settings.reduce_motion {
            DialogEntrance::None
        } else {
            DialogEntrance::FadeSlide
        };
        w.open_dialog(cx, move |dialog, w, cx| {
            let confirm = page.read(cx).stage == Stage::Confirm;
            let (width, height) = if confirm {
                (px(446.), px(230.))
            } else {
                (px(480.), dialog_height(w))
            };
            let dismissed = page.clone();
            dialog
                .w(width)
                .margin_top((w.viewport_size().height - height) / 2.)
                .p_0()
                .entrance(entrance)
                .close_button(false)
                .on_close(move |_, _, cx| dismissed.update(cx, |p, cx| p.cancel(cx)))
                .child(page.clone())
        });
    }

    pub(crate) fn receive_catalog(
        &mut self,
        result: Result<Vec<AppEntry>, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.details.picker.as_ref().and_then(|p| p.upgrade()) else {
            return;
        };
        let scope = self.detail_scope();
        page.update(cx, |p, cx| {
            if p.stage != Stage::Waiting || scope.as_ref() != Some(&p.scope) {
                return;
            }
            let shared = result.as_ref().is_ok_and(|apps| !apps.is_empty());
            match result.and_then(|entries| available(entries, &p.draft)) {
                Ok(choices) => {
                    p.choices = choices;
                    p.stage = if shared && p.choices.is_empty() {
                        Stage::AllAdded
                    } else {
                        Stage::Ready
                    };
                }
                Err(reason) => p.stage = Stage::Failed(reason),
            }
            cx.notify();
        });
    }
}

fn available(entries: Vec<AppEntry>, layout: &Layout) -> Result<Vec<Arc<Listed>>, String> {
    // The owner validates incoming entries before delivering this response.
    if entries.len() > LIMIT {
        return Err("收到的应用列表不完整，请重试".into());
    }
    let mut ids = HashSet::new();
    Ok(entries
        .into_iter()
        .filter(|a| !layout.contains(&a.id) && ids.insert(a.id.clone()))
        .map(Listed::new)
        .collect())
}

impl Sortable for Picker {
    fn shift(&mut self, from: usize, to: usize) {
        if self.stage == Stage::Manage {
            move_row(&mut self.draft.apps, from, to);
        }
    }
}

impl Picker {
    fn cancel(&mut self, cx: &mut Context<Self>) {
        let current = cx.entity_id();
        let _ = self.owner.update(cx, |v, cx| {
            if v.details
                .picker
                .as_ref()
                .is_some_and(|p| p.entity_id() == current)
            {
                v.details.picker = None;
                if self.stage == Stage::Waiting {
                    v.cancel_catalog(cx);
                }
            }
        });
    }

    fn fetch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let pending = self.owner.update(cx, |v, cx| {
            if v.detail_scope().as_ref() != Some(&self.scope) {
                return Stage::Changed;
            }
            if self.stage == Stage::Confirm && self.draft.skip {
                v.save_layout(self.scope.clone(), self.draft.clone(), cx);
            }
            if v.request_catalog(cx) {
                Stage::Waiting
            } else {
                Stage::Failed(v.notice.clone())
            }
        });
        self.stage = pending.unwrap_or(Stage::Changed);
        w.refresh();
        cx.notify();
    }

    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.selected.remove(id) && self.draft.apps.len() + self.selected.len() < LIMIT {
            self.selected.insert(id.to_owned());
        }
        cx.notify();
    }

    fn can_apply(&self) -> bool {
        match self.stage {
            Stage::Ready => !self.selected.is_empty(),
            Stage::Manage => self
                .draft
                .apps
                .iter()
                .map(|app| &app.entry.id)
                .ne(self.original.iter()),
            Stage::Confirm => true,
            _ => false,
        }
    }
    fn apply(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_apply() {
            return;
        }
        if self.stage == Stage::Confirm {
            return self.fetch(w, cx);
        }
        if self.stage == Stage::Ready {
            self.draft.apps.extend(
                self.choices
                    .iter()
                    .filter(|app| self.selected.contains(&app.entry.id))
                    .cloned(),
            );
        }
        let _ = self.owner.update(cx, |v, cx| {
            v.save_layout(self.scope.clone(), self.draft.clone(), cx)
        });
        w.close_dialog(cx);
    }
}

impl Picker {
    fn manager(&self, cx: &Context<Self>) -> Div {
        let mut list = v_flex()
            .id("managed-apps")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(4.));
        for (i, app) in self.draft.apps.iter().enumerate() {
            let name = &app.entry.name;
            let line = app_line()
                .child(grip())
                .child(app.badge(32.))
                .child(app_label(name))
                .child(arrows(i, self.draft.apps.len(), name, cx))
                .child(
                    Button::new(("remove", i))
                        .ghost()
                        .tooltip("移除")
                        .accessibility_label(format!("移除{name}"))
                        .child(
                            h_flex()
                                .size(px(18.))
                                .rounded_full()
                                .bg(rgb(0xef5159))
                                .justify_center()
                                .child(div().w(px(10.)).h(px(2.)).rounded_full().bg(white())),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if i < v.draft.apps.len() {
                                v.draft.apps.remove(i);
                                cx.notify();
                            }
                        })),
                );
            list = list.child(sortable(line, i, name, cx));
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(hint("拖动应用调整顺序，移除快捷方式不会卸载应用"))
            .when(self.draft.apps.is_empty(), |body| {
                body.child(message("保存后将清空快速启动"))
            })
            .child(list)
    }

    fn catalog(&self, cx: &Context<Self>) -> Div {
        let query = self.query.read(cx).value().trim().to_lowercase();
        let mut list = v_flex()
            .id("shared-apps")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(px(4.));
        let mut count = 0;
        for (i, app) in self.choices.iter().enumerate() {
            let name = &app.entry.name;
            if !name.to_lowercase().contains(&query) {
                continue;
            }
            count += 1;
            let checked = self.selected.contains(&app.entry.id);
            let id = app.entry.id.clone();
            let full = self.selected.len() + self.draft.apps.len() >= LIMIT;
            let row = app_line()
                .id(("choice", i))
                .cursor_pointer()
                .when(checked, |r| r.bg(rgb(0xf0f6ff)).border_color(rgb(0xa6c9ff)))
                .hover(|r| r.bg(rgb(0xf2f7fc)))
                .child(app.badge(32.))
                .child(app_label(name))
                .child(
                    Checkbox::new(("pick", i))
                        .checked(checked)
                        .disabled(full && !checked)
                        .on_change(cx.listener({
                            let id = id.clone();
                            move |v, _, _, cx| {
                                cx.stop_propagation();
                                v.toggle(&id, cx)
                            }
                        })),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.toggle(&id, cx)));
            list = list.child(row);
        }
        let body = v_flex().flex_1().min_h_0().gap_2().child(
            Input::new(&self.query)
                .cleanable(true)
                .prefix(glyph(Glyph::Search, 0x87939f)),
        );
        match &self.stage {
            Stage::Waiting => body.child(
                h_flex()
                    .flex_1()
                    .justify_center()
                    .gap_2()
                    .when(
                        self.owner
                            .upgrade()
                            .is_some_and(|v| !v.read(cx).settings.reduce_motion),
                        |row| row.child(component::spinner::Spinner::new().color(rgb(BLUE).into())),
                    )
                    .child(hint("正在连接，请等待对方同意分享应用")),
            ),
            Stage::Failed(reason) => body.child(
                v_flex()
                    .flex_1()
                    .gap_3()
                    .items_center()
                    .justify_center()
                    .child(hint(
                        if reason.is_empty() {
                            "暂时无法获取应用列表"
                        } else {
                            reason.as_str()
                        }
                        .to_owned(),
                    ))
                    .child(
                        Button::new("retry")
                            .label("重试")
                            .on_click(cx.listener(|v, _, w, cx| v.fetch(w, cx))),
                    ),
            ),
            Stage::AllAdded => body.child(
                v_flex()
                    .flex_1()
                    .gap_2()
                    .justify_center()
                    .items_center()
                    .child("已添加这台电脑分享的全部应用")
                    .child(hint("要重新选择分享范围，请在对方电脑的「设置 → 安全」中"))
                    .child(hint("点击「撤销授权」，再回到这里重新添加。")),
            ),
            Stage::Ready if self.choices.is_empty() => {
                body.child(message("这台电脑暂时没有可分享的应用"))
            }
            Stage::Ready if count == 0 => body.child(message("没有找到匹配的应用")),
            Stage::Ready => body
                .child(
                    h_flex()
                        .justify_between()
                        .h(px(24.))
                        .flex_none()
                        .child(hint(format!("共有 {count} 个应用可添加")))
                        .when(!self.selected.is_empty(), |r| {
                            r.child(
                                hint(format!("已选 {} 个", self.selected.len()))
                                    .text_color(rgb(BLUE)),
                            )
                        }),
                )
                .child(list),
            _ => message("当前设备已变更，请重新选择设备"),
        }
    }
}

fn app_label(name: &str) -> Div {
    div().flex_1().min_w_0().truncate().child(name.to_owned())
}
fn app_line() -> Div {
    h_flex()
        .h(px(52.))
        .flex_none()
        .gap(px(12.))
        .px(px(12.))
        .rounded(px(10.))
        .bg(rgb(WASH))
        .border_1()
        .border_color(rgba(0x00000000))
}
fn message(text: &'static str) -> Div {
    h_flex().flex_1().justify_center().child(hint(text))
}

impl Render for Picker {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let confirm = self.stage == Stage::Confirm;
        let (title, action) = match self.stage {
            Stage::Confirm => ("添加快速启动应用", "确定"),
            Stage::Manage => ("应用管理", "完成"),
            _ => ("选择要添加的快速启动应用", "添加"),
        };
        let header = h_flex()
            .flex_none()
            .h(px(if confirm { 56. } else { 64. }))
            .px_6()
            .text_size(px(18.))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!confirm, |r| r.border_b_1().border_color(rgb(LINE)))
            .child(title);
        let body = match self.stage {
            Stage::Confirm => v_flex()
                .flex_1()
                .gap_3()
                .child(div().line_height(px(23.)).child(
                    "请求查看这台电脑分享的应用。首次需要在对方电脑上确认，服务端会转发应用名称、图标和编号。",
                ))
                .child(
                    Checkbox::new("skip-prompt")
                        .checked(self.draft.skip)
                        .label("不再提示")
                        .on_change(cx.listener(|v, checked: &bool, _, cx| {
                            v.draft.skip = *checked;
                            cx.notify();
                        })),
                ),
            Stage::Manage => self.manager(cx),
            _ => self.catalog(cx),
        };
        let footer = h_flex()
            .flex_none()
            .h(px(if confirm { 60. } else { 64. }))
            .rounded_b(px(14.))
            .justify_center()
            .gap_2()
            .when(!confirm, |r| r.border_t_1().border_color(rgb(LINE)))
            .child(
                Button::new("accept")
                    .primary()
                    .label(action)
                    .w(px(if confirm { 152. } else { 210. }))
                    .disabled(!self.can_apply())
                    .on_click(cx.listener(|v, _, w, cx| v.apply(w, cx))),
            )
            .child(
                Button::new("cancel")
                    .label("取消")
                    .w(px(if confirm { 152. } else { 210. }))
                    .on_click(cx.listener(|v, _, w, cx| {
                        v.cancel(cx);
                        w.close_dialog(cx)
                    })),
            );
        v_flex()
            .flex_none()
            .w_full()
            .h(if confirm { px(230.) } else { dialog_height(w) })
            .rounded(px(14.))
            .bg(white())
            .text_color(rgb(INK))
            .text_size(px(14.))
            .child(header)
            .child(body.px_6().py(px(if confirm { 6. } else { 10. })))
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppEntry, Desktop, LIMIT, Layout, Listed, Page, Sortable, Stage, account, available,
        columns,
    };
    use gpui_kit::{
        AnyWindowHandle, AppContext, Entity, HeadlessAppContext, InputEvent, MouseButton,
        MouseDownEvent, MouseMoveEvent, MouseUpEvent, component::WindowExt, point, px, size,
    };
    use std::sync::Arc;

    #[test]
    fn shortcut_grid_resizes_by_tile_width_and_empty_state_spans_every_column() {
        for (width, count) in [
            (0., 1),
            (195., 1),
            (196., 2),
            (443., 3),
            (601., 3),
            (602., 4),
            (623., 4),
            (980., 5),
        ] {
            assert_eq!(columns(px(width), false), count);
            assert_eq!(columns(px(width), true), 1);
        }
    }

    fn sample(i: usize) -> AppEntry {
        AppEntry {
            id: format!("{i:032x}"),
            name: "画图".into(),
            icon: String::new(),
        }
    }

    #[test]
    fn available_filters_known_and_duplicate_ids_without_conflating_equal_names() {
        let mut draft = Layout::default();
        draft.apps.push(Listed::new(sample(0)));
        let choices = available(vec![sample(0), sample(2), sample(2), sample(1)], &draft).unwrap();
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].entry, sample(2));
        assert_eq!(choices[1].entry, sample(1));
        assert_eq!(draft.apps.len(), 1);
        assert!(available(vec![], &draft).unwrap().is_empty());
        assert!(available(vec![sample(0)], &draft).unwrap().is_empty());
        assert!(available((0..=LIMIT).map(sample).collect(), &draft).is_err());
    }

    fn narrow_desktop() -> (HeadlessAppContext, AnyWindowHandle, Entity<Desktop>) {
        let mut cx = HeadlessAppContext::with_asset_source(
            Arc::new(gpui_wgpu::CosmicTextSystem::new("system-ui")),
            Arc::new(gpui_kit_assets::Assets),
        );
        cx.allow_parking();
        cx.update(gpui_kit::init);
        cx.update(crate::ui::apply_theme);
        let mut owner = None;
        let window = cx
            .open_window(size(px(740.), px(560.)), |w, cx| {
                let app = cx.new(|cx| {
                    let mut v = Desktop::new(w, cx);
                    v.settings.reduce_motion = true;
                    v.session = Some(account::fixture_session());
                    v.directory_pending = false;
                    v.directory.replace(vec![
                        account::fixture("100100", "Desk", "Windows", Some(true)),
                        account::fixture("200200", "Laptop", "macOS", Some(true)),
                    ]);
                    v.directory.selected = Some("100100".into());
                    v.page = Page::Device;
                    let scope = v.detail_scope().unwrap();
                    v.details.layouts.get_mut().insert(scope, Layout::default());
                    v
                });
                owner = Some(app.clone());
                cx.new(|cx| gpui_base::Root::new(app, w, cx))
            })
            .unwrap()
            .into();
        (cx, window, owner.unwrap())
    }

    #[test]
    fn empty_tile_accepts_edge_clicks_only_when_catalog_is_available() {
        let (mut cx, window, app) = narrow_desktop();
        // At 740x560 the card starts at x=273. Hit the blank region, far
        // away from the centered plus icon and below the pinned toolbar.
        let position = point(px(296.), px(473.));
        let button = MouseButton::Left;
        for (online, ready, catalog, busy) in [
            (false, true, true, false),
            (true, false, false, false),
            (true, true, false, false),
            (true, true, true, true),
            (true, true, true, false),
        ] {
            app.update(&mut cx, |v, cx| {
                v.directory.devices[0].online = Some(online);
                v.live.ready = ready;
                v.live.tools = true;
                v.live.catalog = catalog;
                v.catalog = if busy {
                    crate::catalog::Catalog::Waiting {
                        rid: "pending".into(),
                        scope: v.detail_scope().unwrap(),
                    }
                } else {
                    Default::default()
                };
                cx.notify();
            });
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
                cx.update_window(window, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(event, cx);
                })
                .unwrap();
                cx.run_until_parked();
            }
            cx.update_window(window, |_, w, cx| {
                let picker = app
                    .read(cx)
                    .details
                    .picker
                    .as_ref()
                    .and_then(|p| p.upgrade());
                assert_eq!(picker.is_some(), online && ready && catalog && !busy);
                if let Some(picker) = picker {
                    assert!(picker.read(cx).stage == Stage::Confirm);
                    w.close_dialog(cx);
                }
            })
            .unwrap();
        }
    }

    #[test]
    fn shared_catalog_has_a_disposable_draft_and_late_results_cannot_cross_devices() {
        let (mut cx, window, app) = narrow_desktop();
        cx.update_window(window, |_, w, cx| {
            let picker = |cx: &gpui_kit::App| {
                app.read(cx)
                    .details
                    .picker
                    .as_ref()
                    .unwrap()
                    .upgrade()
                    .unwrap()
            };
            let layout = |cx: &gpui_kit::App| {
                let v = app.read(cx);
                v.details.layout(&v.detail_scope().unwrap())
            };
            app.update(cx, |v, cx| v.open_picker(false, w, cx));
            picker(cx).update(cx, |p, _| {
                assert!(p.stage == Stage::Confirm);
                p.stage = Stage::Waiting;
            });
            app.update(cx, |v, cx| {
                v.receive_catalog(Ok(vec![sample(1), sample(2)]), cx)
            });
            picker(cx).update(cx, |p, cx| {
                assert!(!p.can_apply());
                p.toggle(&sample(1).id, cx);
                p.toggle(&sample(2).id, cx);
                assert!(p.can_apply());
                p.apply(w, cx);
            });
            assert_eq!(layout(cx).apps.len(), 2);
            app.update(cx, |v, cx| v.open_picker(true, w, cx));
            picker(cx).update(cx, |p, cx| {
                assert!(!p.can_apply());
                p.shift(1, 0);
                assert!(p.can_apply());
                p.draft.apps.pop();
                p.cancel(cx);
                w.close_dialog(cx);
            });
            assert_eq!(layout(cx).apps[0].entry, sample(1));
            assert_eq!(layout(cx).apps.len(), 2);
            app.update(cx, |v, cx| v.open_picker(false, w, cx));
            picker(cx).update(cx, |p, _| p.stage = Stage::Waiting);
            app.update(cx, |v, cx| {
                v.directory.selected = Some("200200".into());
                v.receive_catalog(Ok(vec![sample(7)]), cx);
            });
            assert!(picker(cx).read(cx).choices.is_empty());
            assert!(layout(cx).apps.is_empty());
            w.close_dialog(cx);
        })
        .unwrap();
    }
}
