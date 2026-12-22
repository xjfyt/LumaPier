//! One outstanding refresh per stream. Ordered video queued before a gap
//! can still contain old IDRs: only a marked replacement clears the wait.
use super::{Arc, Duration, Instant, Ordering};
use std::sync::atomic::AtomicU8;

const HEALTHY: u8 = 0;
const MISSING: u8 = 1;
const WAITING: u8 = 2;
const DECODING: u8 = 3;
const DISABLED: u8 = 4;

#[derive(Clone, Default)]
pub(super) struct Chain(Arc<AtomicU8>);

impl Chain {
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
        if packet.get(36..40) != Some(b"LPH1") || self.chain.0.load(Ordering::Acquire) != WAITING {
            return Some(false);
        }
        match packet.get(44) {
            Some(1) => {
                self.chain.0.store(DECODING, Ordering::Release);
                Some(true)
            }
            Some(0) if packet.len() > 53 => None,
            _ => Some(false), // Invalid data must still fail decoding.
        }
    }

    pub(super) fn poll(&mut self, now: Instant) -> Option<Action> {
        match self.chain.0.load(Ordering::Acquire) {
            MISSING if !self.cooling(now) => {
                self.last = Some(now);
                self.chain.0.store(WAITING, Ordering::Release);
                Some(Action::Request)
            }
            MISSING | DISABLED => Some(Action::Stop),
            WAITING | DECODING
                if self.last.is_some_and(|at| {
                    now.saturating_duration_since(at) >= Duration::from_secs(2)
                }) =>
            {
                Some(Action::Stop)
            }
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
