//! Sample the existing relay probe at video frame boundaries. The viewer
//! still measures round trips and every host echoes the sequence verbatim.
//! A matching sender can also notice increasing time in flight well before
//! the next whole-second feedback report. No pixel data is retained.
use super::{Duration, Instant, RTT_TTL, RelayPressure, is_avc};
use std::collections::VecDeque;

const SAMPLE: Duration = Duration::from_millis(140);
const FRESH: Duration = Duration::from_millis(900);
const NOTIFY_EVERY: Duration = Duration::from_millis(400);
const LIMIT: usize = 4;
const TAG: u32 = 1 << 31;

// LPH1 starts at 36, followed by a big-endian frame number. It restarts
// at one on device recreation. Check the length too, and never use a
// match to acknowledge a reference image or to change decoder state.
pub(super) fn token(packet: &[u8]) -> Option<u32> {
    if !is_avc(packet) || packet.len() <= 53 {
        return None;
    }
    let seq = u32::from_be_bytes(packet.get(40..44)?.try_into().ok()?);
    (seq != 0).then_some(TAG | (seq << 16) | (packet.len() as u32 & 0xffff))
}

#[derive(Default)]
pub(super) struct Probes {
    sent: VecDeque<(u32, Instant)>,
    last: Option<Instant>,
}

impl Probes {
    #[cfg(test)]
    fn sample(&mut self, packet: &[u8], now: Instant) -> Option<u32> {
        self.send(token(packet)?, now)
    }

    pub(super) fn send(&mut self, id: u32, now: Instant) -> Option<u32> {
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < SAMPLE)
        {
            return None;
        }
        self.sent
            .retain(|(_, at)| now.saturating_duration_since(*at) < RTT_TTL);
        // Leave room for input and ordinary probes even if the writer
        // on an older host is blocked midway through a large picture.
        if self.sent.len() >= LIMIT || self.sent.iter().any(|(seq, _)| *seq == id) {
            return None;
        }
        self.sent.push_back((id, now));
        self.last = Some(now);
        Some(id)
    }

    pub(super) fn echo(&mut self, id: u32) {
        if let Some(i) = self.sent.iter().position(|(seq, _)| *seq == id) {
            self.sent.drain(..=i);
        }
    }
}

struct Packet {
    id: u32,
    at: Instant,
    bytes: u32,
}

#[derive(Default)]
pub(super) struct Transit {
    pending: VecDeque<Packet>,
    previous: Option<(Instant, Duration)>,
    // Bytes, send interval and delivery rate of one short, growing sample.
    short_rise: Option<(u64, Duration, u32)>,
    floor: Option<Duration>,
    estimated: Option<Instant>,
    notified: Option<Instant>,
}

impl Transit {
    pub(super) fn sent(&mut self, packet: &[u8], now: Instant) {
        let Some(id) = token(packet) else { return };
        if packet[44] == 1 {
            self.pending.clear();
            self.previous = None;
        }
        if self.pending.len() >= 64 {
            self.pending.pop_front();
            self.previous = None;
        }
        self.pending.push_back(Packet {
            id,
            at: now,
            bytes: packet.len() as u32,
        });
    }

