//! Feed the decoder every reference, but read back only the newest
//! validated GPU sample in a short run of already queued P pictures.
use super::{Chain, Duration, Instant, Picture, is_avc};
use crate::live::avc::{Decoded, Decoder, Standby};

// Only try a different backend after repeated GPU readback stalls.
// History and both transforms belong to one viewer and one grant.
#[derive(Default)]
pub(super) struct Pressure {
    slow: [Option<(Instant, bool)>; 3],
    tried: bool,
    // Keep timestamps only. A real standby belongs exclusively to DRAINING.
    first: Option<Instant>,
    eligible: Option<Instant>,
    attempted: bool,
    standby: Option<Standby>,
    retired: Option<Standby>,
}

impl Pressure {
    pub(super) fn observe(
        &mut self,
        now: Instant,
        queued: usize,
        elapsed: Duration,
        readback_us: impl FnOnce() -> Option<u64>,
    ) {
        if !self.tried
            && queued >= 2
            && elapsed >= Duration::from_millis(65)
            && let Some(us) = readback_us()
            && us >= 60_000
        {
            let severe = us >= 80_000 && elapsed >= Duration::from_millis(100);
            if self.slow[2].is_some_and(|(at, _)| now.saturating_duration_since(at) > Self::FRESH) {
                self.first = None;
            }
            self.slow = [self.slow[1], self.slow[2], Some((now, severe))];
            // Without an intervening still, require two disjoint pressure
            // windows in the same run. Isolated stalls never extend a grant.
            if self.recent(now)
                && now.saturating_duration_since(*self.first.get_or_insert(now))
                    > Duration::from_secs(2)
            {
                self.eligible = Some(now);
            }
        }
    }

    fn recent(&self, now: Instant) -> bool {
        // Two severe waits or three moderate ones. A moderate wait between
        // two severe ones already satisfies the three-sample rule.
        let since = match self.slow {
            [_, Some((at, true)), Some((_, true))] => Some(at),
            [oldest, ..] => oldest.map(|(at, _)| at),
        };
        since.is_some_and(|at| now.saturating_duration_since(at) <= Duration::from_secs(2))
    }

    fn reserve(&mut self, now: Instant, claim: impl FnOnce() -> bool) -> bool {
        if self.tried || !self.recent(now) || !claim() {
            return false;
        }
        self.tried = true;
        true
    }

    const FRESH: Duration = Duration::from_secs(3);

    pub(super) fn still(&mut self, now: Instant) {
        if self.first.is_some() && self.recent(now) {
            // Repeated JPEGs must not renew the last pressure timestamp.
            self.eligible = self.slow[2].map(|(at, _)| at);
        }
    }

    pub(super) fn natural(
        &mut self,
        video: &mut Decoder,
        packet: &[u8],
        rx: &async_channel::Receiver<Picture>,
        chain: Option<&Chain>,
    ) -> Option<Decoded> {
        self.first = None;
        let now = Instant::now();
        let idle = || rx.is_empty() && !rx.is_closed() && chain.is_some_and(Chain::healthy);
        if self
            .eligible
            .take()
            .is_some_and(|at| now.saturating_duration_since(at) <= Self::FRESH)
            && !self.attempted
            && !self.tried
            && idle()
        {
            self.attempted = true;
            // A slow factory must not compound an expensive first IDR.
            // try_memory checks dimensions and SPS/PPS before switching.
            if let Some(mut next) = video.prepare_memory()
                && now.elapsed() <= Duration::from_millis(16)
                && idle()
                && let Some(frame) = video.try_memory(&mut next, packet)
            {
                self.tried = true;
                self.retired = Some(next);
                return Some(frame);
            }
        }
        video.decode(packet)
    }

    pub(super) fn prepare(
        &mut self,
        video: &Decoder,
        rx: &async_channel::Receiver<Picture>,
        chain: Option<&Chain>,
    ) {
        // Run BEFORE dequeueing. A full queue in DRAINING already keeps
        // the route from asking for an IDR. Its only other consumer purges
        // on a requested replacement, which cannot arrive before WAITING.
        // Missed this window? Never start the transform on the incoming key.
        if self.reserve(Instant::now(), || {
            rx.len() >= super::VIDEO_QUEUE && !rx.is_closed() && chain.is_some_and(Chain::draining)
        }) {
            self.standby = video.prepare_memory();
        }
    }

    pub(super) fn repair(&mut self, video: &mut Decoder, packet: &[u8]) -> Option<Decoded> {
        self.first = None;
        self.eligible = None;
        if let Some(mut next) = self.standby.take() {
            let result = video.try_memory(&mut next, packet);
            // Driver teardown can stall long enough to lose the P pictures
            // that immediately follow the repair. Wait for the next still.
            self.retired = Some(next);
            if result.is_some() {
                return result;
            }
        }
        video.decode(packet)
    }

    pub(super) fn waiting_for_repair(&self) -> bool {
        self.standby.is_some()
    }

    pub(super) fn release(&mut self, stopped: bool) {
        self.retired = None;
        if stopped {
            self.standby = None;
        }
    }
}

pub(super) struct Batch {
    pub(super) picture: Option<Decoded>,
    pub(super) failed: bool,
}

