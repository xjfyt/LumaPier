use super::layout::PINNED;
use super::*;
use component::{WindowExt, dialog::DialogEntrance};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Tools,
    Sort,
}

struct Palette {
    owner: WeakEntity<Desktop>,
    scope: String,
    mode: Mode,
    draft: Layout,
    original: [Tool; Tool::ORDER.len()],
}

impl Desktop {
    pub(super) fn open_palette(&mut self, mode: Mode, w: &mut Window, cx: &mut Context<Self>) {
        let Some(scope) = self.detail_scope() else {
            return;
        };
        let draft = self.details.layout(&scope);
        let owner = cx.weak_entity();
        let entrance = if self.settings.reduce_motion {
            DialogEntrance::None
        } else {
            DialogEntrance::FadeSlide
        };
        let source = cx.entity();
        let page = cx.new(|cx| {
            // A presence refresh can enable or disable tools while the dialog is open.
            cx.observe(&source, |_: &mut Palette, _, cx| cx.notify())
                .detach();
            Palette {
                owner,
                scope,
                mode,
                original: draft.tools,
                draft,
            }
        });
        self.details.menu = false;
        w.open_dialog(cx, move |dialog, w, _| {
            dialog
                .w(px(480.))
                .margin_top((w.viewport_size().height - dialog_height(w)) / 2.)
                .p_0()
                .entrance(entrance)
                .close_button(false)
                .child(page.clone())
        });
    }
}
impl Palette {
    fn apply(&self, tool: Option<Tool>, w: &mut Window, cx: &mut Context<Self>) {
        w.close_dialog(cx);
        let _ = self.owner.update(cx, |v, cx| {
            // The device list may have changed while the dialog was open.
            if v.detail_scope().as_ref() != Some(&self.scope) {
                return;
            }
            if let Some(t) = tool {
                v.perform_tool(t, w, cx);
            } else {
                v.save_layout(self.scope.clone(), self.draft.clone(), cx);
            }
        });
    }

    fn tools(&self, cx: &Context<Self>) -> Stateful<Div> {
        let mut list = v_flex()
            .gap(px(4.))
            .px_6()
            .py(px(12.))
            .id("tool-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let owner = self.owner.upgrade();
        let view = owner
            .as_ref()
            .map(|owner| owner.read(cx))
            .filter(|v| v.detail_scope().as_ref() == Some(&self.scope));
        let current = view.and_then(|v| v.directory.selected().map(|d| (v, d)));
        let star = current.is_some_and(|(v, d)| v.directory.star(d));
        for (i, &tool) in self.draft.tools.iter().enumerate() {
            let (key, label, icon) = tool.info(star);
            let sorting = self.mode == Mode::Sort;
            let reason = match current {
                _ if sorting => None,
                Some((v, d)) => v.tool_disabled_reason(tool, d),
                None => Some("设备已变更，请重新选择"),
            };
            let enabled = reason.is_none();
            let description = v_flex()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .child(label),
                )
                .when_some(reason, |column, text| {
                    column.child(
                        hint(text)
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .truncate(),
                    )
                });
            let row = h_flex()
                .min_w_0()
                .gap(px(12.))
                .text_color(rgb(if enabled { INK } else { MUTED }))
                .child(icon.size(px(22.)))
                .child(description);
            let line = h_flex()
                .h(px(52.))
                .flex_none()
                .rounded(px(10.))
                .bg(rgb(WASH));
            if sorting {
                let entry = line
                    .px(px(12.))
                    .gap(px(12.))
                    .border_1()
                    .border_color(rgba(0x00000000))
                    .when(i < PINNED, |line| line.bg(rgb(0xeaf1ff)))
                    .child(row.flex_1())
                    .child(arrows(i, self.draft.tools.len(), label, cx))
                    .child(h_flex().size(px(36.)).justify_center().child(grip()));
                list = list.child(sortable(entry, i, label, cx));
            } else {
                let end = h_flex()
                    .size(px(36.))
                    .flex_none()
                    .justify_center()
                    .when(enabled, |slot| {
                        slot.child(glyph(Glyph::ChevronRight, MUTED).size(px(16.)))
                    });
                list = list.child(
                    line.child(
                        Button::new(key)
                            .ghost()
                            .size_full()
                            .px(px(12.))
                            .rounded(px(10.))
                            .disabled(!enabled)
                            .accessibility_label(
                                reason.map_or_else(
                                    || label.to_owned(),
                                    |why| format!("{label}，{why}"),
                                ),
                            )
                            .child(row.w_full().child(end))
                            .on_click(cx.listener(move |v, _, w, cx| v.apply(Some(tool), w, cx))),
                    ),
                );
            }
        }
        list
    }
}

