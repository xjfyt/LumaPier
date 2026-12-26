//! One outstanding refresh per stream. Ordered video queued before a gap
//! can still contain old IDRs: only a marked replacement clears the wait.
use super::{Arc, Duration, Instant, Ordering};
use std::sync::atomic::AtomicU8;

const HEALTHY: u8 = 0;
const MISSING: u8 = 1;
const WAITING: u8 = 2;
const DECODING: u8 = 3;
const DISABLED: u8 = 4;
const DRAINING: u8 = 5;

const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RELAY_WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Default)]
pub(super) struct Chain(Arc<AtomicU8>);

impl Chain {
    pub(super) fn draining(&self) -> bool {
        self.0.load(Ordering::Acquire) == DRAINING
    }

    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc"), test))]
    pub(super) fn gap(&self) {
        // Ignore another dependent picture from the same broken prefix.
        let _ = self
            .0
            .compare_exchange(HEALTHY, MISSING, Ordering::AcqRel, Ordering::Acquire);
    }

    pub(super) fn repaired(&self) {
        let _ = self
            .0
            .compare_exchange(DECODING, HEALTHY, Ordering::AcqRel, Ordering::Acquire);
    }
}

#[derive(Default)]
pub(super) struct Recovery {
    pub(super) chain: Chain,
    last: Option<Instant>,
    // Queue drain and IDR decode share a deadline. Rate limiting still
    // counts from the actual refresh request.
    stalled: Option<Instant>,
    relay_grace: Duration,
}

pub(super) enum Action {
    Request,
    Stop,
}

