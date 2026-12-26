//! Feed the decoder every reference, but read back only the newest
//! validated GPU sample in a short run of already queued P pictures.
use super::{Chain, Duration, Instant, Picture, is_avc};
use crate::live::avc::{Decoded, Decoder, Standby};

// Only try a different backend when a stream is already requesting
// repairs. A temporary scheduling delay or a slow key is not evidence
// against the GPU. Keep this history local to one viewer and one grant.
#[derive(Default)]
pub(super) struct Pressure {
    slow: [Option<Instant>; 2],
    tried: bool,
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
            && elapsed >= Duration::from_millis(100)
            && readback_us().is_some_and(|us| us >= 80_000)
        {
            self.slow = [self.slow[1], Some(now)];
        }
    }

    fn reserve(&mut self, now: Instant, claim: impl FnOnce() -> bool) -> bool {
        if self.tried
            || self.slow[0]
                .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_secs(2))
            || !claim()
        {
            return false;
        }
        self.tried = true;
        true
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
            rx.is_full() && !rx.is_closed() && chain.is_some_and(Chain::draining)
        }) {
            self.standby = video.prepare_memory();
        }
    }

    pub(super) fn repair(&mut self, video: &mut Decoder, packet: &[u8]) -> Option<Decoded> {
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
    fn only_repeated_recent_gpu_waits_with_backlog_allow_one_repair_attempt() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let slow = Duration::from_millis(100);
        let mut p = Pressure::default();
        p.observe(at(10), 1, slow, || panic!("queue has room"));
        p.observe(at(20), 2, Duration::from_millis(99), || {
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