pub(super) fn read(
    video: &mut Decoder,
    packet: &[u8],
    rx: &async_channel::Receiver<Picture>,
    carry: &mut Option<Picture>,
    ready: impl Fn() -> bool,
    mut skipped: impl FnMut(),
) -> Batch {
    let mut source = match video.stage(packet) {
        Ok(Some(source)) => source,
        Ok(None) => {
            return Batch {
                picture: video.decode(packet),
                failed: false,
            };
        }
        Err(()) => {
            return Batch {
                picture: None,
                failed: true,
            };
        }
    };
    let mut failed = false;
    for _ in 1..3 {
        if !ready() {
            break;
        }
        let Ok(newer) = rx.try_recv() else { break };
        if newer.replacement || !is_avc(&newer.bytes) || !ready() {
            *carry = Some(newer);
            break;
        }
        match video.stage(&newer.bytes[36..]) {
            Ok(Some(next)) => {
                source = next;
                skipped();
            }
            // IDR, JPEG, sequence gap or unrecognised data: the previous
            // sample is still valid. Route this input normally afterwards.
            Ok(None) => {
                *carry = Some(newer);
                break;
            }
            Err(()) => {
                failed = true;
                break;
            }
        }
    }
    Batch {
        picture: video.present(source),
        failed,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Recovery, VIDEO_QUEUE};
    use super::*;

    #[test]
    fn preparation_requires_a_full_draining_queue_before_the_first_request() {
        let now = Instant::now();
        let mut recovery = Recovery::default();
        let (tx, rx) = async_channel::bounded(VIDEO_QUEUE);
        let mut p = Pressure::default();
        let decoder = Decoder::default();
        for _ in 0..2 {
            p.observe(now, 3, Duration::from_millis(120), || Some(95_000));
        }
        let fill = || {
            while !tx.is_full() {
                assert!(
                    tx.try_send(Picture {
                        bytes: vec![],
                        replacement: false
                    })
                    .is_ok()
                );
            }
        };
        fill();
        p.prepare(&decoder, &rx, Some(&recovery.chain));
        assert!(!p.tried);
        recovery.decoder_overflow(now, false);
        assert!(recovery.poll_decoder(now, tx.is_full()).is_none());
        p.prepare(&decoder, &rx, Some(&recovery.chain));
        assert!(p.tried);
        assert!(!p.waiting_for_repair()); // no live GPU, no standby
        assert!(rx.try_recv().is_ok());
        assert!(matches!(
            recovery.poll_decoder(now, tx.is_full()),
            Some(Action::Request)
        ));

        let mut late = Pressure::default();
        for _ in 0..2 {
            late.observe(now, 3, Duration::from_millis(120), || Some(95_000));
        }
        fill();
        late.prepare(&decoder, &rx, Some(&recovery.chain));
        assert!(!late.tried);
    }

    #[test]
    fn only_a_recent_still_or_two_disjoint_windows_qualify_a_natural_key() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut p = Pressure::default();
        let slow =
            |p: &mut Pressure, ms| p.observe(at(ms), 2, Duration::from_millis(70), || Some(60_000));
        for ms in [0, 220, 460] {
            slow(&mut p, ms);
        }
        assert!(p.eligible.is_none());
        p.still(at(1050));
        p.still(at(1800));
        assert_eq!(p.eligible.take(), Some(at(460)));
        for ms in [1800, 2020, 2300] {
            slow(&mut p, ms);
        }
        assert!(p.eligible.is_none());
        slow(&mut p, 2510);
        assert_eq!(p.eligible.take(), Some(at(2510)));
        p.repair(&mut Decoder::default(), b"");
        p.still(at(2520));
        assert!(p.eligible.is_none());
        for ms in [6000, 6100, 6200] {
            slow(&mut p, ms);
        }
        assert!(p.eligible.is_none());
        assert!(p.reserve(at(6200), || true));
    }

    #[test]
    fn three_moderate_waits_must_still_be_recent_at_repair() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut p = Pressure::default();
        for ms in [0, 268] {
            p.observe(at(ms), 2, Duration::from_millis(99), || Some(80_000));
        }
        assert!(!p.reserve(at(300), || true));
        p.observe(at(400), 2, Duration::from_millis(65), || Some(59_999));
        assert!(!p.reserve(at(401), || true));
        p.observe(at(509), 2, Duration::from_millis(65), || Some(60_000));
        assert!(!p.reserve(at(1762), || false));
        assert!(!p.reserve(at(2001), || true));
        p.observe(at(2100), 2, Duration::from_millis(74), || Some(65_000));
        assert!(p.reserve(at(2268), || true));
    }

    #[test]
    fn only_repeated_recent_gpu_waits_with_backlog_allow_one_repair_attempt() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let slow = Duration::from_millis(100);
        let mut p = Pressure::default();
        p.observe(at(10), 1, slow, || panic!("queue has room"));
        p.observe(at(20), 2, Duration::from_millis(64), || {
            panic!("fast frame")
        });
        p.observe(at(30), 3, slow, || None);
        p.observe(at(40), 4, slow, || Some(79_999));
        p.observe(at(50), 2, slow, || Some(80_000));
        assert!(!p.reserve(at(100), || panic!("only one long wait")));
        p.observe(at(2051), 2, slow, || Some(93_000));
        assert!(!p.reserve(at(2051), || true));
        p.observe(at(2600), 4, slow, || Some(90_000));
        assert!(!p.reserve(at(2601), || false));
        assert!(p.reserve(at(4051), || true));
        p.observe(at(4200), 4, slow, || panic!("already tried"));
        assert!(!p.reserve(at(4201), || true));
        assert!(!Pressure::default().reserve(at(4201), || true));
    }
}
