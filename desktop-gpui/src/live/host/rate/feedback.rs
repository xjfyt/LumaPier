//! A low-frequency controller for whole-frame delivery. Feedback describes
//! completed messages, so this cannot infer packet loss or one-way delay.
//! Compare each report with bytes admitted locally over the same interval
//! and require a trend before changing the budget.
use super::{Duration, Instant, Profile, bytes_per_second};

const EXPIRE: Duration = Duration::from_secs(3);
const FLOOR: f64 = 600_000. / 8.;
const CEILING: f64 = 25_000_000. / 8.;

#[derive(Default)]
struct Window {
    bytes: u64,
    frames: u32,
    limited: u32,
}

#[derive(Default)]
pub(super) struct Delivery {
    start: Option<Instant>,
    sent: Window,
    target: Option<f64>,
    slow: u8,
    healthy: u8,
}

impl Delivery {
    pub(super) fn resume(&mut self, now: Instant) {
        if self
            .start
            .is_none_or(|at| now.saturating_duration_since(at) >= EXPIRE)
        {
            *self = Self {
                start: Some(now),
                ..Default::default()
            };
        } else {
            self.sent = Window::default();
            self.slow = 0;
            self.healthy = 0;
        }
    }

    pub(super) fn budget(&mut self, p: Profile, now: Instant) -> f64 {
        if p.mbps != 0 {
            return bytes_per_second(p);
        }
        if self
            .start
            .is_some_and(|at| now.saturating_duration_since(at) >= EXPIRE)
        {
            *self = Self::default();
        }
        self.target.unwrap_or_else(|| bytes_per_second(p))
    }

    pub(super) fn sent(&mut self, bytes: usize, limited: bool) {
        // If feedback is absent, stop accounting after expiry. The next
        // report starts a new window rather than averaging across the gap.
        if self.start.is_some() {
            self.sent.bytes += bytes as u64;
            self.sent.frames += 1;
            self.sent.limited += u32::from(limited);
        }
    }

