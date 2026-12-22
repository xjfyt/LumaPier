use super::layout::{PINNED, Shortcut};
use super::*;
use component::{WindowExt, dialog::DialogEntrance};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Tools,
    Sort,
    Apps,
}

struct Palette {
    owner: WeakEntity<Desktop>,
    scope: String,
    mode: Mode,
    draft: Layout,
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
        let page = cx.new(|_| Palette {
            owner,
            scope,
            mode,
            draft,
        });
        self.details.menu = false;
        w.open_dialog(cx, move |dialog, _, _| {
            dialog
                .w(px(496.))
                .p_0()
                .entrance(entrance)
                .close_button(false)
                .child(page.clone())
        });
    }

    pub(super) fn shortcut_area(&self, d: &Device, layout: &Layout, cx: &Context<Self>) -> Div {
        let heading = h_flex()
            .h(px(28.))
            .justify_between()
            .child("快速启动")
            .when(!layout.apps.is_empty(), |bar| {
                bar.child(
                    Button::new("shortcut-edit")
                        .ghost()
                        .compact()
                        .label("编辑")
                        .on_click(cx.listener(|v, _, w, cx| v.open_palette(Mode::Apps, w, cx))),
                )
            });
        let mut body = h_flex()
            .min_h(px(160.))
            .p_3()
            .gap_1()
            .flex_wrap()
            .border_1()
            .border_dashed()
            .border_color(rgb(LINE))
            .rounded_md()
            .when(layout.apps.is_empty(), |row| row.justify_center());
        let target = self.detail_scope();
        for &app in &layout.apps {
            let (key, name, _, _) = app.info();
            let scope = target.clone();
            body = body.child(
                Button::new(("app", app as usize))
                    .ghost()
                    .w(px(94.))
                    .h(px(100.))
                    .disabled(!self.tool_enabled(Tool::Desktop, d))
                    .accessibility_label(format!("在对方电脑上打开{name}"))
                    .tooltip(format!("在{}上打开{name}", device_name(d)))
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(app.badge(44.))
                            .child(name),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if v.detail_scope() == scope
                            && v.directory
                                .selected()
                                .is_some_and(|d| v.tool_enabled(Tool::Desktop, d))
                        {
                            v.open_remote_app(key, cx);
                        }
                    })),
            );
        }
        if layout.apps.len() < Shortcut::ALL.len() {
            body = body.child(
                Button::new("shortcut-add")
                    .ghost()
                    .accessibility_label("添加远程应用")
                    .w(px(94.))
                    .h(px(100.))
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .justify_center()
                                    .size(px(46.))
                                    .rounded_full()
                                    .bg(rgb(0xe9edf0))
                                    .child(glyph(Glyph::Plus, 0x5c6570).size(px(22.))),
                            )
                            .child(div().text_color(rgb(BLUE)).child("添加")),
                    )
                    .on_click(cx.listener(|v, _, w, cx| v.open_palette(Mode::Apps, w, cx))),
            );
        }
        v_flex().gap(px(6.)).child(heading).child(body)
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

    fn arrows(&self, i: usize, len: usize, label: &'static str, cx: &Context<Self>) -> Div {
        let mut controls = h_flex().gap_1();
        for (id, icon, name, disabled) in [
            ("up", Glyph::ChevronUp, "上移", i == 0),
            ("down", Glyph::ChevronDown, "下移", i + 1 >= len),
        ] {
            controls = controls.child(
                Button::new((id, i))
                    .ghost()
                    .icon(icon)
                    .tooltip(name)
                    .accessibility_label(format!("{name}{label}"))
                    .disabled(disabled)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if disabled {
                            return;
                        }
                        let j = if id == "up" { i - 1 } else { i + 1 };
                        match v.mode {
                            Mode::Apps if i < v.draft.apps.len() && j < v.draft.apps.len() => {
                                v.draft.apps.swap(i, j)
                            }
                            Mode::Sort => v.draft.tools.swap(i, j),
                            _ => return,
                        }
                        cx.notify();
                    })),
            );
        }
        controls
    }

    fn apps(&self, cx: &Context<Self>) -> Div {
        let mut list = v_flex()
            .gap_2()
            .px_6()
            .py_4()
            .child(hint("选择要在远程电脑上打开的应用，使用箭头调整顺序。"));
        for (i, app) in self
            .draft
            .apps
            .iter()
            .copied()
            .chain(
                Shortcut::ALL
                    .into_iter()
                    .filter(|a| !self.draft.apps.contains(a)),
            )
            .enumerate()
        {
            let (_, name, _, _) = app.info();
            let added = i < self.draft.apps.len();
            let action = if added { "移除" } else { "添加" };
            list = list.child(
                h_flex()
                    .border_1()
                    .border_color(rgb(LINE))
                    .rounded_md()
                    .when(added, |b| b.bg(rgb(0xeff5fa)))
                    .h(px(58.))
                    .px_3()
                    .gap_3()
                    .child(app.badge(32.))
                    .child(div().flex_1().child(name))
                    .when(added, |b| {
                        b.child(self.arrows(i, self.draft.apps.len(), name, cx))
                    })
                    .child(
                        Button::new(("toggle", app as usize))
                            .w(px(64.))
                            .label(action)
                            .when(added, |b| b.ghost())
                            .accessibility_label(format!("{action}{name}"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.draft.toggle(app);
                                cx.notify();
                            })),
                    ),
            );
        }
        list
    }

    fn tools(&self, cx: &Context<Self>) -> Div {
        let mut list = v_flex().gap_1().px_6().py_3();
        let owner = self.owner.upgrade();
        let view = owner
            .as_ref()
            .map(|owner| owner.read(cx))
            .filter(|v| v.detail_scope().as_ref() == Some(&self.scope));
        let current = view.and_then(|v| v.directory.selected().map(|d| (v, d)));
        let star = current.is_some_and(|(v, d)| v.directory.star(d));
        for (i, &tool) in self.draft.tools.iter().enumerate() {
            let (key, label, icon) = tool.info(star);
            let enabled = current.is_some_and(|(v, d)| v.tool_enabled(tool, d));
            let pinned = i < PINNED;
            let row = h_flex()
                .w_full()
                .gap_3()
                .child(icon.size(px(20.)))
                .child(div().flex_1().child(label));
            let mut line = h_flex()
                .h(px(46.))
                .rounded(px(5.))
                .border_1()
                .border_color(rgb(0xd9e1e9))
                .when(pinned, |line| line.bg(rgb(0xf0f5fa)));
            if self.mode == Mode::Sort {
                line = line
                    .px_3()
                    .gap_1()
                    .child(row.flex_1())
                    .when(pinned, |line| {
                        line.child(hint("常用").text_color(rgb(BLUE)))
                    })
                    .child(self.arrows(i, self.draft.tools.len(), label, cx));
            } else {
                line = line.child(
                    Button::new(key)
                        .ghost()
                        .size_full()
                        .px_4()
                        .disabled(!enabled)
                        .accessibility_label(label)
                        .child(row.child(glyph(Glyph::ChevronRight, 0x546170)))
                        .on_click(cx.listener(move |v, _, w, cx| v.apply(Some(tool), w, cx))),
                );
            }
            list = list.child(line);
        }
        list
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = match self.mode {
            Mode::Apps => "快速启动",
            Mode::Tools => "更多工具",
            Mode::Sort => "调整顺序",
        };
        let header = h_flex()
            .border_b_1()
            .border_color(rgb(LINE))
            .h(px(60.))
            .px_6()
            .justify_between()
            .child(
                div()
                    .text_size(px(19.))
                    .font_weight(FontWeight::MEDIUM)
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
        let body = if self.mode == Mode::Apps {
            self.apps(cx)
        } else {
            self.tools(cx)
        };
        let footer = h_flex()
            .border_t_1()
            .border_color(rgb(LINE))
            .h(px(60.))
            .rounded_b(px(6.))
            .bg(rgb(0xf8fafc))
            .justify_center()
            .gap_2()
            .child(
                Button::new("tools-close")
                    .label(if self.mode == Mode::Tools {
                        "关闭"
                    } else {
                        "取消"
                    })
                    .w(px(if self.mode == Mode::Tools { 220. } else { 136. }))
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            )
            .when(self.mode != Mode::Tools, |row| {
                row.child(
                    Button::new("tools-save")
                        .primary()
                        .label("保存")
                        .w(px(136.))
                        .on_click(cx.listener(|v, _, w, cx| v.apply(None, w, cx))),
                )
            });
        v_flex()
            .flex_none()
            .w_full()
            .rounded(px(6.))
            .bg(white())
            .text_color(rgb(0x172639))
            .text_size(px(14.))
            .child(header)
            .child(body)
            .child(footer)
    }
}