impl Recovery {
    fn cooling(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_secs(1))
    }

    // Remote viewer requests and local send queue overruns share a limit.
    pub(super) fn request_from_viewer(&mut self, now: Instant) -> bool {
        if self.cooling(now) || self.chain.0.load(Ordering::Acquire) != HEALTHY {
            return false;
        }
        self.last = Some(now);
        self.chain.0.store(WAITING, Ordering::Release);
        true
    }

    // An IDR sent while the decoder is stuck can fill the queue a second
    // time before that decoder even consumes its first queued picture.
    pub(super) fn decoder_overflow(&mut self, now: Instant, jpeg: bool) {
        match self.chain.0.load(Ordering::Acquire) {
            HEALTHY | MISSING if !self.cooling(now) => {
                self.stalled = Some(now);
                self.relay_grace = Duration::ZERO;
                self.chain.0.store(DRAINING, Ordering::Release);
            }
            // JPEGs can still displace the already obsolete prefix. Once
            // the replacement enters the queue, any further loss is fatal.
            DRAINING | WAITING if jpeg => {}
            _ => self.chain.0.store(DISABLED, Ordering::Release),
        }
    }

    pub(super) fn overflow(&self) {
        // If a replacement itself overflows, recovery did not catch up.
        if self
            .chain
            .0
            .compare_exchange(HEALTHY, MISSING, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            self.chain.0.store(DISABLED, Ordering::Release);
        }
    }

    // None skips a dependent packet. A marked IDR must pass the normal
    // decoder checks before the viewer considers the stream recovered.
    pub(super) fn admit(&self, packet: &[u8]) -> Option<bool> {
        let state = self.chain.0.load(Ordering::Acquire);
        if packet.get(36..40) != Some(b"LPH1") || !matches!(state, DRAINING | WAITING) {
            return Some(false);
        }
        match packet.get(44) {
            Some(1) if state == WAITING => {
                self.chain.0.store(DECODING, Ordering::Release);
                Some(true)
            }
            Some(0 | 1) if packet.len() > 53 => None,
            _ => Some(false), // Invalid data must still fail decoding.
        }
    }

    // A delayed relay may still be delivering pictures sent before the
    // refresh. Allow up to two estimated round trips, bounded both by the
    // last progress + TIMEOUT and a hard limit from the single request.
    // Neither a silent stream nor a local decoder stall earns extra time.
    pub(super) fn relay_progress(&mut self, now: Instant, delay: Duration) {
        if self.stalled.is_some() || self.chain.0.load(Ordering::Acquire) != WAITING {
            return;
        }
        let Some(sent) = self.last else { return };
        let age = now.saturating_duration_since(sent);
        if age < TIMEOUT + self.relay_grace {
            let extra = delay
                .saturating_mul(2)
                .min(MAX_RELAY_WAIT)
                .saturating_sub(TIMEOUT);
            self.relay_grace = self.relay_grace.max(age.min(extra));
        }
    }

    pub(super) fn poll(&mut self, now: Instant) -> Option<Action> {
        self.poll_decoder(now, false)
    }

    pub(super) fn poll_decoder(&mut self, now: Instant, full: bool) -> Option<Action> {
        let state = self.chain.0.load(Ordering::Acquire);
        match state {
            DRAINING | WAITING | DECODING
                if self.stalled.or(self.last).is_some_and(|at| {
                    now.saturating_duration_since(at) >= TIMEOUT + self.relay_grace
                }) =>
            {
                Some(Action::Stop)
            }
            DRAINING if full => None,
            MISSING | DRAINING if !self.cooling(now) => {
                if state == MISSING {
                    self.stalled = None;
                }
                self.relay_grace = Duration::ZERO;
                self.last = Some(now);
                self.chain.0.store(WAITING, Ordering::Release);
                Some(Action::Request)
            }
            MISSING | DISABLED => Some(Action::Stop),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_for_the_requested_idr_and_disables_repeated_failure() {
        let mut r = Recovery::default();
        let start = Instant::now();
        r.chain.gap();
        assert!(matches!(r.poll(start), Some(Action::Request)));
        r.chain.gap(); // Already queued frames from the damaged prefix.
        r.chain.repaired(); // An older IDR still in the queue.
        let mut packet = [0u8; 55];
        packet[36..40].copy_from_slice(b"LPH1");
        assert_eq!(r.admit(&packet), None);
        assert_eq!(r.admit(b"still"), Some(false));
        assert!(r.poll(start).is_none());
        packet[44] = 1;
        assert_eq!(r.admit(&packet), Some(true));
        r.chain.repaired();
        packet[44] = 0;
        assert_eq!(r.admit(&packet), Some(false));
        r.chain.gap();
        assert!(matches!(
            r.poll(start + Duration::from_millis(500)),
            Some(Action::Stop)
        ));
    }

    #[test]
    fn a_blocked_decoder_gets_one_refresh_after_making_progress() {
        let mut r = Recovery::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut picture = [0u8; 55];
        picture[36..40].copy_from_slice(b"LPH1");
        r.decoder_overflow(start, false);
        assert!(r.chain.draining());
        assert_eq!(r.admit(&picture), None);
        picture[44] = 1;
        assert_eq!(r.admit(&picture), None);
        assert_eq!(r.admit(b"jpeg"), Some(false));
        r.decoder_overflow(at(120), true);
        assert!(r.poll_decoder(at(350), true).is_none());
        assert!(matches!(
            r.poll_decoder(at(400), false),
            Some(Action::Request)
        ));
        assert!(!r.chain.draining());
        r.decoder_overflow(at(410), true);
        assert!(r.poll_decoder(at(450), true).is_none());
        assert_eq!(r.admit(&picture), Some(true));
        r.chain.repaired();
        r.decoder_overflow(at(1100), false); // 700 ms since actual request
        assert!(matches!(r.poll_decoder(at(1100), true), Some(Action::Stop)));
    }

    #[test]
    fn recovery_timeout_covers_queue_drain_and_replacement_decode() {
        for stuck in [false, true] {
            let mut r = Recovery::default();
            let start = Instant::now();
            let at = |ms| start + Duration::from_millis(ms);
            r.decoder_overflow(start, false);
            r.decoder_overflow(at(200), true);
            if !stuck {
                assert!(matches!(
                    r.poll_decoder(at(450), false),
                    Some(Action::Request)
                ));
                let mut key = [0u8; 55];
                key[36..40].copy_from_slice(b"LPH1");
                key[44] = 1;
                assert_eq!(r.admit(&key), Some(true));
            }
            assert!(r.poll_decoder(at(1999), stuck).is_none());
            assert!(matches!(
                r.poll_decoder(at(2000), stuck),
                Some(Action::Stop)
            ));
        }
    }

    #[test]
    fn a_slow_relay_can_drain_its_prefix_without_carrying_grace_to_the_next_gap() {
        let mut r = Recovery::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        r.chain.gap();
        assert!(matches!(r.poll(start), Some(Action::Request)));
        for step in 1..=47 {
            let now = at(step * 100);
            r.relay_progress(now, Duration::from_millis(3529));
            assert!(r.poll(now).is_none());
        }
        let mut key = [0u8; 55];
        key[36..40].copy_from_slice(b"LPH1");
        key[44] = 1;
        assert_eq!(r.admit(&key), Some(true));
        assert!(r.poll(at(4800)).is_none());
        r.chain.repaired();
        r.chain.gap();
        assert!(matches!(r.poll(at(5000)), Some(Action::Request)));
        r.relay_progress(at(6500), Duration::from_millis(25));
        assert!(matches!(r.poll(at(7000)), Some(Action::Stop)));
    }

    #[test]
    fn relay_grace_is_bounded_and_never_revives_a_silent_stream() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let delay = Duration::from_secs(10);
        for (progress, stop) in [(0, 2000), (1, 3000), (7, 8000)] {
            let mut r = Recovery::default();
            r.chain.gap();
            assert!(matches!(r.poll(start), Some(Action::Request)));
            for i in 1..=progress {
                r.relay_progress(at(i * 1000), delay);
            }
            assert!(r.poll(at(stop - 1)).is_none());
            r.relay_progress(at(stop), delay);
            assert!(matches!(r.poll(at(stop)), Some(Action::Stop)));
        }
        let mut r = Recovery::default();
        r.decoder_overflow(start, false);
        assert!(matches!(
            r.poll_decoder(at(500), false),
            Some(Action::Request)
        ));
        r.relay_progress(at(1800), delay);
        assert!(matches!(r.poll(at(2000)), Some(Action::Stop)));
    }

    #[test]
    fn timeout_includes_pending_decode_and_a_lost_replacement_stops() {
        let mut r = Recovery::default();
        let start = Instant::now();
        r.overflow();
        assert!(matches!(r.poll(start), Some(Action::Request)));
        assert!(r.poll(start + Duration::from_millis(1999)).is_none());
        let mut key = [0u8; 55];
        key[36..40].copy_from_slice(b"LPH1");
        key[44] = 1;
        assert_eq!(r.admit(&key), Some(true));
        assert!(matches!(
            r.poll(start + Duration::from_secs(2)),
            Some(Action::Stop)
        ));
        r.overflow();
        r.chain.repaired();
        assert!(matches!(r.poll(start), Some(Action::Stop)));
    }
}
