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
    frame: Option<(u32, Instant)>,
    active: bool,
    after_gap: bool,
    advanced: Option<Instant>,
}

impl Probes {
    // A JPEG or key picture breaks the sequence used by the early probe.
    // Pending echoes and the rate limit still belong to this connection.
    pub(super) fn prepare(&mut self, packet: &[u8]) -> Option<u32> {
        let id = token(packet);
        if id.is_none() || packet[44] == 1 {
            self.frame = None;
            self.active = false;
            self.after_gap = false;
        }
        id
    }

    #[cfg(test)]
    fn sample(&mut self, packet: &[u8], now: Instant) -> Option<u32> {
        let id = self.prepare(packet)?;
        self.send(id, now)
    }

    pub(super) fn send(&mut self, id: u32, now: Instant) -> Option<u32> {
        // The token contains 15 bits of frame number. Skip this hint
        // across a reset, a missing frame or a wrap.
        let gap = self.frame.replace((id, now)).and_then(|(prev, at)| {
            (id >> 16 == (prev >> 16) + 1).then(|| now.saturating_duration_since(at))
        });
        let active = std::mem::replace(&mut self.active, gap.is_some_and(|d| d <= SAMPLE / 2));
        let after_gap = std::mem::take(&mut self.after_gap);
        let early = self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) < SAMPLE);
        // Only advance the very next sample after an abrupt pause if
        // the previous probe still has no echo. A single shorter interval
        // per second keeps nine samples at least 7 * 140 + 100 = 1080 ms
        // apart, leaving two slots for ordinary probes even at a boundary.
        if early
            && (!after_gap
                || self.sent.is_empty()
                || gap.is_none_or(|d| d < Duration::from_millis(100))
                || self
                    .advanced
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(1)))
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
        self.after_gap = active && gap.is_some_and(|d| (SAMPLE..=SAMPLE * 3).contains(&d));
        if early {
            self.advanced = Some(now);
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
struct Delay {
    history: u8,
    confirmed: Option<Instant>,
}

impl Delay {
    fn sample(&mut self, now: Instant, dt: Duration, elevated: bool) {
        if !(SAMPLE / 2..=FRESH / 2).contains(&dt) {
            *self = Self::default();
        }
        // A small frame can clear a busy path quickly. A fast echo must
        // neither erase a recent majority nor refresh its timestamp.
        self.history = ((self.history << 1) & 0b1_1111) | u8::from(elevated);
        if elevated && self.history.count_ones() >= 3 {
            self.confirmed = Some(now);
        }
    }
}

#[derive(Default)]
pub(super) struct Transit {
    pending: VecDeque<Packet>,
    previous: Option<(Instant, Duration)>,
    // Bytes, send interval and delivery rate of one short, growing sample.
    short_rise: Option<(u64, Duration, u32)>,
    steep_rise: bool,
    delay: Delay,
    floor: Option<Duration>,
    estimated: Option<Instant>,
    notified: Option<Instant>,
}

impl Transit {
    // A whole frame may take most of a refresh period just to serialize.
    // This is a reason to wait before raising again, not a rate estimate.
    pub(super) fn delayed_at(&self) -> Option<Instant> {
        self.previous.and(self.delay.confirmed)
    }

    pub(super) fn sent(&mut self, packet: &[u8], now: Instant) {
        let id = token(packet);
        if id.is_none() || packet[44] == 1 {
            self.pending.clear();
            self.previous = None;
            self.delay = Delay::default();
        }
        let Some(id) = id else { return };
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
            self.delay = Delay::default();
            return backlog;
        }
        let prev_rise = self.short_rise.take();
        let was_steep = std::mem::take(&mut self.steep_rise);
        let prior = self.previous.replace((now, elapsed));
        let Some((at, before)) = prior.filter(|(at, _)| now.saturating_duration_since(*at) < FRESH)
        else {
            self.floor = Some(if recovering { floor } else { elapsed });
            self.delay = Delay::default();
            return backlog;
        };
        let dt = now.saturating_duration_since(at);
        self.floor = Some(floor);
        self.delay
            .sample(now, dt, elapsed >= floor + Duration::from_millis(20));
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
        self.steep_rise = elapsed >= before + SAMPLE;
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
        // A small pair of P frames around an encoder stall can understate
        // activity even as new frames accumulate. Count pending bytes over
        // the full age of the matched frame, including any idle time. They
        // can corroborate activity, never the measured delivery rate.
        if !recovering
            && was_steep
            && self.steep_rise
            && sent_in < SAMPLE
            && let (Some(first), Some(last)) = (self.pending.front(), self.pending.back())
            && last.at.saturating_duration_since(first.at) >= SAMPLE
        {
            let queued: u64 = self.pending.iter().map(|p| u64::from(p.bytes)).sum();
            let activity = kbps(queued, elapsed);
            // Require at least three quarters of the activity threshold
            // from matched traffic itself. More queued frames must never
            // invalidate that support, even with uninterrupted capture.
            if self
                .pending
                .iter()
                .all(|p| u64::from(p.bytes) * 4 <= queued)
            {
                let limit = offered_kbps.saturating_add(offered_kbps / 3);
                offered_kbps = offered_kbps.max(activity.min(limit));
            }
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
    fn only_sustained_recent_delay_marks_a_report() {
        let t = Instant::now();
        let mut tr = Transit::default();
        for (seq, ms, age, confirmed_ms) in [
            (1, 10, 10, None),
            (2, 175, 30, None),
            (3, 335, 32, None),
            (4, 510, 31, Some(510)),
            (5, 675, 29, Some(510)), // fast echo
            (6, 840, 45, Some(840)),
            (7, 1020, 41, Some(1020)),
            (8, 1600, 44, None), // large gap
            (9, 1780, 42, None),
            (10, 1940, 43, Some(1940)),
            (11, 3050, 940, None), // stale echo
            (12, 3210, 31, None),
            (13, 3370, 34, None),
            (14, 3530, 33, None), // new minimum after expiry
        ] {
            let p = picture(seq);
            let now = t + Duration::from_millis(ms);
            tr.sent(&p, now - Duration::from_millis(age));
            assert_eq!(tr.received(token(&p).unwrap(), now), None);
            assert_eq!(
                tr.delayed_at(),
                confirmed_ms.map(|at| t + Duration::from_millis(at)),
                "sample {seq}"
            );
        }
    }

    #[test]
    fn fast_echoes_do_not_refresh_the_last_confirmed_delay() {
        let t = Instant::now();
        let mut delay = Delay::default();
        for (i, slow) in [
            true, false, true, false, true, false, false, false, false, false,
        ]
        .into_iter()
        .enumerate()
        {
            let now = t + SAMPLE * i as u32;
            delay.sample(now, SAMPLE, slow);
            assert_eq!(delay.confirmed, (i >= 4).then_some(t + SAMPLE * 4));
        }
        delay.sample(t + SAMPLE * 13, SAMPLE * 4, true);
        assert!(delay.confirmed.is_none());
    }

    #[test]
    fn jpeg_and_key_boundaries_break_trends_without_refreshing_the_probe_quota() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut key = picture(14);
        key[44] = 1;
        for boundary in [b"jpeg".to_vec(), key] {
            let mut probes = Probes::default();
            assert!(probes.sample(&picture(11), t).is_some());
            assert!(probes.sample(&picture(12), at(30)).is_none());
            assert!(probes.sample(&picture(13), at(210)).is_some());
            assert!(probes.after_gap);
            assert!(probes.sample(&boundary, at(315)).is_none());
            assert!(probes.sample(&picture(14), at(330)).is_none());
            assert_eq!(probes.sent.len(), 2);
            assert!(probes.sample(&picture(15), at(355)).is_some());

            let mut tr = Transit::default();
            for (seq, ms, age) in [(9, 5, 5), (10, 160, 31), (11, 325, 33), (12, 485, 38)] {
                let p = picture(seq);
                tr.sent(&p, at(ms - age));
                assert_eq!(tr.received(token(&p).unwrap(), at(ms)), None);
            }
            assert!(tr.delayed_at().is_some());
            let pending = picture(13);
            tr.sent(&pending, at(500));
            tr.sent(&boundary, at(530));
            assert!(tr.delayed_at().is_none());
            assert_eq!(tr.received(token(&pending).unwrap(), at(650)), None);
            assert!(tr.previous.is_none());
            let p = picture(15);
            tr.sent(&p, at(680));
            assert_eq!(tr.received(token(&p).unwrap(), at(915)), None);
            assert!(tr.delayed_at().is_none());
        }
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
    fn only_the_next_contiguous_frame_can_report_a_second_long_gap_early() {
        let t = Instant::now();
        for (fast, pause, next, step, expected) in [
            (30, 210, 125, 1, true),
            (39, 152, 110, 1, true),
            (70, 140, 100, 1, true),
            (30, 210, 99, 1, false),
            (30, 210, 125, 2, false),
            (80, 210, 125, 1, false),
            (30, 130, 125, 1, false),
            (30, 421, 125, 1, false),
        ] {
            let mut p = Probes::default();
            let mut frame = |seq, ms| p.sample(&picture(seq), t + Duration::from_millis(ms));
            assert!(frame(11, 0).is_some());
            assert!(frame(12, fast).is_none());
            assert!(frame(13, fast + pause).is_some());
            assert_eq!(frame(13 + step, fast + pause + next).is_some(), expected);
        }

        let mut p = Probes::default();
        for (n, ms, sampled) in [
            (1, 0, true),
            (2, 30, false),
            (3, 240, true),
            (4, 270, false),
            (5, 365, false),
            (6, 380, true),
        ] {
            assert_eq!(
                p.sample(&picture(n), t + Duration::from_millis(ms))
                    .is_some(),
                sampled
            );
        }
    }

    #[test]
    fn receiving_the_echo_during_a_pause_restores_normal_spacing() {
        let mut p = Probes::default();
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let first = p.sample(&picture(1), t).unwrap();
        assert!(p.sample(&picture(2), at(30)).is_none());
        let last = p.sample(&picture(3), at(220)).unwrap();
        p.echo(last);
        assert!(!p.sent.iter().any(|(id, _)| *id == first));
        assert!(p.sample(&picture(4), at(340)).is_none());
        assert!(p.sample(&picture(5), at(360)).is_some());
    }

    #[test]
    fn early_probes_keep_two_slots_free_in_every_sliding_second() {
        let t = Instant::now();
        let mut p = Probes::default();
        let mut sent = Vec::new();
        let mut seq = 10;
        let mut previous = None;
        for base in (0..4000).step_by(280) {
            for offset in [0, 30, 170, 270] {
                let ms = base + offset;
                seq += 1;
                if let Some(id) = p.sample(&picture(seq), t + Duration::from_millis(ms)) {
                    if let Some(older) = previous.replace(id) {
                        p.echo(older);
                    }
                    sent.push(ms);
                }
            }
        }
        assert!(sent.len() >= 16);
        assert!(sent.windows(2).any(|w| w[1] - w[0] == 100));
        assert!(sent.windows(9).all(|w| w[8] - w[0] >= 1080));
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
    fn two_steep_rises_can_confirm_sustained_activity_after_an_encoder_gap() {
        // Rounded sender times from a scroll. Two P frames took 123 ms
        // to send, followed by eight more frames while the echo was in flight.
        let active = [
            21_528, 23_743, 27_195, 19_035, 20_562, 23_855, 20_300, 15_775,
        ];
        let mut spike = [5_000; 8];
        spike[0] = 128_000;
        for (first, second, size, tail, recovering, delivered, offered) in [
            (289, 590, 24_488, active, false, 1048, 3421),
            (289, 590, 24_488, [33_000; 8], false, 1048, 3421),
            (289, 590, 24_488, [19_000; 8], false, 1048, 3251),
            (289, 590, 24_488, [10_000; 8], false, 1048, 2566),
            (230, 590, 24_488, active, false, 876, 2566),
            (289, 520, 24_488, active, false, 1366, 2566),
            (289, 590, 24_488, spike, false, 1048, 2566),
            (289, 590, 1_000, active, false, 424, 1384),
            (289, 590, 24_488, active, true, 1048, 2566),
        ] {
            let t = Instant::now();
            let at = |ms| t + Duration::from_millis(ms);
            let mut tr = Transit {
                estimated: recovering.then_some(t),
                ..Transit::default()
            };
            let send = |tr: &mut Transit, seq, ms, len| {
                let mut p = picture(seq);
                p.resize(len, 0);
                tr.sent(&p, at(ms));
                token(&p).unwrap()
            };
            let id = send(&mut tr, 1, 0, 37_562);
            assert_eq!(tr.received(id, at(9)), None);
            send(&mut tr, 2, 36, 30_371);
            send(&mut tr, 3, 61, 25_176);
            let mut early = Some(send(&mut tr, 4, 93, 23_534));
            send(&mut tr, 5, 127, 14_968);
            let late = send(&mut tr, 6, 216, size);
            let times = [223, 278, 307, 342, 373, 402, 437, 471];
            for (i, (ms, n)) in times.into_iter().zip(tail).enumerate() {
                if ms > first
                    && let Some(id) = early.take()
                {
                    assert_eq!(tr.received(id, at(first)), None);
                }
                send(&mut tr, i as u32 + 7, ms, n);
            }
            assert_eq!(
                tr.received(late, at(second)),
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
