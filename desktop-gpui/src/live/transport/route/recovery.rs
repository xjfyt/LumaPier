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
// Only the viewing decoder can attest to a valid P since its last key.
// Sender queue loss and a key immediately followed by a gap use MISSING.
const MISSING_AFTER_P: u8 = 6;

const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RELAY_WAIT: Duration = Duration::from_secs(8);
const REQUEST_INTERVAL: Duration = Duration::from_secs(1);
const DEFER_INTERVAL: Duration = Duration::from_secs(5);
const MIN_RECOVERED: Duration = Duration::from_millis(500);

#[derive(Clone, Default)]
pub(super) struct Chain(Arc<AtomicU8>);

impl Chain {
    #[cfg(windows)]
    pub(super) fn healthy(&self) -> bool {
        self.0.load(Ordering::Acquire) == HEALTHY
    }

    pub(super) fn draining(&self) -> bool {
        self.0.load(Ordering::Acquire) == DRAINING
    }

    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc"), test))]
    pub(super) fn gap(&self, decoded_p: bool) {
        // Ignore another dependent picture from the same broken prefix.
        let missing = if decoded_p { MISSING_AFTER_P } else { MISSING };
        let _ = self
            .0
            .compare_exchange(HEALTHY, missing, Ordering::AcqRel, Ordering::Acquire);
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
    // Use receipt of the replacement as a conservative cooldown anchor.
    // Local pressure and a subsequent reference gap share one retry.
    replacement: Option<Instant>,
    deferred: Option<Instant>,
}

pub(super) enum Action {
    Request,
    Stop,
}

impl Recovery {
    fn cooling(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) < REQUEST_INTERVAL)
    }

    // Remote viewer requests and local send queue overruns share a limit.
    pub(super) fn request_from_viewer(&mut self, now: Instant) -> bool {
        if self.cooling(now) || self.chain.0.load(Ordering::Acquire) != HEALTHY {
            return false;
        }
        self.last = Some(now);
        self.replacement = None;
        self.chain.0.store(WAITING, Ordering::Release);
        true
    }

    fn may_defer(&self, now: Instant, state: u8) -> bool {
        self.replacement.is_some_and(|at| {
            state == HEALTHY
                || (state == MISSING_AFTER_P && now.saturating_duration_since(at) >= MIN_RECOVERED)
        }) && self
            .deferred
            .is_none_or(|at| now.saturating_duration_since(at) >= DEFER_INTERVAL)
    }

    fn drain(&mut self, now: Instant, defer: bool) {
        if defer {
            self.deferred = Some(now);
        } else {
            self.replacement = None;
        }
        self.stalled = Some(now);
        self.relay_grace = Duration::ZERO;
        self.chain.0.store(DRAINING, Ordering::Release);
    }

    // An IDR sent while the decoder is stuck can fill the queue a second
    // time before that decoder even consumes its first queued picture.
    pub(super) fn decoder_overflow(&mut self, now: Instant, jpeg: bool) {
        let state = self.chain.0.load(Ordering::Acquire);
        match state {
            HEALTHY | MISSING | MISSING_AFTER_P if !self.cooling(now) => self.drain(now, false),
            // A worker can signal the gap just before this overflow.
            _ if !jpeg && self.may_defer(now, state) => self.drain(now, true),
            // JPEGs can still displace the already obsolete prefix.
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

    pub(super) fn retry_at(&self) -> Option<Instant> {
        let received = self.replacement?;
        self.chain.draining().then_some(received + REQUEST_INTERVAL)
    }

    pub(super) fn poll_decoder(&mut self, now: Instant, full: bool) -> Option<Action> {
        let state = self.chain.0.load(Ordering::Acquire);
        // Called after every admission. A fast decoder can finish the key
        // before this poll. Either state means that it has arrived.
        if self.last.is_some() && matches!(state, DECODING | HEALTHY) {
            self.replacement.get_or_insert(now);
        }
        match state {
            DRAINING | WAITING | DECODING
                if self.stalled.or(self.last).is_some_and(|at| {
                    now.saturating_duration_since(at) >= TIMEOUT + self.relay_grace
                }) =>
            {
                Some(Action::Stop)
            }
            // The server and host each coalesce refreshes at receipt time.
            // Count a delayed retry from the key, not from our previous
            // send. Both waiting for space and this delay consume TIMEOUT.
            DRAINING if full || self.retry_at().is_some_and(|at| now < at) => None,
            MISSING | MISSING_AFTER_P | DRAINING if !self.cooling(now) => {
                if state != DRAINING {
                    self.stalled = None;
                }
                self.relay_grace = Duration::ZERO;
                self.replacement = None;
                self.last = Some(now);
                self.chain.0.store(WAITING, Ordering::Release);
                Some(Action::Request)
            }
            MISSING_AFTER_P if self.may_defer(now, state) => {
                self.drain(now, true);
                None
            }
            MISSING | MISSING_AFTER_P | DISABLED => Some(Action::Stop),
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
        r.chain.gap(false);
        assert!(matches!(r.poll(start), Some(Action::Request)));
        r.chain.gap(false); // Already queued frames from the damaged prefix.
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
        r.chain.gap(false);
        assert!(matches!(
            r.poll(start + Duration::from_millis(500)),
            Some(Action::Stop)
        ));
    }

    #[test]
    fn a_late_viewer_gap_shares_the_queue_retry_and_rejects_the_old_prefix() {
        let start = Instant::now();
        let at = |us| start + Duration::from_micros(us);
        let mut r = Recovery::default();
        let mut key = [0u8; 55];
        key[36..40].copy_from_slice(b"LPH1");
        key[44] = 1;
        let mut p = key;
        p[44] = 0;
        r.chain.gap(false);
        assert!(matches!(
            r.poll_decoder(start, false),
            Some(Action::Request)
        ));
        assert_eq!(r.admit(&key), Some(true));
        assert!(r.poll_decoder(at(54_478), false).is_none());
        r.chain.repaired();
        assert_eq!(r.admit(&p), Some(false));
        // After 15 decoded P pictures a second ordering gap occurred
        // 912 ms after the first request. No local enqueue had failed.
        r.chain.gap(true);
        assert!(r.poll_decoder(at(912_496), false).is_none());
        let due = at(1_054_478);
        for t in [920_000, 980_000, 1_000_000, 1_054_477] {
            r.chain.gap(true);
            assert_eq!(r.admit(&p), None);
            assert_eq!(r.admit(&key), None);
            assert_eq!(r.admit(b"jpeg"), Some(false));
            assert!(r.poll_decoder(at(t), false).is_none());
            assert_eq!(r.retry_at(), Some(due));
        }
        assert!(matches!(r.poll_decoder(due, false), Some(Action::Request)));
        assert!(r.retry_at().is_none());
        assert!(r.poll_decoder(due, false).is_none());
        assert_eq!(r.admit(&p), None);
        assert_eq!(r.admit(&key), Some(true));
        assert!(r.poll_decoder(at(1_120_000), false).is_none());
        r.chain.repaired();
        r.decoder_overflow(at(1_780_000), false);
        assert!(matches!(
            r.poll_decoder(at(1_780_000), true),
            Some(Action::Stop)
        ));
        assert!(r.retry_at().is_none());
    }

    #[test]
    fn only_proven_viewer_progress_can_defer_a_gap_for_the_remaining_budget() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for (viewer, progressed, elapsed, eligible) in [
            (false, true, 800, false),
            (true, false, 500, false),
            (true, true, 499, false),
            (true, true, 500, true),
        ] {
            let mut key = [0u8; 55];
            key[36..40].copy_from_slice(b"LPH1");
            key[44] = 1;
            let mut r = Recovery::default();
            if viewer {
                r.chain.gap(false);
                assert!(matches!(
                    r.poll_decoder(start, false),
                    Some(Action::Request)
                ));
            } else {
                assert!(r.request_from_viewer(start));
            }
            assert_eq!(r.admit(&key), Some(true));
            assert!(r.poll_decoder(at(100), false).is_none());
            r.chain.repaired();
            if viewer {
                r.chain.gap(progressed);
            } else {
                r.overflow();
            }
            let gap = at(100 + elapsed);
            let action = if viewer {
                r.poll_decoder(gap, false)
            } else {
                r.poll(gap)
            };
            if !eligible {
                assert!(matches!(action, Some(Action::Stop)));
                assert!(r.retry_at().is_none());
                continue;
            }
            assert!(action.is_none());
            assert!(r.poll_decoder(at(1100), true).is_none());
            assert!(matches!(
                r.poll_decoder(at(1101), false),
                Some(Action::Request)
            ));
            r.relay_progress(at(2400), Duration::from_secs(6));
            assert!(r.poll_decoder(at(2599), false).is_none());
            assert!(matches!(
                r.poll_decoder(at(2600), false),
                Some(Action::Stop)
            ));
        }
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
    fn a_repaired_decoder_defers_one_more_overflow_until_both_peers_can_refresh() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut key = [0u8; 55];
        key[36..40].copy_from_slice(b"LPH1");
        key[44] = 1;
        for instant in [false, true] {
            let mut r = Recovery::default();
            r.decoder_overflow(start, false);
            assert!(matches!(
                r.poll_decoder(at(50), false),
                Some(Action::Request)
            ));
            assert_eq!(r.admit(&key), Some(true));
            if instant {
                r.chain.repaired();
            }
            assert!(r.poll_decoder(at(150), false).is_none());
            r.chain.repaired();
            r.decoder_overflow(at(865), false);
            assert!(r.chain.draining());
            assert_eq!(r.admit(&key), None);
            // Even an empty queue cannot ask before both peers' limits.
            assert!(r.poll_decoder(at(1049), false).is_none());
            assert!(r.poll_decoder(at(1149), false).is_none());
            assert!(r.poll_decoder(at(1150), true).is_none());
            assert!(matches!(
                r.poll_decoder(at(1151), false),
                Some(Action::Request)
            ));
            assert_eq!(r.admit(&key), Some(true));
            assert!(r.poll_decoder(at(1250), false).is_none());
            r.chain.repaired();
            // Repeated overload still switches to the independent codec.
            r.decoder_overflow(at(1660), false);
            assert!(matches!(r.poll_decoder(at(1660), true), Some(Action::Stop)));
        }
    }

    #[test]
    fn local_retry_never_revives_a_lost_key_or_extends_the_two_second_deadline() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut key = [0u8; 55];
        key[36..40].copy_from_slice(b"LPH1");
        key[44] = 1;
        for (repaired, jpeg) in [(false, false), (true, true), (true, false)] {
            let mut r = Recovery::default();
            r.chain.gap(false);
            assert!(matches!(r.poll(start), Some(Action::Request)));
            assert_eq!(r.admit(&key), Some(true));
            assert!(r.poll_decoder(at(100), false).is_none());
            if repaired {
                r.chain.repaired();
            }
            r.decoder_overflow(at(500), jpeg);
            if !repaired || jpeg {
                assert!(matches!(r.poll_decoder(at(500), true), Some(Action::Stop)));
                continue;
            }
            assert!(r.poll_decoder(at(1099), false).is_none());
            assert!(matches!(
                r.poll_decoder(at(1100), false),
                Some(Action::Request)
            ));
            r.relay_progress(at(2300), Duration::from_secs(5));
            assert!(r.poll_decoder(at(2499), false).is_none());
            assert!(matches!(
                r.poll_decoder(at(2500), false),
                Some(Action::Stop)
            ));
        }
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
        r.chain.gap(false);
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
        r.chain.gap(false);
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
            r.chain.gap(false);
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
