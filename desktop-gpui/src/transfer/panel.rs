use super::*;
use crate::ui::{BLUE, INK, LINE, MUTED, PAPER, WASH};
use gpui_kit::{AnimationExt, FontFeatures, FontWeight, component::tooltip::Tooltip};
use std::time::Duration;

const FAILURE: u32 = 0xc1383d;
const SUCCESS: u32 = 0x138256;

fn card() -> Div {
    v_flex()
        .flex_none()
        .mx(px(12.))
        .mt(px(8.))
        .mb(px(12.))
        .rounded(px(14.))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(PAPER))
        .text_color(rgb(INK))
        .text_size(px(13.))
        .font_features(FontFeatures(vec![("tnum".into(), 1)].into()))
}

fn strip() -> Div {
    h_flex().flex_none().h(px(44.)).px(px(12.)).gap(px(8.))
}

fn symbol(glyph: Glyph, color: u32) -> Icon {
    Icon::new(glyph).size(px(18.)).text_color(rgb(color))
}

fn muted(text: impl Into<gpui_kit::SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn name(id: impl Into<gpui_kit::ElementId>, value: &str) -> gpui_kit::Stateful<Div> {
    let full = value.to_owned();
    div()
        .id(id)
        .min_w_0()
        .flex_1()
        .truncate()
        .child(full.clone())
        .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
}

fn fraction(done: usize, total: usize) -> f32 {
    done.min(total) as f32 / total.max(1) as f32
}

fn progress(done: usize, total: usize, height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .rounded_full()
        .bg(rgb(LINE))
        .child(
            div()
                .h_full()
                .w(gpui_kit::relative(fraction(done, total)))
                .rounded_full()
                .bg(rgb(BLUE)),
        )
}

fn progress_label(done: usize, total: usize) -> String {
    let percent = (done.min(total) as u64 * 100) / total.max(1) as u64;
    format!("{} / {} · {percent}%", size_label(done), size_label(total))
}

// Time only this file's data phase. A subsequent file may wait for approval.
fn rate_label(bytes: usize, total: usize, elapsed: Duration) -> Option<String> {
    if bytes == 0 || bytes >= total || elapsed < Duration::from_secs(1) {
        return None;
    }
    let rate = bytes as f64 / elapsed.as_secs_f64();
    if rate < 1. {
        return None;
    }
    let seconds = ((total - bytes) as f64 / rate).ceil() as u64;
    let time = if seconds >= 60 {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    } else {
        format!("{seconds} 秒")
    };
    Some(format!(
        "均速 {}/s · 本项约剩 {time}",
        size_label(rate as usize)
    ))
}

impl Job {
    fn rate(&self) -> Option<String> {
        rate_label(self.offset, self.total, self.started_at?.elapsed())
    }
}

impl Desktop {
    pub(super) fn incoming_file_panel(&self, job: &Job, action: &str, actions: Div) -> Div {
        let picking = job.stage == Stage::Picking;
        let (peer, id) = if picking {
            (job.peer.as_str(), job.target.as_str())
        } else {
            job.peer.rsplit_once(" · ").unwrap_or((&job.peer, ""))
        };
        let header = strip()
            .child(symbol(
                if picking {
                    Glyph::ArrowUp
                } else {
                    Glyph::ArrowDown
                },
                BLUE,
            ))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(action.to_owned()),
            )
            .child(name("file-peer", peer))
            .when(!id.is_empty(), |r| r.child(muted(format!("ID {id}"))))
            .when(picking, |r| r.child(muted("单个文件不超过 64 MB")))
            .child(actions.flex_none());
        card().child(header).when(!picking, |c| {
            c.child(
                strip()
                    .border_t_1()
                    .border_color(rgb(LINE))
                    .child(symbol(Glyph::FileText, MUTED))
                    .child(name("incoming-file", &job.name))
                    .when(job.stage == Stage::Receiving, |r| {
                        r.when_some(job.rate(), |r, label| r.child(muted(label)))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(104.))
                                    .child(progress(job.offset, job.total, 5.)),
                            )
                            .child(muted(progress_label(job.offset, job.total)))
                    })
                    .when(job.stage != Stage::Receiving, |r| {
                        r.child(muted(size_label(job.total)))
                    }),
            )
        })
    }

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
        let (done, total) = job.queue.progress(job.offset);
        let expanded = review || retry.is_some() || job.details_open;
        let mut panel = card();
        if expanded {
            let row_height = if review { 32. } else { 40. };
            let visible = if retry.is_some() { 1 } else { count.min(5) };
            let height = row_height * visible as f32;
            let mut list = v_flex()
                .id("file-queue-list")
                .overflow_y_scroll()
                .h(px(height))
                .flex_none();
            for (i, item) in rows.iter().enumerate() {
                let active = !review && i == index;
                if retry.is_some() && !active {
                    continue;
                }
                let item = retry.unwrap_or(item);
                let (label, color) = match item.result {
                    Some(ResultKind::Sent) => ("已送达", SUCCESS),
                    Some(ResultKind::Skipped) => ("已取消", MUTED),
                    Some(ResultKind::Failed(reason)) => (reason, FAILURE),
                    None if active => (state, BLUE),
                    None => ("排队中", MUTED),
                };
                list = list.child(
                    h_flex()
                        .h(px(row_height))
                        .flex_none()
                        .gap(px(8.))
                        .mx(px(6.))
                        .px(px(6.))
                        .rounded(px(6.))
                        .when(active, |r| r.bg(rgb(WASH)))
                        .hover(|r| r.bg(rgb(WASH)))
                        .child(muted(format!("{}", i + 1)).w(px(20.)))
                        .child(
                            Icon::new(Glyph::FileText)
                                .size(px(16.))
                                .text_color(rgb(MUTED)),
                        )
                        .child(name(("queued-file", i), &item.name))
                        .child(muted(size_label(item.bytes)))
                        .when(review && count > 1, |r| {
                            r.child(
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
                        .when(!review, |r| {
                            let sending = active && job.stage == Stage::Sending;
                            let text = if sending {
                                format!(
                                    "{label} · {:.0}%",
                                    (fraction(job.offset, job.total) * 100.).floor()
                                )
                            } else {
                                label.to_owned()
                            };
                            r.child(
                                v_flex()
                                    .w(px(230.))
                                    .gap(px(3.))
                                    .text_size(px(12.))
                                    .text_color(rgb(color))
                                    .child(name(("file-state", i), &text).flex_none())
                                    .when(sending, |v| {
                                        v.child(progress(job.offset, job.total, 3.))
                                    }),
                            )
                        }),
                );
            }
            let records = div().flex_none().overflow_hidden().child(list);
            if review || retry.is_some() || self.settings.reduce_motion {
                panel = panel.child(records);
            } else {
                panel = panel.child(records.with_animation(
                    "expand-transfer-rows",
                    crate::ui::entrance(200),
                    move |d, t| d.h(px(height * t)),
                ));
            }
        }
        let title = if let Some(candidate) = retry {
            format!("重试第 {} 个 · {}", index + 1, size_label(candidate.bytes))
        } else if review {
            format!("发送 {count} 个文件 · {}", size_label(total))
        } else {
            format!("{state}　{} / {count}", index + 1)
        };
        let failed = paused && retry.is_none();
        let header = strip()
            .when(expanded, |r| r.border_t_1().border_color(rgb(LINE)))
            .child(if failed {
                symbol(Glyph::CircleAlert, FAILURE)
            } else {
                symbol(Glyph::ArrowUp, BLUE)
            })
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(name("outgoing-peer", &job.peer))
            .child(muted(format!("ID {}", job.target)))
            .when(!review && retry.is_none(), |r| {
                let toggle = if expanded {
                    "收起传输明细"
                } else {
                    "展开传输明细"
                };
                r.child(
                    div()
                        .w(px(104.))
                        .flex_none()
                        .child(progress(done, total, 5.)),
                )
                .child(muted(progress_label(done, total)))
                .child(
                    Button::new("toggle-file-records")
                        .ghost()
                        .size(px(30.))
                        .accessibility_label(toggle)
                        .tooltip(toggle)
                        .icon(Icon::new(if expanded {
                            Glyph::ChevronDown
                        } else {
                            Glyph::ChevronUp
                        }))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(current) = v.transfer.0.as_mut()
                                && current.ticket == ticket
                            {
                                current.details_open = !current.details_open;
                                cx.notify();
                            }
                        })),
                )
            });
        panel = panel.child(header);
        let mut buttons = strip();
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
                        .text_color(rgb(MUTED))
                        .child("对方将逐个确认接收"),
                )
                .child(div().flex_1());
        } else {
            if retry.is_some() {
                buttons = buttons
                    .child(muted("确认后将从头发送，请核对文件和接收设备"))
                    .child(div().flex_1());
            } else {
                buttons = buttons.child(name("current-file", &row.name));
                if let Some(ResultKind::Failed(reason)) = row.result {
                    buttons = buttons.child(muted(reason).text_color(rgb(FAILURE)));
                } else if job.stage == Stage::Sending {
                    buttons = buttons.when_some(job.rate(), |r, text| r.child(muted(text)));
                } else if index > 0 {
                    buttons = buttons.child(muted(job.queue.summary()));
                }
            }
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
            if !paused && !stopping && !last {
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

#[cfg(test)]
mod tests {
    use super::{Duration, progress_label, rate_label};

    #[test]
    fn file_rate_excludes_waiting_and_hides_unreliable_estimates() {
        assert_eq!(rate_label(0, 2048, Duration::from_secs(2)), None);
        assert_eq!(rate_label(1024, 2048, Duration::from_millis(900)), None);
        assert_eq!(rate_label(2048, 2048, Duration::from_secs(2)), None);
        assert_eq!(
            rate_label(2048, 65536, Duration::from_secs(2)).as_deref(),
            Some("均速 1.0 KB/s · 本项约剩 1 分 2 秒"),
        );
    }

    #[test]
    fn pending_final_ack_does_not_show_one_hundred_percent() {
        assert_eq!(progress_label(999, 1000), "999 B / 1000 B · 99%");
        assert_eq!(progress_label(1000, 1000), "1000 B / 1000 B · 100%");
    }
}