impl Render for Palette {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.mode {
            Mode::Tools => "更多工具",
            Mode::Sort => "调整顺序",
        };
        let header = h_flex()
            .border_b_1()
            .border_color(rgb(LINE))
            .h(px(64.))
            .flex_none()
            .px_6()
            .justify_between()
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(self.mode == Mode::Tools, |row| {
                row.child(
                    Button::new("tool-sort")
                        .label("调整顺序")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.mode = Mode::Sort;
                            cx.notify();
                        })),
                )
            })
            .when(self.mode == Mode::Sort, |row| {
                row.child(hint("前四项显示在常用栏"))
            });
        let body = self.tools(cx);
        let footer = h_flex()
            .border_t_1()
            .border_color(rgb(LINE))
            .h(px(64.))
            .flex_none()
            .rounded_b(px(14.))
            .justify_center()
            .gap_2()
            .when(self.mode != Mode::Tools, |row| {
                row.child(
                    Button::new("tools-save")
                        .primary()
                        .label("保存")
                        .disabled(self.draft.tools == self.original)
                        .w(px(210.))
                        .on_click(cx.listener(|v, _, w, cx| v.apply(None, w, cx))),
                )
            })
            .child(
                Button::new("tools-close")
                    .label(if self.mode == Mode::Tools {
                        "关闭"
                    } else {
                        "取消"
                    })
                    .w(px(210.))
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            );
        v_flex()
            .flex_none()
            .h(dialog_height(w))
            .w_full()
            .rounded(px(14.))
            .bg(white())
            .text_color(rgb(INK))
            .text_size(px(14.))
            .child(header)
            .child(body)
            .child(footer)
    }
}

pub(super) fn dialog_height(w: &Window) -> Pixels {
    // Seven 52px rows with 4px gaps, 12px vertical insets and two 64px bars.
    px(540.).min(w.viewport_size().height - px(32.))
}

pub(super) trait Sortable: 'static + Sized {
    fn shift(&mut self, from: usize, to: usize);
}
impl Sortable for Palette {
    fn shift(&mut self, from: usize, to: usize) {
        if self.mode == Mode::Sort {
            move_row(&mut self.draft.tools, from, to);
        }
    }
}

pub(super) fn move_row<T>(rows: &mut [T], from: usize, to: usize) {
    if from >= rows.len() || to >= rows.len() {
        return;
    }
    if from < to {
        rows[from..=to].rotate_left(1);
    } else {
        rows[to..=from].rotate_right(1);
    }
}
pub(super) fn grip() -> Icon {
    layout::icon(gpui_kit_assets::IconName::GripVertical)
        .size(px(18.))
        .text_color(rgb(0x87939f))
}
#[derive(Clone)]
struct Drag {
    owner: EntityId,
    source: usize,
    name: String,
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .min_w(px(180.))
            .max_w(px(350.))
            .h(px(48.))
            .gap_2()
            .px_3()
            .bg(white())
            .border_1()
            .border_color(rgb(BLUE))
            .rounded_md()
            .shadow_md()
            .child(grip())
            .child(div().truncate().child(self.name.clone()))
    }
}
pub(super) fn sortable<T: Sortable>(
    row: Div,
    i: usize,
    name: &str,
    cx: &Context<T>,
) -> Stateful<Div> {
    let drag = Drag {
        owner: cx.entity_id(),
        source: i,
        name: name.to_owned(),
    };
    row.id(("drag-row", i))
        .cursor(CursorStyle::OpenHand)
        .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
        .drag_over::<Drag>(|style, _, _, _| style.border_color(rgb(BLUE)).bg(rgb(0xe5f1ff)))
        .on_drop(cx.listener(move |v, d: &Drag, _, cx| {
            if d.owner == cx.entity_id() {
                v.shift(d.source, i);
                cx.notify();
            }
        }))
}
pub(super) fn arrows<T: Sortable>(i: usize, len: usize, label: &str, cx: &Context<T>) -> Div {
    let mut controls = h_flex().gap_1();
    for (id, icon, name, j) in [
        ("up", Glyph::ChevronUp, "上移", i.checked_sub(1)),
        (
            "down",
            Glyph::ChevronDown,
            "下移",
            (i + 1 < len).then_some(i + 1),
        ),
    ] {
        controls = controls.child(
            Button::new((id, i))
                .ghost()
                .icon(icon)
                .tooltip(name)
                .accessibility_label(format!("{name}{label}"))
                .disabled(j.is_none())
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(to) = j {
                        v.shift(i, to);
                        cx.notify();
                    }
                })),
        );
    }
    controls
}
#[cfg(test)]
mod tests {
    #[test]
    fn drag_inserts_without_swapping_intermediate_rows() {
        let mut values = [1, 2, 3, 4];
        super::move_row(&mut values, 0, 2);
        assert_eq!(values, [2, 3, 1, 4]);
        super::move_row(&mut values, 2, 0);
        super::move_row(&mut values, 99, 1);
        assert_eq!(values, [1, 2, 3, 4]);
    }
}
