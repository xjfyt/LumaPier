//! Allow a short train of small, ordered relay frames to catch up. This
//! only selects a queue limit. The real decoder always validates the unit.
use super::{Duration, Instant, VIDEO_QUEUE, is_avc};

pub(super) const CAPACITY: usize = 10;
const MAX_BYTES: usize = 256 * 1024;
const TRAIN: Duration = Duration::from_millis(16);
const CATCH_UP: Duration = Duration::from_millis(100);
const MIN_PAUSE: Duration = Duration::from_millis(125);
const MAX_PAUSE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Burst {
    sampled: u32,
    last: Option<(Instant, u32, u32)>,
    run: Option<Run>,
}

struct Run {
    start: Instant,
    sizes: [usize; CAPACITY],
    extended: bool,
}

impl Burst {
    // The per-second feedback counter is cleared independently of ingress.
    pub(super) fn sample(&mut self, count: u32) {
        self.sampled = self.sampled.wrapping_add(count);
    }

    pub(super) fn allow(
        &mut self,
        now: Instant,
        packet: &[u8],
        queued: usize,
        decode_us: u32,
        decoded: u32,
    ) -> bool {
        if !is_avc(packet) || packet.len() <= 53 || packet[44] != 0 {
            *self = Self::default();
            return false;
        }
        let decoded = decoded.wrapping_add(self.sampled);
        let seq = u32::from_be_bytes(packet[40..44].try_into().unwrap());
        let Some((at, previous, count)) = self.last.replace((now, seq, decoded)) else {
            return false;
        };
        if previous == 0 || previous.checked_add(1) != Some(seq) {
            self.run = None;
            return false;
        }
        let pause = now.saturating_duration_since(at);
        if queued == 0 && (MIN_PAUSE..=MAX_PAUSE).contains(&pause) {
            // An empty receive queue alone could just mean that the GPU
            // has hung with its first picture. Require actual progress.
            self.run = (count != decoded && (1..=16_000).contains(&decode_us)).then_some(Run {
                start: now,
                sizes: [0; CAPACITY],
                extended: false,
            });
        }
        let Some(run) = &mut self.run else {
            return false;
        };
        let deadline = if run.extended { CATCH_UP } else { TRAIN };
        // The train started empty. Only this route can enqueue and the
        // decoder drains FIFO, so the newest queued lengths bound the
        // bytes still waiting even if the decoder advances during admission.
        if queued >= CAPACITY
            || packet.len() + run.sizes[..queued].iter().sum::<usize>() > MAX_BYTES
            || now.saturating_duration_since(run.start) > deadline
            || (run.extended && queued < VIDEO_QUEUE)
        {
            self.run = None;
            return false;
        }
        run.sizes.copy_within(..queued, 1);
        run.sizes[0] = packet.len();
        run.extended |= queued >= VIDEO_QUEUE;
        run.extended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(seq: u32) -> Vec<u8> {
        let mut packet = vec![0; 20_000];
        packet[36..40].copy_from_slice(b"LPH1");
        packet[40..44].copy_from_slice(&seq.to_be_bytes());
        packet
    }

    fn run(pause_ms: u64, decode_us: u32, decoded: u32, queued: usize) -> (Burst, Instant) {
        let t = Instant::now();
        let mut state = Burst::default();
        assert!(!state.allow(t, &p(100), 0, 0, 7));
        state.sample(7);
        let arrival = t + Duration::from_millis(pause_ms);
        assert!(!state.allow(arrival, &p(101), queued, decode_us, decoded));
        for offset in 1..4 {
            assert!(!state.allow(arrival, &p(101 + offset), offset as usize, 9000, 1));
        }
        (state, arrival)
    }

    #[test]
    fn short_train_requires_a_fast_active_decoder_and_an_empty_queue_after_a_pause() {
        for (pause, us, progress, waiting) in [
            (33, 9000, 1, 0),
            (1001, 9000, 1, 0),
            (250, 0, 1, 0),
            (250, 16_001, 1, 0),
            (250, 9000, 0, 0),
            (250, 9000, 1, 1),
        ] {
            let (mut state, at) = run(pause, us, progress, waiting);
            assert!(!state.allow(at, &p(105), 4, 9000, 1));
        }
        let (mut state, at) = run(250, 10_000, 1, 0);
        for n in 0..6 {
            assert!(state.allow(
                at + Duration::from_millis(n),
                &p(105 + n as u32),
                4 + n as usize,
                9000,
                1
            ));
        }
        assert!(!state.allow(at + Duration::from_millis(65), &p(111), 3, 9000, 7));
        assert!(!state.allow(at + Duration::from_millis(66), &p(112), 4, 9000, 7));
    }

    #[test]
    fn only_dequeued_pictures_release_their_byte_budget() {
        let (mut state, at) = run(250, 9000, 1, 0);
        let mut large = p(105);
        large.resize(MAX_BYTES - 80_000, 0);
        assert!(state.allow(at, &large, 4, 9000, 1));
        // One old 20 kB picture has left the queue. The large one remains.
        let at = at + Duration::from_millis(80);
        assert!(state.allow(at, &p(106), 4, 9000, 2));
        let mut over = p(107);
        over.push(0);
        assert!(!state.allow(at, &over, 4, 9000, 3));
        assert!(!state.allow(at, &p(108), 4, 9000, 4));
    }

    #[test]
    fn sequence_age_bytes_and_independent_pictures_close_the_window() {
        let make = || run(250, 9000, 1, 0);
        let (mut delayed, at) = make();
        assert!(!delayed.allow(at + Duration::from_millis(17), &p(105), 4, 9000, 1));
        let (mut stale, at) = make();
        assert!(stale.allow(at, &p(105), 4, 9000, 1));
        assert!(!stale.allow(at + Duration::from_millis(101), &p(106), 4, 9000, 1));
        let mut key = p(105);
        key[44] = 1;
        let mut big = p(105);
        big.resize(MAX_BYTES - 79_999, 0);
        for bad in [p(103), p(106), key, big, p(105)[..53].to_vec(), vec![0; 88]] {
            let (mut state, at) = make();
            assert!(!state.allow(at, &bad, 4, 9000, 1));
            assert!(!state.allow(at, &p(106), 4, 9000, 1));
        }
    }
}
