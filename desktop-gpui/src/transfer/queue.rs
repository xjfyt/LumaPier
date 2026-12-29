//! Multiple files are a client-side sequence of separate, revocable offers.
//! No remote directory access, batch consent, or remote path negotiation.
use super::{storage::Source, *};
use std::time::{Duration, Instant};

const MAX_FILES: usize = 32;
// Keep the existing two-second server invitation limit. Start timing from
// the response rather than the request to account for network jitter.
const GAP: Duration = Duration::from_millis(2100);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ResultKind {
    Sent,
    Skipped,
    Failed(&'static str),
}

pub(super) struct Row {
    pub name: String,
    pub bytes: usize,
    source: Option<Source>,
    pub result: Option<ResultKind>,
}

#[derive(Default)]
pub(super) struct Queue {
    pub rows: Vec<Row>,
    pub index: usize,
    pub last: Option<Instant>,
    pub retry: Option<Row>,
}

impl Queue {
    pub fn selected(paths: Vec<PathBuf>) -> Result<Self, &'static str> {
        if !(1..=MAX_FILES).contains(&paths.len()) {
            return Err("每次可选择 1 到 32 个文件");
        }
        let mut queue = Self::default();
        let mut seen = std::collections::HashSet::new();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            let file = Source::open(&path)?;
            queue.rows.push(Row {
                name: file.name.clone(),
                bytes: file.size,
                source: Some(file),
                result: None,
            });
        }
        Ok(queue)
    }

    pub fn summary(&self) -> String {
        let mut sent = 0;
        let mut failed = 0;
        let mut skipped = 0;
        for item in &self.rows {
            match item.result {
                Some(ResultKind::Sent) => sent += 1,
                Some(ResultKind::Failed(_)) => failed += 1,
                Some(ResultKind::Skipped) => skipped += 1,
                None => {}
            }
        }
        let mut msg = format!("已送达 {sent} 个文件");
        if failed > 0 {
            msg.push_str(&format!(" · {failed} 个失败"))
        }
        if skipped > 0 {
            msg.push_str(&format!(" · {skipped} 个已取消"))
        }
        msg
    }

    // Keep the selected byte total visible after a refusal or a skip.
    // Only completed files and the current file's confirmed bytes count.
    pub fn progress(&self, offset: usize) -> (usize, usize) {
        let mut delivered = 0;
        let mut total = 0;
        for (i, row) in self.rows.iter().enumerate() {
            total += row.bytes;
            if row.result == Some(ResultKind::Sent) {
                delivered += row.bytes;
            } else if i == self.index && row.result.is_none() {
                delivered += offset.min(row.bytes);
            }
        }
        (delivered, total)
    }
}

impl Job {
    pub(super) fn remove_file(&mut self, ticket: Uuid, index: usize) {
        if self.ticket == ticket
            && self.stage == Stage::Review
            && self.queue.rows.len() > 1
            && index < self.queue.rows.len()
        {
            self.queue.rows.remove(index);
            self.ticket = Uuid::new_v4();
        }
    }

    // Keep the original failed row and remaining queue untouched until the
    // sender approves this fresh selection. Never reopen an old path.
    pub(super) fn select_retry(&mut self, mut selected: Queue) -> Result<(), &'static str> {
        let Some(failed) = self
            .queue
            .index
            .checked_sub(1)
            .and_then(|i| self.queue.rows.get(i))
        else {
            return Err(BAD);
        };
        if self.stage != Stage::Paused || !matches!(failed.result, Some(ResultKind::Failed(_))) {
            return Err(BAD);
        }
        if selected.rows.len() != 1 || selected.rows[0].name != failed.name {
            return Err("请选择与失败文件同名的文件");
        }
        self.queue.retry = selected.rows.pop();
        self.ticket = Uuid::new_v4();
        Ok(())
    }

    fn approve_next(&mut self, ticket: Uuid) -> bool {
        if self.ticket != ticket || !matches!(self.stage, Stage::Paused | Stage::Review) {
            return false;
        }
        if let Some(retry) = self.queue.retry.take() {
            self.queue.index -= 1;
            self.queue.rows[self.queue.index] = retry;
        }
        self.queue.index < self.queue.rows.len()
    }

    fn take_next(&mut self) -> Option<Source> {
        let row = self.queue.rows.get_mut(self.queue.index)?;
        let source = row.source.take()?;
        self.ticket = Uuid::new_v4();
        self.stage = Stage::Preparing;
        self.name = row.name.clone();
        self.total = row.bytes;
        Some(source)
    }

    fn advance(&mut self, result: ResultKind) -> bool {
        let Some(row) = self.queue.rows.get_mut(self.queue.index) else {
            return false;
        };
        row.result = Some(result);
        self.queue.index += 1;
        self.data = Vec::new();
        self.sid = None;
        self.offset = 0;
        self.started_at = None;
        self.checksum.clear();
        self.ticket = Uuid::new_v4();
        self.stage = Stage::Paused;
        self.queue.index < self.queue.rows.len()
    }
}

