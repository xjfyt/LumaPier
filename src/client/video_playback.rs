use std::{
    collections::VecDeque,
    sync::{Mutex, RwLock},
    time::{Duration, Instant},
};

// While a broken prediction chain is recovering, allow time for a new key frame
// to arrive before retrying. A silent stream never generates requests on its own.
const REFRESH_RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Enqueue {
    Queued(u64),
    WaitingForKeyFrame,
    RequestRefresh,
}

struct State<T> {
    frames: VecDeque<T>,
    generation: u64,
    waiting_since: Option<Instant>,
}

impl<T> State<T> {
    fn invalidate(&mut self, now: Instant) {
        self.frames.clear();
        self.generation = self.generation.wrapping_add(1);
        self.waiting_since = Some(now);
    }
}

/// Keep key and delta packets in one bounded FIFO. Only notifications travel
/// through the decoder's control channel, in order with resets and recording.
pub(crate) struct VideoQueue<T> {
    state: Mutex<State<T>>,
    capacity: usize,
}

impl<T> VideoQueue<T> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            state: Mutex::new(State {
                frames: VecDeque::with_capacity(capacity),
                generation: 0,
                waiting_since: None,
            }),
            capacity,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.state.lock().unwrap().frames.len()
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(crate) fn invalidate(&self) {
        self.state.lock().unwrap().invalidate(Instant::now());
    }

    pub(crate) fn push(&self, frame: T, now: Instant, has_key: impl FnOnce(&T) -> bool) -> Enqueue {
        let mut state = self.state.lock().unwrap();
        let full = state.frames.len() == self.capacity;
        if full {
            // Evicting only the head could leave every queued delta undecodable.
            state.invalidate(now);
        }
        if let Some(since) = state.waiting_since {
            if !has_key(&frame) {
                if full || now.saturating_duration_since(since) >= REFRESH_RETRY {
                    state.waiting_since = Some(now);
                    return Enqueue::RequestRefresh;
                }
                return Enqueue::WaitingForKeyFrame;
            }
            state.waiting_since = None;
        }
        state.frames.push_back(frame);
        Enqueue::Queued(state.generation)
    }

    pub(crate) fn pop(&self, generation: u64) -> Option<T> {
        let mut state = self.state.lock().unwrap();
        // An outstanding notification from before a refresh must not consume
        // a new key frame ahead of an intervening decoder reset.
        if generation != state.generation {
            return None;
        }
        state.frames.pop_front()
    }

    pub(crate) fn is_current(&self, generation: u64) -> bool {
        self.state.lock().unwrap().generation == generation
    }
}

/// Measure decoder and renderer throughput, excluding decoder startup costs.
#[derive(Default)]
pub(crate) struct DecodeRate {
    warmup: usize,
    count: usize,
    elapsed: Duration,
}

impl DecodeRate {
    pub(crate) fn reset(&mut self, fps: &RwLock<Option<usize>>) {
        *self = Self::default();
        *fps.write().unwrap() = None;
    }

    pub(crate) fn observe(&mut self, elapsed: Duration, fps: &RwLock<Option<usize>>) {
        if self.warmup < 3 {
            self.warmup += 1;
            return;
        }
        self.count += 1;
        self.elapsed += elapsed;
        let micros = self.elapsed.as_micros();
        if self.count % 10 == 0 && micros > 0 {
            let rate = self.count as u128 * 1_000_000 / micros;
            *fps.write().unwrap() = Some(rate.max(1) as usize);
        }
        if self.count >= 30 {
            self.count = 0;
            self.elapsed = Duration::ZERO;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Enqueue::*, *};

    fn queue_frame(queue: &VideoQueue<u16>, value: u16, key: bool) -> u64 {
        let Queued(generation) = queue.push(value, Instant::now(), |_| key) else {
            panic!("expected frame {value} to be queued");
        };
        generation
    }

    #[test]
    fn ordinary_playback_preserves_interleaved_keys_and_deltas() {
        let queue = VideoQueue::new(4);
        let tickets: Vec<_> = (0..4).map(|i| queue_frame(&queue, i, i % 2 == 0)).collect();
        assert_eq!(queue.len(), queue.capacity());
        for (expected, ticket) in (0..4).zip(tickets) {
            assert_eq!(queue.pop(ticket), Some(expected));
        }
    }

    #[test]
    fn a_refresh_rejects_stale_keys_and_in_flight_results() {
        let queue = VideoQueue::new(2);
        let decoding = queue_frame(&queue, 1, true);
        assert_eq!(queue.pop(decoding), Some(1));
        let pending = queue_frame(&queue, 2, true);
        queue.invalidate();
        assert!(!queue.is_current(decoding));
        assert_eq!(queue.push(3, Instant::now(), |_| false), WaitingForKeyFrame);
        let current = queue_frame(&queue, 4, true);
        assert_eq!(queue.pop(pending), None);
        assert_eq!(queue.pop(current), Some(4));
    }

    #[test]
    fn overflow_requests_one_refresh_per_retry_window_and_recovers_in_order() {
        let queue = VideoQueue::new(120);
        let now = Instant::now();
        for i in 0..120 {
            queue_frame(&queue, i, i == 0);
        }
        let requests = (0..1000)
            .filter(|i| queue.push(*i, now, |_| false) == RequestRefresh)
            .count();
        assert_eq!(requests, 1);
        assert_eq!(queue.len(), 0);
        assert_eq!(
            queue.push(1, now + REFRESH_RETRY, |_| false),
            RequestRefresh
        );
        let key = queue_frame(&queue, 2, true);
        let delta = queue_frame(&queue, 3, false);
        assert_eq!(queue.pop(key), Some(2));
        assert_eq!(queue.pop(delta), Some(3));
    }

    #[test]
    fn a_key_at_capacity_recovers_without_a_remote_refresh() {
        let queue = VideoQueue::new(1);
        let stale = queue_frame(&queue, 1, true);
        let next = queue_frame(&queue, 2, true);
        assert_eq!(queue.pop(stale), None);
        assert_eq!(queue.pop(next), Some(2));
    }

    #[test]
    fn reset_withdraws_the_previous_rate_until_the_new_decoder_is_warm() {
        let fps = RwLock::new(None);
        let mut rate = DecodeRate::default();
        for _ in 0..13 {
            rate.observe(Duration::from_millis(50), &fps);
        }
        assert_eq!(*fps.read().unwrap(), Some(20));
        rate.reset(&fps);
        for _ in 0..3 {
            rate.observe(Duration::from_secs(1), &fps);
        }
        assert_eq!(*fps.read().unwrap(), None);
        for _ in 0..10 {
            rate.observe(Duration::from_micros(16_667), &fps);
        }
        assert_eq!(*fps.read().unwrap(), Some(59));
    }
}
