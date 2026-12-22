//! One explicitly approved, same-account transfer per desktop. Only the file
//! picker can supply a local path. The peer cannot browse or open local files.
mod storage;
mod wire;

use crate::{Desktop, account};
use gpui_kit::{
    Context, Div, PathPromptOptions,
    component::{
        Icon,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    div,
    prelude::*,
    px, rgb, white,
};
use gpui_kit_assets::IconName as Glyph;
use serde_json::json;
use std::path::PathBuf;
use uuid::Uuid;
pub(crate) use wire::Event;

const LOST: &str = "连接中断，请重新发送";
const BAD: &str = "文件传输异常，已取消";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Picking,
    Review,
    Offering,
    Waiting,
    Sending,
    Invited,
    Choosing,
    Accepted,
    Receiving,
    Verifying,
    Saved,
}

struct Job {
    // UUID for local dialog callbacks; server-issued sid for wire traffic.
    ticket: Uuid,
    sid: Option<String>,
    peer: String,
    target: String,
    stage: Stage,
    name: String,
    total: usize,
    offset: usize,
    data: Vec<u8>,
    checksum: String,
    path: Option<PathBuf>,
}

impl Job {
    fn new(stage: Stage, peer: String) -> Self {
        Self {
            ticket: Uuid::new_v4(),
            sid: None,
            peer,
            target: String::new(),
            stage,
            name: String::new(),
            total: 0,
            offset: 0,
            data: Vec::new(),
            checksum: String::new(),
            path: None,
        }
    }
    fn size_label(&self) -> String {
        if self.total < 1024 {
            format!("{} B", self.total)
        } else if self.total < 1024 * 1024 {
            format!("{:.1} KB", self.total as f64 / 1024.)
        } else {
            format!("{:.1} MB", self.total as f64 / 1048576.)
        }
    }

    // The destination and immutable snapshot both belong to the same review.
    // A stale action must not send a subsequent selection to a different peer.
    fn confirm(&mut self, ticket: Uuid) -> Option<serde_json::Value> {
        if ticket != self.ticket || self.stage != Stage::Review {
            return None;
        }
        self.stage = Stage::Offering;
        Some(json!({
            "type":"file_offer", "id":self.target, "name":self.name,
            "size":self.total, "sha256":self.checksum
        }))
    }
    fn finished(&self, reason: &str) -> &'static str {
        if self.stage == Stage::Saved {
            return "文件已保存";
        }
        match reason {
            "completed" if self.stage == Stage::Sending && self.offset == self.total => {
                "文件已送达"
            }
            "busy" => "对方正在使用其他功能，请稍后重试",
            "declined" => "对方未接受文件",
            "closed" => "文件传输已取消",
            "timeout" => "文件传输超时，请重试",
            "unavailable" => "对方暂时无法接收，请确认两端均已更新且在线",
            _ => BAD,
        }
    }
}

#[derive(Default)]
pub(super) struct Transfer(Option<Job>);
impl Transfer {
    pub(super) fn busy(&self) -> bool {
        self.0.is_some()
    }
    fn pending(&self, ticket: Uuid, stage: Stage) -> bool {
        self.0
            .as_ref()
            .is_some_and(|job| job.ticket == ticket && job.stage == stage)
    }
}

impl Desktop {
    fn cancel_transfer(&mut self, note: &str, cx: &mut Context<Self>) {
        if let Some(job) = self.transfer.0.take() {
            if let Some(sid) = job.sid {
                self.transfer_send(json!({"type":"file_end","sid":sid}));
            }
            self.notice = note.to_string();
            cx.notify();
        }
    }

    fn can_transfer(&self, id: &str, cx: &Context<Self>) -> bool {
        account::valid_id(id)
            && !self.is_local_id(id, cx)
            && self.session.is_some()
            && self.live.ready
            && !self.live.engaged()
            && !self.power.busy()
            && !self.catalog.busy()
    }

    pub(super) fn offer_file(&mut self, id: String, name: String, cx: &mut Context<Self>) {
        if self.transfer.busy()
            || !self.can_transfer(&id, cx)
            || !self
                .directory
                .devices
                .iter()
                .any(|d| d.id == id && d.online == Some(true))
        {
            self.notice = "请先结束当前操作并选择在线设备".into();
            cx.notify();
            return;
        }
        self.notice.clear();
        let mut job = Job::new(Stage::Picking, name);
        job.target = id;
        self.transfer.0 = Some(job);
        self.pick_source(cx);
    }