    pub(super) fn observe(
        &mut self,
        p: Profile,
        kbps: u32,
        received: u16,
        decoded: u16,
        decode_ms: u16,
        now: Instant,
    ) {
        let budget = self.budget(p, now);
        let Some(prev) = self.start.replace(now) else {
            return;
        };
        let elapsed = now.saturating_duration_since(prev).as_secs_f64();
        let sent = std::mem::take(&mut self.sent);
        // Ignore startup, bunched reports and application-limited windows.
        // A periodic key frame or occasional edit says little about capacity.
        if !(0.65..=1.65).contains(&elapsed) || sent.frames < 3 {
            self.slow = 0;
            self.healthy = 0;
            return;
        }
        let offered = sent.bytes as f64 / elapsed;
        let delivered = f64::from(kbps) * 125.;
        let active = offered >= (budget * 0.45).max(FLOOR * 0.5);
        let behind = received >= 5 && u32::from(decoded) * 4 < u32::from(received) * 3;
        // A single decode duration is noisy. Use it to confirm a growing
        // deficit, not to lower the rate when the decoder keeps up.
        let busy = behind
            && (u32::from(decode_ms) * u32::from(received) >= 800
                || u32::from(decoded) * 2 < u32::from(received));
        if active && (delivered < offered * 0.92 || busy) {
            self.healthy = 0;
            self.slow += 1;
            if self.slow >= 2 {
                // Leave headroom to drain the queue. Bound each step in
                // case the clocks straddle different large frames.
                let fraction = if busy {
                    f64::from(decoded) / f64::from(received)
                } else {
                    1.
                };
                self.target = Some(
                    (delivered * fraction * 0.9)
                        .clamp(budget * 0.5, budget * 0.85)
                        .max(FLOOR),
                );
                self.slow = 0;
            }
        } else {
            self.slow = 0;
            // Probe upward only when the sender was actually paced, the
            // viewer decoded the stream and the link delivered the bytes.
            if offered >= budget * 0.8
                && sent.limited * 4 >= sent.frames
                && delivered >= offered * 0.95
                && u32::from(received) * 10 >= sent.frames * 9
                && u32::from(decoded) * 10 >= u32::from(received) * 9
            {
                self.healthy += 1;
                if self.healthy >= 2 {
                    let max = (bytes_per_second(p) * 3.).min(CEILING);
                    self.target = Some((budget * 1.2).min(max));
                    self.healthy = 0;
                }
            } else {
                self.healthy = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::Rate, *};

    // Advance the production pacer a frame at a time. The viewer reports
    // only what could fit on the simulated path during that second.
    fn second(
        rate: &mut Rate,
        p: Profile,
        now: &mut Instant,
        limit_kbps: u32,
        decode_limit: u16,
    ) -> u32 {
        let end = *now + Duration::from_secs(1);
        let mut bytes = 0;
        let mut frames = 0u16;
        let interval = Duration::from_secs_f64(1. / f64::from(p.fps));
        while *now < end {
            let (delay, quality, _) = rate.plan(p, *now, false);
            if delay.is_zero() {
                // Only simulate message size. No codec or real network.
                let size = usize::from(quality) * 800;
                rate.sent(size, *now);
                bytes += size;
                frames += 1;
                *now = (*now + interval).min(end);
            } else {
                *now = (*now + delay).min(end);
            }
        }
        let offered = (bytes / 125) as u32;
        let delivered = offered.min(limit_kbps);
        let received = (u32::from(frames) * delivered / offered.max(1)) as u16;
        let decoded = received.min(decode_limit);
        let decode_ms = if decoded < received {
            1000 / decode_limit.max(1)
        } else {
            4
        };
        rate.feedback(delivered, received, decoded, decode_ms, end);
        offered
    }

    #[test]
    fn sustained_congestion_and_recovery_follow_actual_delivery() {
        let p = Profile {
            fps: 60,
            ..Profile::default()
        };
        let mut rate = Rate::default();
        let mut now = Instant::now();
        let initial = bytes_per_second(p);
        let mut rates = Vec::new();
        for sec in 0..44 {
            let cap = if sec < 8 { 2000 } else { 24_000 };
            rates.push(second(&mut rate, p, &mut now, cap, 60));
            if sec == 0 {
                assert_eq!(rate.delivery.budget(p, now), initial);
            }
        }
        println!(
            "2→24 Mbps pacer model (1080p, 60 fps cap), sent kbps at t=1,8,28,44s: {}/{}/{}/{}; final quality penalty {}",
            rates[0], rates[7], rates[27], rates[43], rate.penalty
        );
        assert!(rates[6..8].iter().all(|&v| v <= 2_400));
        assert!(rates[27] > 9_000);
        assert!(rates[43] > 18_000);
        assert!(rate.penalty < 32);
        assert!(rate.delivery.budget(p, now) <= initial * 3.);
    }

    #[test]
    fn limited_automatic_stream_avoids_sustained_overshoot() {
        let mut rate = Rate::default();
        let mut now = Instant::now();
        let p = Profile {
            fps: 60,
            ..Default::default()
        };
        for _ in 0..8 {
            second(&mut rate, p, &mut now, 2000, 60);
        }
        let total: u32 = (0..60)
            .map(|_| second(&mut rate, p, &mut now, 2000, 60))
            .sum();
        let mean = total / 60;
        println!("2 Mbps pacer model, after 8s warmup, 60s mean {mean} kbps");
        assert!((1750..=2100).contains(&mean));
    }

    #[test]
    fn decode_backlog_slows_a_fast_link_and_missing_reports_restore_defaults() {
        let mut rate = Rate::default();
        let p = Profile::default();
        let mut now = Instant::now();
        let initial = bytes_per_second(p);
        for _ in 0..4 {
            second(&mut rate, p, &mut now, 50_000, 5);
        }
        assert!(rate.delivery.budget(p, now) < initial * 0.7);
        for _ in 0..50 {
            now += Duration::from_millis(75);
            rate.sent(1000, now);
        }
        assert_eq!(rate.delivery.budget(p, now), initial);
    }

    #[test]
    fn feedback_cannot_override_manual_pacing_or_unpaced_lan() {
        for (direct, mbps) in [(true, 0), (true, 4), (false, 4)] {
            let mut now = Instant::now();
            let mut rate = Rate::default();
            let p = Profile {
                mbps,
                ..Profile::default()
            };
            for _ in 0..6 {
                for _ in 0..10 {
                    rate.plan(p, now, direct);
                    rate.sent(50_000, now);
                    now += Duration::from_millis(100);
                }
                rate.feedback(250, 8, 1, 500, now);
                assert!(rate.delivery.target.is_none());
            }
        }
    }

    #[test]
    fn short_reading_pauses_keep_only_a_recent_estimate() {
        let p = Profile::default();
        let mut r = Rate::default();
        let start = Instant::now();
        r.plan(p, start, false);
        r.delivery.target = Some(250_000.);
        for i in 0..3 {
            let now = start + Duration::from_secs(i);
            r.sent(1000, now);
            r.plan(p, now + Duration::from_secs(1), false);
            if i < 2 {
                assert_eq!(r.delivery.target, Some(250_000.));
            }
        }
        assert_eq!(r.delivery.target, None);
        r.delivery.target = Some(300_000.);
        r.plan(
            Profile { fps: 60, ..p },
            start + Duration::from_secs(4),
            false,
        );
        assert_eq!(r.delivery.target, None);
    }

    #[test]
    fn sparse_and_bunched_reports_neither_probe_nor_penalize() {
        let p = Profile::default();
        let mut rate = Rate::default();
        let mut now = Instant::now();
        rate.plan(p, now, false);
        for (frames, bytes, ms) in [(30, 1000, 1000), (2, 400_000, 1000), (10, 95_000, 250)] {
            for _ in 0..4 {
                for i in 0..frames {
                    rate.sent(bytes, now + Duration::from_millis(i * ms / frames));
                }
                now += Duration::from_millis(ms);
                rate.feedback(100, 20, 1, 500, now);
                assert!(rate.delivery.target.is_none());
            }
        }
    }
}
