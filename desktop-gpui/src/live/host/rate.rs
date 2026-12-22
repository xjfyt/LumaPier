//! Pace new captures from the actual size of accepted relay packets. Never
//! sleep in the encoder, block input, or queue stale screenshots to drain.
use crate::live::Profile;
use std::time::{Duration, Instant};

// A single detailed JPEG can take seconds at the nominal rate. Bound the
// wait so the next input can still produce visible feedback. This makes
// the budget a soft target, particularly at high manual JPEG qualities.
const MAX_WAIT: Duration = Duration::from_millis(165);
const IDLE: Duration = Duration::from_millis(750);

fn bytes_per_second(p: Profile) -> f64 {
    // Approx. 0.11 bits/pixel for JPEG desktop updates at the selected
    // envelope. Give low-FPS profiles room for legible individual frames
    // without doubling relay traffic when the viewer requests 60 FPS.
    let pixels = f64::from(p.height).powi(2) * 16. / 9.;
    let fps = f64::from(p.fps.clamp(20, 36));
    (pixels * fps * 0.11).clamp(1_500_000., 16_000_000.) / 8.
}

#[derive(Default)]
pub(super) struct Rate {
    profile: Option<Profile>,
    due: Option<Instant>,
    last: Option<Instant>,
    heavy: u8,
    light: u8,
    penalty: u8,
}

impl Rate {
    pub(super) fn plan(&mut self, p: Profile, now: Instant, direct: bool) -> (Duration, u8) {
        if direct {
            *self = Self::default();
            return (Duration::ZERO, p.quality);
        }
        if self.profile != Some(p)
            || self
                .last
                .is_some_and(|last| now.saturating_duration_since(last) >= IDLE)
        {
            *self = Self {
                profile: Some(p),
                ..Self::default()
            };
        }
        let delay = self
            .due
            .map_or(Duration::ZERO, |due| due.saturating_duration_since(now));
        (delay, p.quality.saturating_sub(self.penalty).max(30))
    }

    pub(super) fn sent(&mut self, bytes: usize, now: Instant) {
        let Some(p) = self.profile else { return };
        let cost = bytes as f64 / bytes_per_second(p);
        // Allow a small first burst for the initial screen and the next
        // pointer movement. Accumulate debt if encoding was in flight.
        let cap = if self.last.is_none() {
            Duration::from_millis(80)
        } else {
            MAX_WAIT
        };
        let delay = self
            .due
            .map_or(Duration::ZERO, |due| due.saturating_duration_since(now));
        self.due = Some(now + (delay + Duration::from_secs_f64(cost)).min(cap));
        self.last = Some(now);
        if !p.auto {
            return;
        }
        // Ignore isolated full-frame refreshes. Only actual transmissions
        // vote, so idle polling cannot trigger an endless quality cycle.
        let frames = cost * f64::from(p.fps);
        if frames > 2. {
            self.heavy += 1;
            self.light = 0;
            if self.heavy >= 3 {
                self.penalty = (self.penalty + 8).min(24);
                self.heavy = 0;
            }
        } else if frames < 0.9 {
            self.light += 1;
            self.heavy = 0;
            if self.light >= 16 {
                self.penalty = self.penalty.saturating_sub(4);
                self.light = 0;
            }
        } else {
            self.heavy = 0;
            self.light = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_relay_frames_follow_the_pixel_budget_even_in_manual_mode() {
        for (height, low, high) in [(720, 2., 4.), (1080, 5., 9.)] {
            let p = Profile {
                height,
                auto: false,
                ..Profile::default()
            };
            let mut rate = Rate::default();
            let start = Instant::now();
            let mut now = start;
            let mut sent = 0;
            while now.duration_since(start) < Duration::from_secs(10) {
                let (delay, q) = rate.plan(p, now, false);
                assert_eq!(q, p.quality);
                if delay.is_zero() {
                    rate.sent(64_000, now);
                    sent += 64_000;
                    now += Duration::from_millis(34);
                } else {
                    now += delay;
                }
            }
            let mbps = sent as f64 * 8. / 10_000_000.;
            assert!((low..high).contains(&mbps), "{height}p {mbps} Mbps");
        }
    }

    #[test]
    fn bounded_debt_does_not_follow_the_session_onto_lan() {
        let mut rate = Rate::default();
        let p = Profile::default();
        let now = Instant::now();
        rate.plan(p, now, false);
        rate.sent(1 << 20, now);
        rate.sent(1 << 20, now);
        assert_eq!(rate.plan(p, now, false), (MAX_WAIT, p.quality));
        assert_eq!(rate.plan(p, now, true), (Duration::ZERO, p.quality));
        rate.sent(1 << 20, now);
        assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality));
        rate.sent(1 << 20, now);
        let smaller = Profile { height: 720, ..p };
        assert_eq!(rate.plan(smaller, now, false), (Duration::ZERO, p.quality));
    }

    #[test]
    fn sustained_motion_reduces_quality_and_small_updates_restore_it_gradually() {
        let mut now = Instant::now();
        let p = Profile::default();
        let mut rate = Rate::default();
        for _ in 0..3 {
            assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality));
            rate.sent(100_000, now);
            now += Duration::from_millis(125);
        }
        for _ in 0..16 {
            assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality - 8));
            rate.sent(800, now);
            now += Duration::from_millis(34);
        }
        assert_eq!(rate.plan(p, now, false).1, p.quality - 4);
        for _ in 0..5 {
            now += Duration::from_secs(4);
            assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality));
            rate.sent(200_000, now);
        }
    }
}