impl Desktop {
    pub(super) fn confirm_file(&mut self, ticket: Uuid, cx: &mut Context<Self>) {
        if self
            .transfer
            .0
            .as_mut()
            .is_some_and(|j| j.approve_next(ticket))
        {
            self.next_file(cx);
        }
    }

    fn next_file(&mut self, cx: &mut Context<Self>) {
        let Some(job) = &mut self.transfer.0 else {
            return;
        };
        let Some(source) = job.take_next() else {
            self.cancel_transfer(BAD, cx);
            return;
        };
        let ticket = job.ticket;
        let delay = job
            .queue
            .last
            .map(|t| GAP.saturating_sub(t.elapsed()))
            .unwrap_or_default();
        self.notice.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            if !this
                .update(cx, |v, _| v.transfer.pending(ticket, Stage::Preparing))
                .unwrap_or(false)
            {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { source.read() })
                .await;
            let _ = this.update(cx, |v, cx| {
                if !v.transfer.pending(ticket, Stage::Preparing) {
                    return;
                }
                let Some(job) = &v.transfer.0 else { return };
                if !v.can_transfer(&job.target, cx)
                    || !v
                        .directory
                        .devices
                        .iter()
                        .any(|d| d.id == job.target && d.online == Some(true))
                {
                    v.finish_file(ResultKind::Failed("设备已离线"), cx);
                    return;
                }
                let (data, hash) = match result {
                    Ok(file) => file,
                    Err(note) => {
                        v.finish_file(ResultKind::Failed(note), cx);
                        return;
                    }
                };
                let Some(job) = &mut v.transfer.0 else { return };
                job.data = data;
                job.checksum = hash;
                if let Some(offer) = job.confirm(ticket) {
                    if !v.transfer_send(offer) {
                        v.cancel_transfer(LOST, cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn finish_file(&mut self, result: ResultKind, cx: &mut Context<Self>) {
        let Some(job) = &mut self.transfer.0 else {
            return;
        };
        let more = job.advance(result);
        if matches!(result, ResultKind::Failed(_)) {
            // A refusal or a lost target must not trigger repeated requests.
            // Keep even the last failure visible with its own retry action.
            self.notice.clear();
        } else if !more {
            self.notice = match (job.queue.rows.len(), result) {
                (1, ResultKind::Sent) => "文件已送达".into(),
                (1, ResultKind::Skipped) => "已取消发送".into(),
                _ => job.queue.summary(),
            };
            self.transfer.0 = None;
        } else {
            self.next_file(cx);
        }
        cx.notify();
    }

    pub(super) fn cancel_queue(&mut self, ticket: Uuid, all: bool, cx: &mut Context<Self>) {
        let Some(job) = &mut self.transfer.0 else {
            return;
        };
        if job.ticket != ticket || job.queue.rows.is_empty() {
            return;
        }
        if matches!(
            job.stage,
            Stage::Offering | Stage::Skipping | Stage::Stopping
        ) {
            // Until file_waiting assigns a sid, an untagged failure might
            // otherwise be mistaken for the next file's rejection.
            job.stage = if all || job.stage == Stage::Stopping {
                Stage::Stopping
            } else {
                Stage::Skipping
            };
            job.data = Vec::new();
            cx.notify();
            return;
        }
        if all {
            let note = if job.queue.index == job.queue.rows.len() {
                job.queue.summary()
            } else if job.queue.index > 0 {
                format!("{} · 已取消剩余文件", job.queue.summary())
            } else {
                "已取消发送".to_string()
            };
            self.cancel_transfer(&note, cx);
            return;
        }
        if job.stage == Stage::Paused {
            job.queue.retry = None;
            job.ticket = Uuid::new_v4();
            cx.notify();
            return;
        }
        if let Some(sid) = job.sid.take()
            && !self.transfer_send(json!({"type":"file_end","sid":sid}))
        {
            self.cancel_transfer(LOST, cx);
            return;
        }
        self.finish_file(ResultKind::Skipped, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Job, MAX_FILES, Queue, ResultKind, Stage};
    use std::{fs, path::PathBuf};
    use uuid::Uuid;

    struct Files {
        dir: PathBuf,
        paths: Vec<PathBuf>,
    }
    impl Files {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
            fs::create_dir(&dir).unwrap();
            let paths = (1..=3)
                .map(|i| {
                    let path = dir.join(format!("{i}.txt"));
                    fs::write(&path, vec![i; 2048]).unwrap();
                    path
                })
                .collect();
            Self { dir, paths }
        }
        fn review(&self) -> Job {
            let mut job = Job::new(Stage::Review, "收件电脑".into());
            job.queue = Queue::selected(self.paths.clone()).unwrap();
            job.target = "1234567890".into();
            job
        }
    }
    impl Drop for Files {
        fn drop(&mut self) {
            for path in &self.paths {
                fs::remove_file(path).unwrap();
            }
            fs::remove_dir(&self.dir).unwrap();
        }
    }

    #[test]
    fn queue_progress_counts_confirmed_bytes_without_credit_for_failed_or_skipped_rows() {
        let files = Files::new();
        let mut job = files.review();
        assert_eq!(job.queue.progress(0), (0, 6144));
        assert!(job.advance(ResultKind::Sent));
        assert_eq!(job.queue.progress(1024), (3072, 6144));
        assert!(job.advance(ResultKind::Skipped));
        assert_eq!(job.queue.progress(512), (2560, 6144));
        assert!(!job.advance(ResultKind::Failed("对方未接受文件")));
        assert_eq!(job.queue.progress(0), (2048, 6144));
    }

    #[test]
    fn removing_refreshes_approval_and_each_file_has_a_new_ticket() {
        let files = Files::new();
        let mut job = files.review();
        let original = job.ticket;
        job.remove_file(original, 1);
        job.remove_file(original, 0);
        assert_eq!(job.queue.rows.len(), 2);
        assert!(job.data.is_empty());
        let first = job.take_next().unwrap();
        let pending = job.ticket;
        assert_eq!(first.name, "1.txt");
        (job.data, job.checksum) = first.read().unwrap();
        assert!(job.confirm(original).is_none());
        assert_eq!(job.confirm(pending).unwrap()["id"], "1234567890");
        job.sid = Some(Uuid::new_v4().to_string());
        job.offset = 194;
        assert!(job.advance(ResultKind::Skipped));
        assert!(job.sid.is_none() && job.data.capacity() == 0 && job.offset == 0);
        let last = job.take_next().unwrap();
        assert_eq!(last.name, "3.txt");
        (job.data, job.checksum) = last.read().unwrap();
        assert!(job.confirm(pending).is_none());
        assert_eq!(job.confirm(job.ticket).unwrap()["id"], "1234567890");
        assert!(!job.advance(ResultKind::Sent));
        assert_eq!(job.queue.summary(), "已送达 1 个文件 · 1 个已取消");
    }

    #[test]
    fn changed_inputs_are_rejected_and_failure_pauses_the_remaining_offers() {
        let files = Files::new();
        assert!(Queue::selected(vec![]).is_err());
        assert!(Queue::selected(vec![files.paths[0].clone(); MAX_FILES + 1]).is_err());
        let mut job = files.review();
        fs::write(&files.paths[0], b"changed").unwrap();
        assert!(job.take_next().unwrap().read().is_err());
        assert!(job.advance(ResultKind::Failed("文件已变化")));
        assert!(job.stage == Stage::Paused && job.confirm(job.ticket).is_none());
        assert_eq!(job.queue.summary(), "已送达 0 个文件 · 1 个失败");
        assert_eq!(job.queue.index, 1);
        assert!(job.queue.rows[1].source.is_some() && job.queue.rows[2].source.is_some());
    }

    #[test]
    fn retry_needs_fresh_review_and_preserves_target_and_other_files() {
        let files = Files::new();
        let mut job = files.review();
        drop(job.take_next().unwrap());
        assert!(job.advance(ResultKind::Failed("对方未接受文件")));
        let paused = job.ticket;
        assert!(
            job.select_retry(Queue::selected(files.paths.clone()).unwrap())
                .is_err()
        );
        assert!(
            job.select_retry(Queue::selected(vec![files.paths[1].clone()]).unwrap())
                .is_err()
        );
        assert!(job.queue.retry.is_none());
        fs::write(&files.paths[0], b"new").unwrap();
        job.select_retry(Queue::selected(vec![files.paths[0].clone()]).unwrap())
            .unwrap();
        assert!(job.queue.retry.as_ref().is_some_and(|row| row.bytes == 3));
        assert!(!job.approve_next(paused));
        assert_eq!(job.queue.index, 1);
        assert!(job.stage == Stage::Paused && job.confirm(job.ticket).is_none());
        assert!(job.approve_next(job.ticket));
        assert_eq!(job.queue.index, 0);
        assert_eq!(job.take_next().unwrap().read().unwrap().0, b"new");
        assert_eq!(job.confirm(job.ticket).unwrap()["id"], "1234567890");
        assert!(job.advance(ResultKind::Sent));
        assert_eq!(job.queue.summary(), "已送达 1 个文件");
        assert_eq!(job.take_next().unwrap().name, "2.txt");
    }
}
