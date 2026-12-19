use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Condvar, Mutex, OnceLock, RwLock},
    time::{Duration, Instant},
};

// Monitor 0 and camera 0 can stream at once. Each capture loop owns one
// independent wait, and each connection subscribes to just one of those sources.
type StreamsByDisplay = HashMap<usize, Vec<Arc<FrameReceipts>>>;

fn streams() -> &'static RwLock<StreamsByDisplay> {
    static STREAMS: OnceLock<RwLock<StreamsByDisplay>> = OnceLock::new();
    STREAMS.get_or_init(Default::default)
}

#[inline]
pub fn notify_video_frame_fetched(display_idx: usize, conn_id: i32, frame_tm: Option<Instant>) {
    if let Some(group) = streams().read().unwrap().get(&display_idx) {
        for receipts in group {
            receipts.fetched(conn_id, frame_tm);
        }
    }
}

#[inline]
pub fn notify_video_frame_fetched_by_conn_id(conn_id: i32, frame_tm: Option<Instant>) {
    // Neither Web VideoReceived nor a disconnect carries a display index.
    for receipts in streams().read().unwrap().values().flatten() {
        receipts.fetched(conn_id, frame_tm);
    }
}

struct PendingFrame {
    sent_at: Instant,
    remaining: HashSet<i32>,
}

#[derive(Default)]
struct FrameReceipts {
    pending: Mutex<Option<PendingFrame>>,
    ready: Condvar,
}

impl FrameReceipts {
    fn fetched(&self, conn_id: i32, frame_tm: Option<Instant>) {
        let mut pending = self.pending.lock().unwrap();
        let Some(frame) = pending.as_mut() else {
            return;
        };
        // Native notifications carry the enqueue time. A late dequeue after a
        // timeout must not release the next frame. Disconnects have no timestamp.
        if frame_tm.is_some_and(|tm| tm < frame.sent_at) || !frame.remaining.remove(&conn_id) {
            return;
        }
        if frame.remaining.is_empty() {
            *pending = None;
            self.ready.notify_one();
        }
    }
}

pub(crate) struct VideoFrameController {
    pub(crate) display_idx: usize,
    receipts: Arc<FrameReceipts>,
}

impl VideoFrameController {
    pub(crate) fn new(display_idx: usize) -> Self {
        let receipts = Arc::new(FrameReceipts::default());
        streams()
            .write()
            .unwrap()
            .entry(display_idx)
            .or_default()
            .push(Arc::clone(&receipts));
        Self {
            display_idx,
            receipts,
        }
    }

    pub(crate) fn send(&self, enqueue: impl FnOnce() -> HashSet<i32>) -> bool {
        // Only cover the synchronous channel enqueue. A fast consumer can
        // dequeue before enqueue() returns the complete set of recipients.
        let mut pending = self.receipts.pending.lock().unwrap();
        let sent_at = Instant::now();
        let remaining = enqueue();
        let sent = !remaining.is_empty();
        *pending = sent.then_some(PendingFrame { sent_at, remaining });
        sent
    }

    pub(crate) fn wait(&self, timeout: Duration) -> bool {
        // Only the dedicated capture thread waits. No registry lock is held.
        let (pending, _) = self
            .receipts
            .ready
            .wait_timeout_while(self.receipts.pending.lock().unwrap(), timeout, |p| {
                p.is_some()
            })
            .unwrap();
        pending.is_none()
    }

    pub(crate) fn wait_for_frame<E>(
        &self,
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<(), E> {
        const TIMEOUT: Duration = Duration::from_secs(3);
        const CHECK_INTERVAL: Duration = Duration::from_millis(300);
        let start = Instant::now();
        loop {
            check()?;
            let remaining = TIMEOUT.saturating_sub(start.elapsed());
            if self.wait(remaining.min(CHECK_INTERVAL)) {
                return Ok(());
            }
            if start.elapsed() >= TIMEOUT {
                *self.receipts.pending.lock().unwrap() = None;
                return Ok(());
            }
        }
    }
}

impl Drop for VideoFrameController {
    fn drop(&mut self) {
        let mut streams = streams().write().unwrap();
        if let Some(group) = streams.get_mut(&self.display_idx) {
            group.retain(|receipts| !Arc::ptr_eq(receipts, &self.receipts));
            if group.is_empty() {
                streams.remove(&self.display_idx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread};

    #[test]
    fn only_current_recipients_can_release_a_frame() {
        let display = usize::MAX;
        let controller = VideoFrameController::new(display);
        let stale = Instant::now() - Duration::from_millis(1);
        assert!(controller.send(|| HashSet::from([1, 2])));
        notify_video_frame_fetched(display, 2, Some(stale));
        notify_video_frame_fetched(display, 3, Some(Instant::now()));
        notify_video_frame_fetched(display, 1, Some(Instant::now()));
        notify_video_frame_fetched(display, 1, None);
        assert!(!controller.wait(Duration::ZERO));
        assert_eq!(controller.wait_for_frame(|| Err("SWITCH")), Err("SWITCH"));
        notify_video_frame_fetched_by_conn_id(2, None);
        assert!(controller.wait(Duration::ZERO));

        notify_video_frame_fetched_by_conn_id(2, Some(Instant::now()));
        controller.send(|| HashSet::from([2]));
        assert!(!controller.wait(Duration::ZERO));
        notify_video_frame_fetched_by_conn_id(2, Some(Instant::now()));
        assert!(controller.wait(Duration::ZERO));
        assert!(!controller.send(HashSet::new));
        assert!(controller.wait(Duration::ZERO));
    }

    #[test]
    fn camera_and_monitor_at_the_same_index_have_independent_waits() {
        let display = usize::MAX - 1;
        let monitor = VideoFrameController::new(display);
        let camera = VideoFrameController::new(display);
        monitor.send(|| HashSet::from([11]));
        camera.send(|| HashSet::from([12]));
        notify_video_frame_fetched(display, 12, Some(Instant::now()));
        assert!(camera.wait(Duration::ZERO));
        assert!(!monitor.wait(Duration::ZERO));
        drop(camera);
        notify_video_frame_fetched_by_conn_id(11, None);
        assert!(monitor.wait(Duration::ZERO));
        drop(monitor);
        assert!(!streams().read().unwrap().contains_key(&display));
    }

    #[test]
    fn dequeue_during_enqueue_releases_the_capture_thread() {
        let display = usize::MAX - 2;
        let controller = VideoFrameController::new(display);
        let (tx, rx) = mpsc::sync_channel(0);
        let consumer = thread::spawn(move || {
            let queued_at = rx.recv().unwrap();
            notify_video_frame_fetched(display, 21, Some(queued_at));
        });
        controller.send(|| {
            tx.send(Instant::now()).unwrap();
            HashSet::from([21])
        });
        assert!(controller.wait(Duration::from_secs(2)));
        consumer.join().unwrap();
    }
}