    // Only a trend relative to this stream's recent minimum is useful.
    // This includes the return path and scheduling, not just media transit.
    pub(super) fn received(&mut self, id: u32, now: Instant) -> Option<RelayPressure> {
        if id & TAG == 0 {
            return None;
        }
        let i = self.pending.iter().position(|p| p.id == id)?;
        let elapsed = now.saturating_duration_since(self.pending[i].at);
        let bytes: u64 = self.pending.drain(..=i).map(|p| u64::from(p.bytes)).sum();
        // A new encoder starts a new sequence, not a new network path.
        // Retain the pre-cut floor while older pictures are still arriving.
        // An old measurement can slow capture briefly, never change the
        // bitrate estimate or extend the lifetime of ordinary feedback.
        let recovering = self
            .estimated
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(12));
        let floor = self.floor.unwrap_or(elapsed).min(elapsed);
        let mut backlog = None;
        if recovering
            && elapsed < Duration::from_secs(3)
            && elapsed > floor + Duration::from_millis(220)
            && self
                .notified
                .is_none_or(|t| now.saturating_duration_since(t) >= NOTIFY_EVERY)
        {
            self.notified = Some(now);
            backlog = Some(RelayPressure::Backlog);
        }
        if elapsed > FRESH {
            self.previous = None;
            return backlog;
        }
        let prev_rise = self.short_rise.take();
        let prior = self.previous.replace((now, elapsed));
        let Some((at, before)) = prior.filter(|(at, _)| now.saturating_duration_since(*at) < FRESH)
        else {
            self.floor = Some(if recovering { floor } else { elapsed });
            return backlog;
        };
        let dt = now.saturating_duration_since(at);
        self.floor = Some(floor);
        if dt < SAMPLE / 2 || elapsed < before + Duration::from_millis(55) {
            return backlog;
        }
        // Both clocks below are the host's. Subtract the increase in age
        // from the interval between echoes to recover the send interval.
        let sent_in = dt.saturating_sub(elapsed.saturating_sub(before));
        if sent_in < Duration::from_millis(8) {
            return backlog;
        }
        let kbps = |n: u64, d: Duration| (n as f64 * 0.008 / d.as_secs_f64()) as u32;
        let delivered_kbps = kbps(bytes, dt);
        self.short_rise = (sent_in < SAMPLE / 2).then_some((bytes, sent_in, delivered_kbps));
        if before < floor + Duration::from_millis(70)
            || elapsed < floor + Duration::from_millis(160)
            // Limit UI traffic only. Delivery applies the longer cooldown
            // after a real cut, never after a rejected sparse sample.
            || self
                .estimated
                .is_some_and(|t| now.saturating_duration_since(t) < NOTIFY_EVERY)
        {
            return backlog;
        }
        // One small P frame can dominate a 30-60 ms send interval. Check
        // activity across both intervals only if delay grew twice and the
        // delivery rates agree. Keep the latest capacity estimate unchanged.
        let mut offered_kbps = kbps(bytes, sent_in);
        if self.short_rise.is_some()
            && let Some((n, sent, old)) = prev_rise
            && u64::from(old.min(delivered_kbps)) * 4 >= u64::from(old.max(delivered_kbps)) * 3
        {
            offered_kbps = offered_kbps.max(kbps(bytes + n, sent_in + sent));
        }
        self.estimated = Some(now);
        self.notified = Some(now);
        Some(RelayPressure::Estimate {
            delivered_kbps,
            offered_kbps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(seq: u32) -> Vec<u8> {
        let mut p = vec![0; 20_000];
        p[36..40].copy_from_slice(b"LPH1");
        p[40..44].copy_from_slice(&seq.to_be_bytes());
        p[44] = u8::from(seq == 1);
        p
    }

    #[test]
    fn keeps_probe_rate_and_pending_echoes_bounded() {
        let mut probes = Probes::default();
        let t = Instant::now();
        let id = probes.sample(&picture(1), t).unwrap();
        assert!(probes.sample(&picture(2), t + SAMPLE / 2).is_none());
        assert!(probes.sample(&picture(1), t + SAMPLE).is_none());
        for n in 1..4 {
            assert!(probes.sample(&picture(n + 1), t + SAMPLE * n).is_some());
        }
        assert!(probes.sample(&picture(5), t + SAMPLE * 4).is_none());
        probes.echo(id);
        assert!(probes.sample(&picture(5), t + SAMPLE * 4).is_some());
        assert!(probes.sample(&picture(6), t + RTT_TTL * 2).is_some());
    }

    #[test]
    fn a_sparse_sample_does_not_hide_a_scroll_starting_on_a_slow_path() {
        let mut tracker = Transit::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut ids = Vec::new();
        for n in 1..=31 {
            let mut packet = picture(n);
            if n <= 16 {
                packet.truncate(1000);
            }
            tracker.sent(&packet, at(u64::from(n - 1) * 33));
            if (n - 1) % 5 == 0 {
                ids.push(token(&packet).unwrap());
            }
        }
        let samples: Vec<_> = ids
            .into_iter()
            .zip([5, 270, 535, 570, 665, 930, 1195])
            .filter_map(|(id, ms)| tracker.received(id, at(ms)))
            .collect();
        assert_eq!(
            samples,
            [
                RelayPressure::Estimate {
                    delivered_kbps: 150,
                    offered_kbps: 242,
                },
                RelayPressure::Estimate {
                    delivered_kbps: 3018,
                    offered_kbps: 4848,
                },
            ]
        );
    }

    #[test]
    fn two_short_rises_confirm_activity_without_elevating_sparse_updates() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        for (last, delivered, offered) in [(16_900, 1093, 3355), (1_000, 272, 692)] {
            let mut tracker = Transit::default();
            let mut ids = Vec::new();
            for (n, size, ms) in [
                (1, 20_000, 0),
                (2, 17_407, 31),
                (3, last, 59),
                (4, 4281, 92),
            ] {
                let mut p = picture(n);
                p.truncate(size);
                tracker.sent(&p, at(ms));
                ids.push(token(&p).unwrap());
            }
            assert_eq!(tracker.received(ids[0], at(19)), None);
            assert_eq!(tracker.received(ids[1], at(172)), None);
            assert_eq!(
                tracker.received(ids[3], at(327)),
                Some(RelayPressure::Estimate {
                    delivered_kbps: delivered,
                    offered_kbps: offered,
                })
            );
        }
    }

    #[test]
    fn only_fresh_matched_samples_with_growing_delay_report_pressure() {
        let t = Instant::now();
        let mut tracker = Transit::default();
        let at = |n| t + Duration::from_millis(n);
        for n in 1..=8 {
            tracker.sent(&picture(n), at(u64::from(n - 1) * 33));
        }
        let seq = |n| token(&picture(n)).unwrap();
        assert_eq!(tracker.received(1, at(5)), None);
        assert_eq!(tracker.received(seq(1), at(7)), None);
        assert_eq!(tracker.received(seq(5), at(151)), None);
        assert_eq!(tracker.received(seq(6), at(320)), None);
        assert_eq!(
            tracker.received(seq(7), at(480)),
            Some(RelayPressure::Estimate {
                delivered_kbps: 1000,
                offered_kbps: 4848,
            })
        );
        assert_eq!(tracker.received(seq(6), at(481)), None);
        assert_eq!(tracker.received(seq(8), at(641)), None);
        tracker.sent(&picture(9), at(649));
        tracker.sent(&picture(1), at(680));
        assert_eq!(tracker.received(seq(9), at(690)), None);
        assert_eq!(
            tracker.received(seq(1), at(2000)),
            Some(RelayPressure::Backlog)
        );
        tracker.sent(&picture(2), at(2040));
        assert_eq!(tracker.received(seq(2), at(2120)), None);
        tracker.sent(&picture(3), at(2200));
        assert_eq!(tracker.received(seq(3), at(5300)), None);
        tracker.sent(&picture(4), at(12500));
        assert_eq!(tracker.received(seq(4), at(13100)), None);
    }
}