    fn pick_source(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.transfer.0.as_mut() else {
            return;
        };
        job.stage = Stage::Picking;
        job.ticket = Uuid::new_v4();
        let ticket = job.ticket;
        let id = job.target.clone();
        cx.notify();
        let choice = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择要发送的文件".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = choice.await;
            if !this
                .update(cx, |v, _| v.transfer.pending(ticket, Stage::Picking))
                .unwrap_or(false)
            {
                return;
            }
            let result = match picked {
                Ok(Ok(Some(paths))) if paths.len() == 1 => {
                    cx.background_executor()
                        .spawn(async move { storage::selected(&paths[0]) })
                        .await
                }
                Ok(Ok(None)) => Err(""),
                _ => Err("无法选择文件，请重试"),
            };
            let _ = this.update(cx, |v, cx| {
                if !v.transfer.pending(ticket, Stage::Picking) {
                    return;
                }
                if !v.can_transfer(&id, cx) {
                    v.cancel_transfer(LOST, cx);
                    return;
                }
                let Some(job) = v.transfer.0.as_mut() else {
                    return;
                };
                match result {
                    Err(note) if !job.data.is_empty() => {
                        job.stage = Stage::Review;
                        v.notice = note.into();
                        cx.notify();
                    }
                    Err(note) => v.cancel_transfer(note, cx),
                    Ok((name, data, sha256)) => {
                        job.name = name;
                        job.total = data.len();
                        job.data = data;
                        job.checksum = sha256;
                        job.stage = Stage::Review;
                        v.notice.clear();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn confirm_file(&mut self, ticket: Uuid, cx: &mut Context<Self>) {
        let Some(job) = self.transfer.0.as_ref() else {
            return;
        };
        if !self.transfer.pending(ticket, Stage::Review) {
            return;
        }
        if !self.can_transfer(&job.target, cx)
            || !self
                .directory
                .devices
                .iter()
                .any(|d| d.id == job.target && d.online == Some(true))
        {
            self.cancel_transfer("对方暂时无法接收，请确认设备在线", cx);
            return;
        }
        if let Some(offer) = self.transfer.0.as_mut().and_then(|j| j.confirm(ticket)) {
            if self.transfer_send(offer) {
                self.notice.clear();
                cx.notify();
            } else {
                self.cancel_transfer(LOST, cx);
            }
        }
    }

    fn choose_destination(&mut self, ticket: Uuid, cx: &mut Context<Self>) {
        if !self.transfer.pending(ticket, Stage::Invited) {
            return;
        }
        let Some(job) = &mut self.transfer.0 else {
            return;
        };
        job.stage = Stage::Choosing;
        let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let folder = home.join("Downloads");
        let choice = cx.prompt_for_new_path(
            if folder.is_dir() { &folder } else { &home },
            Some(&job.name),
        );
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match choice.await {
                Ok(Ok(Some(path))) => storage::destination(&path).map(|_| path),
                Ok(Ok(None)) => Err("已取消接收"),
                _ => Err("无法选择保存位置"),
            };
            let _ = this.update(cx, |v, cx| {
                if !v.transfer.pending(ticket, Stage::Choosing) {
                    return;
                }
                let path = match result {
                    Ok(path) => path,
                    Err(note) => {
                        v.cancel_transfer(note, cx);
                        return;
                    }
                };
                let Some(job) = &mut v.transfer.0 else { return };
                job.path = Some(path);
                job.stage = Stage::Accepted;
                let accept = json!({"type":"file_accept","sid":job.sid});
                if !v.transfer_send(accept) {
                    v.cancel_transfer(LOST, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn receive_transfer(&mut self, msg: Event, cx: &mut Context<Self>) {
        match msg {
            Event::FileOffer {
                sid,
                id,
                peer,
                name,
                size,
                sha256,
            } => {
                if self.transfer.busy()
                    || !self.can_transfer(&id, cx)
                    || !wire::valid_offer(&sid, &name, size, &sha256)
                {
                    self.transfer_send(json!({"type":"file_end","sid":sid}));
                    return;
                }
                let mut job = Job::new(Stage::Invited, format!("{peer} · {id}"));
                job.sid = Some(sid);
                job.name = name;
                job.total = size as usize;
                job.checksum = sha256;
                self.transfer.0 = Some(job);
                self.notice.clear();
                self.foreground(cx);
            }
            Event::Waiting { sid } => {
                if let Some(job) = &mut self.transfer.0
                    && job.stage == Stage::Offering
                    && wire::valid_sid(&sid)
                {
                    job.sid = Some(sid);
                    job.stage = Stage::Waiting;
                } else {
                    self.transfer_send(json!({"type":"file_end","sid":sid}));
                }
            }
            Event::Started { sid } => {
                let Some(job) = &mut self.transfer.0 else {
                    return;
                };
                if job.sid.as_ref() != Some(&sid) {
                    return;
                }
                match job.stage {
                    Stage::Waiting => {
                        job.stage = Stage::Sending;
                        let packet = wire::packet(&sid, &job.data, 0);
                        if !self.transfer_chunk(packet) {
                            self.cancel_transfer(LOST, cx);
                        }
                    }
                    Stage::Accepted => {
                        job.stage = Stage::Receiving;
                        if job.data.try_reserve_exact(job.total).is_err() {
                            self.cancel_transfer("可用内存不足，已取消传输", cx);
                        }
                    }
                    _ => self.cancel_transfer(BAD, cx),
                }
            }
            Event::Ack { sid, offset } => {
                let Some(job) = &mut self.transfer.0 else {
                    return;
                };
                if job.sid.as_ref() != Some(&sid) {
                    return;
                }
                if job.stage != Stage::Sending
                    || job.offset >= job.total
                    || wire::next(job.offset, job.total) as u64 != offset
                {
                    self.cancel_transfer(BAD, cx);
                    return;
                }
                job.offset = offset as usize;
                if job.offset < job.total {
                    let packet = wire::packet(&sid, &job.data, job.offset);
                    if !self.transfer_chunk(packet) {
                        self.cancel_transfer(LOST, cx);
                    }
                }
            }
            Event::Ended { sid, reason } => {
                let Some(job) = &self.transfer.0 else { return };
                if job.sid != sid || (sid.is_none() && job.stage != Stage::Offering) {
                    return;
                }
                self.notice = job.finished(&reason).into();
                self.transfer.0 = None;
            }
        }
        cx.notify();
    }

    pub(super) fn receive_chunk(&mut self, packet: Vec<u8>, cx: &mut Context<Self>) {
        let Some(job) = &mut self.transfer.0 else {
            return;
        };
        let Some(sid) = job.sid.clone() else { return };
        if job.stage != Stage::Receiving {
            return;
        }
        if !wire::receive(&sid, &packet, &mut job.data, job.total) {
            self.cancel_transfer(BAD, cx);
            return;
        }
        job.offset = job.data.len();
        let ack = json!({"type":"file_ack","sid":sid,"offset":job.offset});
        if job.offset < job.total {
            if !self.transfer_send(ack) {
                self.cancel_transfer(LOST, cx);
            }
        } else {
            let Some(path) = job.path.take() else {
                self.cancel_transfer(BAD, cx);
                return;
            };
            job.stage = Stage::Verifying;
            let data = std::mem::take(&mut job.data);
            let hash = std::mem::take(&mut job.checksum);
            let ticket = job.ticket;
            let stage = cx
                .background_executor()
                .spawn(async move { storage::Staged::prepare(path, data, &hash) });
            cx.spawn(async move |this, cx| {
                let result = stage.await;
                let _ = this.update(cx, |v, cx| {
                    if !v.transfer.pending(ticket, Stage::Verifying) {
                        return;
                    }
                    if let Err(note) = result.and_then(storage::Staged::commit) {
                        v.cancel_transfer(note, cx);
                        return;
                    }
                    if let Some(job) = &mut v.transfer.0 {
                        job.stage = Stage::Saved;
                    }
                    if !v.transfer_send(ack) {
                        v.cancel_transfer("文件已保存，但未能通知发送方", cx);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn file_review(&self, job: &Job, cx: &Context<Self>) -> Div {
        let ticket = job.ticket;
        let pane = |icon: Glyph, title: &'static str, text: &str, sub: String| {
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
                        .child(title)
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
        };
        v_flex()
            .flex_none()
            .px_4()
            .py_3()
            .gap_2()
            .bg(rgb(0xf0f6fe))
            .border_b_1()
            .border_color(rgb(0xdce8f7))
            .child(
                h_flex()
                    .gap_3()
                    .child(pane(
                        Glyph::FileText,
                        "本机文件",
                        &job.name,
                        job.size_label(),
                    ))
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
            )
            .child(
                h_flex()
                    .gap_2()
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
                            .child("对方同意后开始传输"),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("cancel-file-review")
                            .label("取消")
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if v.transfer.pending(ticket, Stage::Review) {
                                    v.cancel_transfer("", cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("confirm-file")
                            .primary()
                            .label("确认发送")
                            .on_click(cx.listener(move |v, _, _, cx| v.confirm_file(ticket, cx))),
                    ),
            )
    }

    pub(super) fn transfer_banner(&self, cx: &Context<Self>) -> Div {
        let Some(job) = &self.transfer.0 else {
            return div();
        };
        let ticket = job.ticket;
        let invited = job.stage == Stage::Invited;
        let action = match job.stage {
            Stage::Picking => "选择要发送的文件",
            Stage::Review => return self.file_review(job, cx),
            Stage::Offering | Stage::Waiting => "等待对方接收",
            Stage::Sending => "正在发送",
            Stage::Invited => "想发送文件给你",
            Stage::Choosing => "选择保存位置",
            Stage::Accepted | Stage::Receiving => "正在接收",
            Stage::Verifying => "正在校验文件",
            Stage::Saved => "文件已保存",
        };
        let label = if job.name.is_empty() {
            "单个文件不超过 64 MB".to_owned()
        } else {
            format!("{} · {}", job.name, job.size_label())
        };
        let sending = matches!(job.stage, Stage::Sending | Stage::Receiving);
        let progress = job.offset as f32 / job.total.max(1) as f32;
        h_flex()
            .gap_3()
            .flex_none()
            .px_4()
            .py_2()
            .bg(rgb(0xf0f6fe))
            .border_b_1()
            .border_color(rgb(0xdce8f7))
            .child(
                Icon::new(Glyph::FileText)
                    .size(px(20.))
                    .text_color(rgb(0x3277f6)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().truncate().child(format!("{action} · {}", job.peer)))
                    .child(
                        div()
                            .text_size(gpui_kit::px(13.))
                            .text_color(rgb(0x456080))
                            .child(label),
                    )
                    .when(sending, |v| {
                        v.child(
                            div().w_full().h(gpui_kit::px(3.)).bg(rgb(0xc5ddfa)).child(
                                div()
                                    .h_full()
                                    .w(gpui_kit::relative(progress))
                                    .bg(rgb(0x3277f6)),
                            ),
                        )
                    }),
            )
            .when(sending, |bar| bar.child(format!("{:.0}%", 100. * progress)))
            .when(invited, |bar| {
                bar.child(
                    Button::new("accept-file")
                        .primary()
                        .label("另存为")
                        .on_click(cx.listener(move |v, _, _, cx| v.choose_destination(ticket, cx))),
                )
            })
            .when(
                !matches!(job.stage, Stage::Offering | Stage::Saved),
                |bar| {
                    bar.child(
                        Button::new("cancel-file")
                            .label(if invited { "拒绝" } else { "取消" })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if v.transfer
                                    .0
                                    .as_ref()
                                    .is_some_and(|active| active.ticket == ticket)
                                {
                                    v.cancel_transfer("文件传输已取消", cx);
                                }
                            })),
                    )
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, Stage, Uuid, storage};

    #[test]
    fn only_current_review_can_offer_the_chosen_snapshot_once() {
        let mut job = Job::new(Stage::Picking, "收件电脑".into());
        let first = job.ticket;
        job.target = "1234567890".into();
        assert!(job.confirm(first).is_none());
        job.ticket = Uuid::new_v4();
        job.name = "照片.jpg".into();
        job.data = vec![23; 4096];
        job.total = job.data.len();
        job.checksum = storage::digest(&job.data);
        job.stage = Stage::Review;
        assert_eq!(job.size_label(), "4.0 KB");
        assert!(job.confirm(first).is_none());
        let message = job.confirm(job.ticket).unwrap();
        assert_eq!(message["type"], "file_offer");
        assert_eq!(message["name"], job.name);
        assert_eq!(message["size"], job.total);
        assert_eq!(message["id"], job.target);
        assert_eq!(message["sha256"], job.checksum);
        assert!(job.confirm(job.ticket).is_none());
    }
}
