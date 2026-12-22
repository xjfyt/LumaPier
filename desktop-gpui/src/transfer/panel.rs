use super::{queue::ResultKind, *};

fn pane(icon: Glyph, label: &'static str, text: &str, sub: String) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .py_2()
        .px_3()
        .gap_1()
        .rounded_md()
        .border_1()
        .border_color(rgb(0xdfe8f4))
        .bg(white())
        .child(
            h_flex()
                .gap_2()
                .text_color(rgb(0x516887))
                .text_size(px(12.))
                .child(Icon::new(icon).size(px(16.)).text_color(rgb(0x3277f6)))
                .child(label)
                .child(div().flex_1())
                .child(sub),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(rgb(0x141f2e))
                .truncate()
                .child(text.to_owned()),
        )
}

impl Desktop {
    pub(super) fn file_review(&self, job: &Job, cx: &Context<Self>) -> Div {
        let ticket = job.ticket;
        let rows = &job.queue.rows;
        let count = rows.len();

        let review = job.stage == Stage::Review;
        let paused = job.stage == Stage::Paused;
        let retry = job.queue.retry.as_ref();
        let index = if paused {
            job.queue.index.saturating_sub(1)
        } else {
            job.queue.index
        };
        let Some(row) = rows.get(index) else {
            return div();
        };
        let last = index + 1 == count;
        let stopping = matches!(job.stage, Stage::Stopping | Stage::Skipping);
        let state = match job.stage {
            Stage::Review => "待发送",
            Stage::Preparing => "准备发送",
            Stage::Offering | Stage::Waiting => "等待接收",
            Stage::Sending => "正在发送",
            Stage::Skipping | Stage::Stopping => "正在取消",
            Stage::Paused if retry.is_some() => "待确认",
            Stage::Paused if last => "未送达",
            _ => "已暂停",
        };
        let total: usize = rows.iter().map(|row| row.bytes).sum();
        let progress = job.offset as f32 / job.total.max(1) as f32;
        let subtitle = if let Some(candidate) = retry {
            format!("重试第 {} 个 · {}", index + 1, size_label(candidate.bytes))
        } else if review {
            format!("{} 个文件 · {}", count, size_label(total))
        } else {
            format!("第 {} / {} 个 · {}", index + 1, count, state)
        };
        let current = if review && count > 1 {
            "请核对下方文件列表"
        } else {
            &row.name
        };
        let mut list = v_flex()
            .id("file-queue-list")
            .overflow_y_scroll()
            .h(px(32. * count.min(3) as f32))
            .bg(white())
            .rounded_md();
        for (i, item) in rows.iter().enumerate() {
            let active = !review && i == index;
            let item = retry.filter(|_| active).unwrap_or(item);
            let (label, color) = match item.result {
                Some(ResultKind::Sent) => ("已送达", 0x08784b),
                Some(ResultKind::Skipped) => ("已取消", 0x607184),
                Some(ResultKind::Failed(_)) => ("未送达", 0xb84235),
                None if active => (state, 0x1964db),
                None => ("排队中", 0x607184),
            };
            list = list.child(
                h_flex()
                    .h(px(32.))
                    .flex_none()
                    .gap_2()
                    .px_3()
                    .text_size(px(13.))
                    .when(active, |row| row.bg(rgb(0xe3efff)))
                    .child(
                        div()
                            .w(px(22.))
                            .text_color(rgb(0x607184))
                            .child(format!("{}", i + 1)),
                    )
                    .child(div().min_w_0().flex_1().truncate().child(item.name.clone()))
                    .child(
                        div()
                            .text_color(rgb(0x607184))
                            .child(size_label(item.bytes)),
                    )
                    .when(review && count > 1, |row| {
                        row.child(
                            Button::new(("remove-transfer", i))
                                .ghost()
                                .h(px(26.))
                                .label("移除")
                                .accessibility_label(format!("移除 {}", item.name))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(job) = v.transfer.0.as_mut() {
                                        job.remove_file(ticket, i);
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .when(!review, |row| {
                        row.child(div().text_color(rgb(color)).child(label))
                    }),
            );
        }
        let mut panel = v_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_2()
            .bg(rgb(0xf0f6fe))
            .border_b_1()
            .border_color(rgb(0xdce8f7))
            .child(
                h_flex()
                    .gap_3()
                    .child(pane(Glyph::FileText, "本机文件", current, subtitle))
                    .child(
                        Icon::new(Glyph::ArrowRight)
                            .size(px(19.))
                            .text_color(rgb(0x3277f6)),
                    )
                    .child(pane(
                        Glyph::Monitor,
                        "接收设备",
                        &job.peer,
                        format!("ID {}", job.target),
                    )),
            );
        if count > 1 {
            panel = panel.child(list);
        }
        let mut buttons = h_flex().w_full().gap_2();
        if review {
            buttons = buttons
                .child(
                    Button::new("pick-file-again")
                        .ghost()
                        .label("重新选择")
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.transfer.pending(ticket, Stage::Review) {
                                v.pick_source(cx);
                            }
                        })),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0x516887))
                        .child("对方将逐个确认接收"),
                )
                .child(div().flex_1());
        } else {
            let (note, color) = match row.result {
                _ if retry.is_some() => ("请核对文件和接收设备".into(), 0x516887),
                Some(ResultKind::Failed(note)) => (note.to_owned(), 0xb84235),
                _ => (job.queue.summary(), 0x516887),
            };
            buttons = buttons.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(rgb(color))
                    .child(note),
            );
            if paused && retry.is_none() {
                buttons = buttons.child(
                    Button::new("retry-file")
                        .ghost()
                        .label("重试此文件")
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if v.transfer.pending(ticket, Stage::Paused) {
                                v.pick_source(cx);
                            }
                        })),
                );
            }
            if !paused && !stopping {
                if job.stage == Stage::Sending {
                    panel = panel.child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .bg(rgb(0xc5ddfa))
                            .rounded_full()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui_kit::relative(progress))
                                    .bg(rgb(0x3277f6))
                                    .rounded_full(),
                            ),
                    );
                    buttons = buttons.child(div().flex_none().text_size(px(13.)).child(format!(
                        "{} / {} · {:.0}%",
                        size_label(job.offset),
                        size_label(job.total),
                        progress * 100.
                    )));
                }
                if index + 1 < count {
                    buttons = buttons.child(
                        Button::new("skip-current-file")
                            .ghost()
                            .label("取消当前")
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.cancel_queue(ticket, false, cx)),
                            ),
                    );
                }
            }
        }
        if retry.is_some() {
            buttons = buttons.child(
                Button::new("discard-retry")
                    .label("取消重试")
                    .on_click(cx.listener(move |v, _, _, cx| v.cancel_queue(ticket, false, cx))),
            );
        } else if job.stage != Stage::Stopping {
            buttons = buttons.child(
                Button::new("cancel-file-review")
                    .label(if paused && last {
                        "关闭"
                    } else if review || count == 1 {
                        "取消"
                    } else {
                        "取消全部"
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.cancel_queue(ticket, true, cx))),
            );
        }
        if review || (paused && !last) || retry.is_some() {
            buttons = buttons.child(
                Button::new("confirm-file")
                    .primary()
                    .label(if review {
                        "确认发送"
                    } else if retry.is_some() {
                        "确认重试"
                    } else {
                        "发送剩余文件"
                    })
                    .on_click(cx.listener(move |v, _, _, cx| v.confirm_file(ticket, cx))),
            );
        }
        panel.child(buttons)
    }
}
