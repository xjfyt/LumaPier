//! Pace capture from the size of accepted video packets. This never waits
//! on the input thread, and never holds stale frames in a second queue.
use crate::live::Profile;
use std::time::{Duration, Instant};

mod feedback;

const IDLE: Duration = Duration::from_millis(750);
// Automatic relay pacing is a soft target. Reserve a minimum cadence when
// large, independent JPEGs are unavoidable. A user target overrides this.
const AUTO_WAIT: Duration = Duration::from_millis(330);

fn bytes_per_second(p: Profile) -> f64 {
    if p.mbps > 0 {
        return f64::from(p.mbps.min(100)) * 125_000.;
    }
    // Estimate a starting budget for JPEG desktop updates. A higher frame
    // cap should primarily benefit small edits, not double relay traffic.
    let pixels = f64::from(p.height).powi(2) * 16. / 9.;
    let fps = f64::from(p.fps.clamp(20, 36));
    (pixels * fps * 0.11).clamp(1_500_000., 16_000_000.) / 8.
}

#[derive(Default)]
pub(super) struct Rate {
    profile: Option<Profile>,
    delivery: feedback::Delivery,
    // paid_at tracks all video bytes. next may be earlier so a single large
    // refresh does not make the next cursor or keystroke wait for a full JPEG.
    paid_at: Option<Instant>,
    next: Option<Instant>,
    last_small: bool,
    heavy: u8,
    light: u8,
    penalty: u8,
    softened: bool,
    // Only negotiated, recently acknowledged JPEG keys can extend the
    // soft cadence. A lost ACK must never become a permanent send barrier.
    last_sparse_report: Option<Instant>,
    jpeg_key: Option<(u32, Instant)>,
    last_ack: Option<Instant>,
}

// Pay a short burst over multiple frames instead of withholding the
// entire display for hundreds of milliseconds. All bytes remain charged
// in paid_at. Cap outstanding credit so an overloaded link still blocks.
fn video_delay(total: Duration) -> Duration {
    let normal = total.saturating_sub(Duration::from_millis(60));
    normal
        .min(Duration::from_millis(48))
        .max(total.saturating_sub(Duration::from_millis(360)))
}

impl Rate {
    #[cfg(all(windows, any(test, feature = "office-observer")))]
    pub(super) fn video_sample(&self, p: Profile, now: Instant) -> Option<u32> {
        let (at, bytes_per_sec) = self.delivery.video_sample?;
        (self.profile == Some(p)
            && p.auto
            && p.mbps == 0
            && now.checked_duration_since(at)? < Duration::from_secs(2))
        .then_some(bytes_per_sec)
    }

    #[cfg(any(windows, all(target_os = "macos", feature = "macos-avc")))]
    pub(super) fn video_budget(&mut self, p: Profile, now: Instant) -> u32 {
        if p.mbps > 0 {
            return u32::from(p.mbps) * 1_000_000;
        }
        if self.profile == Some(p) {
            (self.delivery.budget(p, now) * 8.) as u32
        } else {
            // Local path is not paced. The codec still needs a bounded target.
            32_000_000
        }
    }
    pub(super) fn pressure(&mut self, kbps: u32, offered_kbps: u32, now: Instant) {
        if let Some(p) = self.profile
            && p.mbps == 0
        {
            self.delivery.pressure(p, kbps, offered_kbps, now);
        }
    }
    pub(super) fn backlog(&mut self, now: Instant) {
        if self.profile.is_some_and(|p| p.mbps == 0) {
            self.delivery.backlog(now);
        }
    }
    pub(super) fn defer_video_raise(&mut self, now: Instant) {
        if let Some(p) = self.profile
            && p.mbps == 0
        {
            self.delivery.defer_video_raise(p, now);
        }
    }
    // Leave the initial picture and the normal AVC start window alone.
    // Manual quality with automatic bandwidth has no quality penalty.
    pub(super) fn key_sent(&mut self, key: u32, now: Instant) {
        if self
            .profile
            .is_some_and(|p| p.mbps == 0 && (!p.auto || self.softened))
        {
            self.jpeg_key = Some((key, now));
        }
    }

    pub(super) fn allow_sharp_patch(&self, quality: u8) -> bool {
        self.profile
            .is_some_and(|p| p.auto && p.mbps == 0 && p.quality == quality)
    }

    pub(super) fn sharp_still(&mut self, p: Profile) {
        if self.profile == Some(p) && p.auto && p.mbps == 0 {
            self.softened = false;
        }
    }

    pub(super) fn confirm(&mut self, key: u32, now: Instant) {
        self.last_ack = Some(now);
        if let Some((id, sent)) = self.jpeg_key
            && id == key
        {
            if now
                .checked_duration_since(sent)
                .is_some_and(|age| age < Duration::from_millis(170))
            {
                self.delivery.confirm_jpeg();
            }
            self.jpeg_key = None;
        }
    }

    // The 330 ms cap plus encode time can send >3 Mbps of 1080p JPEGs
    // even after the estimate hits 600 kbps. Let a slow confirmed peer
    // finish a full picture before capturing its replacement. Stay below
    // the four-second snapshot repair interval even if the ACK is lost.
    fn key_in_flight(&self, now: Instant) -> bool {
        self.last_sparse_report
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(1750))
            && self
                .last_ack
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(3))
            && self.jpeg_key.is_some_and(|(_, at)| {
                (Duration::from_millis(170)..Duration::from_millis(2400))
                    .contains(&now.saturating_duration_since(at))
            })
    }

    // Reports are scoped to a negotiated session. A viewer may influence
    // automatic pacing only, never a manual target or an unpaced LAN.
    pub(super) fn feedback(
        &mut self,
        kbps: u32,
        received: u16,
        decoded: u16,
        decode_ms: u16,
        now: Instant,
    ) {
        // Restrict the gate to severe congestion. A lost key ACK on a
        // normally flowing stream must not suppress subsequent pictures.
        if received <= 1 {
            self.last_sparse_report = Some(now);
        }
        if let Some(p) = self.profile
            && p.mbps == 0
            && self
                .delivery
                .observe(p, kbps, received, decoded, decode_ms, now)
        {
            // The next frame would commit a cold encoder and its large
            // key before the finer transit sample has a chance to arrive.
            // Drain queued bytes for one sample interval plus jitter.
            self.next = self.next.max(Some(now + Duration::from_millis(200)));
        }
    }

    /// Delay before capture, quality ceiling and one-shot idle repair.
    pub(super) fn plan(&mut self, p: Profile, now: Instant, direct: bool) -> (Duration, u8, bool) {
        if direct && p.mbps == 0 {
            *self = Self::default();
            return (Duration::ZERO, p.quality, false);
        }
        // Continue to dispatch input. Do not mistake waiting for a
        // decoder ACK for idle time and send a high-quality repair.
        if self.profile == Some(p) && self.key_in_flight(now) {
            self.paid_at = self.paid_at.max(Some(now));
            self.next = self.next.max(Some(now + Duration::from_millis(45)));
        }
        let idle = self
            .paid_at
            .is_some_and(|due| now.saturating_duration_since(due) >= IDLE);
        let mut repair = false;
        if self.profile != Some(p) || idle {
            // Only request a repair after sending lower quality pixels. In
            // particular a sharp repair must not initiate another repair.
            repair = idle && self.softened;
            // Scrolling pauses should clear pacing debt without losing
            // the path estimate. Delivery expires independently when
            // feedback is absent, even across repeated short pauses.
            let mut delivery = if self.profile == Some(p) {
                std::mem::take(&mut self.delivery)
            } else {
                feedback::Delivery::default()
            };
            delivery.resume(now);
            *self = Self {
                profile: Some(p),
                delivery,
                ..Self::default()
            };
        }
        let delay = self
            .next
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now));
        (
            delay,
            p.quality.saturating_sub(self.penalty).max(30),
            repair,
        )
    }

    // The previous frame can finish encoding after a new capture was
    // already queued. Recheck before encoding to avoid sending two large
    // pictures on one pacing grant. A dropped raw frame has no dependents.
    pub(super) fn early(&self, profile: Profile, now: Instant) -> bool {
        self.profile == Some(profile) && self.next.is_some_and(|at| at > now)
    }

    // Coalesce only while the previous picture is still using the link.
    // Unlike next, this does not include an early follow-up allowance.
    pub(super) fn outstanding(&self, now: Instant) -> Duration {
        self.paid_at
            .map_or(Duration::ZERO, |due| due.saturating_duration_since(now))
    }

    pub(super) fn video_sent(&mut self, bytes: usize, now: Instant) {
        self.jpeg_key = None;
        let Some(p) = self.profile else { return };
        let budget = self.delivery.budget(p, now);
        let draining = p.mbps == 0 && self.delivery.draining(now);
        let cost = Duration::from_secs_f64(bytes as f64 / budget * if draining { 1.6 } else { 1. });
        let mut total = self
            .paid_at
            .map_or(Duration::ZERO, |at| at.saturating_duration_since(now))
            + cost;
        // P frames vary in size. Let nearby small frames pay for a larger
        // one instead of stalling for the full size of each individual AU.
        let mut wait = if draining {
            // Use less burst credit while retiring a confirmed backlog.
            // Keep servicing input even on an expensive first IDR.
            total
                .saturating_sub(Duration::from_millis(45))
                .min(Duration::from_millis(120))
                .max(video_delay(total))
        } else {
            video_delay(total)
        };
        if p.mbps == 0 {
            total = total.min(AUTO_WAIT * 2);
            wait = wait.min(AUTO_WAIT);
            self.delivery.sent(
                bytes,
                wait > Duration::from_secs_f64(1. / f64::from(p.fps.max(1))),
                true,
            );
        }
        self.paid_at = Some(now + total);
        // A relay report may reserve time after early() lets this frame
        // start encoding. Charging it must not undo the pending wait.
        self.next = self.next.max(Some(now + wait));
        self.last_small = false;
        self.softened = false;
    }

    pub(super) fn sent(&mut self, bytes: usize, now: Instant) {
        self.jpeg_key = None;
        let Some(p) = self.profile else { return };
        let budget = self.delivery.budget(p, now);
        let cost = Duration::from_secs_f64(bytes as f64 / budget);
        let debt = self.outstanding(now);
        let interval = Duration::from_secs_f64(1. / f64::from(p.fps.max(1)));

        // Allow one immediate follow-up after an isolated large packet. Pay
        // back outstanding time gradually on later large frames. Small updates
        // pay their own cost and retire debt in the unused part of each tick.
        let mut wait = if self.next.is_none() || (self.last_small && debt.is_zero()) {
            cost.min(interval)
        } else if cost <= interval {
            cost
        } else {
            cost + debt.min(cost / 4)
        };
        self.last_small = cost <= interval;
        if p.mbps == 0 {
            // A softened stream can hit the frame cap just short of the
            // 10% headroom required for a quality recovery. In that band
            // allow a probe even though individual frames are now on time.
            let detail_limited = self.penalty > 0 && cost >= interval.mul_f64(0.9);
            self.delivery
                .sent(bytes, !self.last_small || detail_limited, false);
        }
        let mut total = debt + cost;
        if p.mbps == 0 {
            total = total.min(AUTO_WAIT * 2);
            wait = wait.min(AUTO_WAIT);
        }
        self.paid_at = Some(now + total);
        self.next = Some(now + wait);
        self.softened = self.penalty > 0;
        // Do not lower quality after a solitary screen change. Recover more
        // gradually than we reduce it to avoid frequent reference changes.
        if cost > interval * 2 {
            self.light = 0;
            if p.auto {
                self.heavy += 1;
                if self.heavy >= 3 {
                    self.penalty = (self.penalty + 8).min(32);
                    self.heavy = 0;
                }
            }
        } else if cost < interval.mul_f64(0.9) {
            self.heavy = 0;
            self.light += 1;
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

    #[cfg(windows)]
    #[test]
    fn idr_sample_requires_fresh_regular_motion_after_a_reset() {
        let mut r = Rate::default();
        let p = Profile {
            height: 540,
            ..Default::default()
        };
        let t = Instant::now();
        let sec = Duration::from_secs(1);
        r.plan(p, t, false);
        assert!(r.video_sample(p, t).is_none());
        for i in 0..10 {
            r.video_sent(15_000, t + Duration::from_millis(i * 100));
        }
        let now = t + sec;
        r.feedback(1200, 10, 10, 8, now);
        assert_eq!(r.video_sample(p, now), Some(150_000));
        assert_eq!(r.video_sample(p, now + sec), Some(150_000));
        assert!(r.video_sample(p, now + sec * 2).is_none());
        assert!(r.video_sample(Profile { mbps: 1, ..p }, now).is_none());
        r.feedback(1200, 10, 10, 8, now + sec);
        assert!(r.video_sample(p, now + sec).is_none());
        r.plan(p, now + sec, true);
        assert!(r.video_sample(p, now + sec).is_none());
    }

    fn delayed_key(start: Instant, p: Profile, report: bool, ack: bool) -> Rate {
        let mut r = Rate::default();
        r.plan(p, start, false);
        if report {
            r.feedback(0, 0, 0, 0, start);
        }
        if ack {
            r.confirm(6, start);
        }
        r.penalty = 32;
        r.sent(144_000, start);
        r.key_sent(7, start);
        r
    }

    #[test]
    fn slow_key_preserves_motion_quality_until_the_matching_ack() {
        let t = Instant::now();
        let p = Profile::default();
        let mut r = delayed_key(t, p, true, true);
        let ms = Duration::from_millis;
        r.confirm(5, t + ms(200));
        for i in 0..33 {
            let now = t + ms(330 + 45 * i);
            if i == 15 {
                r.feedback(1152, 1, 1, 8, now);
            }
            assert_eq!(r.plan(p, now, false), (ms(45), 40, false));
        }
        // An ACK reopens capture without a two-picture budget probe.
        r.confirm(7, t + ms(1780));
        assert_eq!(r.plan(p, t + ms(1815), false), (ms(0), 40, false));
        // If the desktop really is still, allow exactly one sharp repair.
        assert_eq!(r.plan(p, t + ms(2600), false), (ms(0), 72, true));
        r.sent(200_000, t + ms(2600));
        r.key_sent(8, t + ms(2600));
        assert_eq!(r.plan(p, t + ms(4300), false), (ms(0), 72, false));
    }

    #[test]
    fn missing_feedback_or_ack_cannot_leave_a_stalled_key() {
        let t = Instant::now();
        let p = Profile::default();
        let ms = Duration::from_millis;
        for (report, ack, mbps) in [(true, false, 0), (false, true, 0), (true, true, 3)] {
            let r = delayed_key(t, Profile { mbps, ..p }, report, ack);
            assert!(!r.key_in_flight(t + ms(330)));
        }
        let r = delayed_key(t, p, true, true);
        assert!(r.key_in_flight(t + ms(330)));
        assert!(!r.key_in_flight(t + ms(1800)));
        let mut r = delayed_key(t, p, true, true);
        for second in 1..=2 {
            r.feedback(0, 0, 0, 0, t + Duration::from_secs(second));
        }
        assert!(r.key_in_flight(t + ms(2300)));
        assert!(!r.key_in_flight(t + ms(2400)));
        r.sent(144_000, t + ms(3100));
        r.key_sent(8, t + ms(3100));
        assert!(!r.key_in_flight(t + ms(3430)));
    }

    #[test]
    fn missing_key_ack_cannot_stall_a_fast_stream() {
        let t = Instant::now();
        let p = Profile::default();
        let mut r = delayed_key(t, p, true, true);
        let ms = Duration::from_millis;
        r.feedback(3456, 3, 3, 7, t + ms(1000));
        r.confirm(9, t + ms(1700));
        r.sent(144_000, t + ms(1800));
        r.key_sent(10, t + ms(1800));
        assert!(!r.key_in_flight(t + ms(2150)));
    }

    #[test]
    fn replacement_patch_video_and_direct_route_clear_the_key() {
        let t = Instant::now();
        let p = Profile::default();
        let ms = Duration::from_millis;
        for case in 0..3 {
            let mut r = delayed_key(t, p, true, true);
            match case {
                0 => r.sent(768, t + ms(50)),
                1 => r.video_sent(9000, t + ms(50)),
                _ => {
                    r.plan(p, t + ms(50), true);
                }
            }
            assert!(!r.key_in_flight(t + ms(330)));
        }
        let mut r = delayed_key(t, p, true, true);
        r.sent(144_000, t + ms(50));
        r.key_sent(8, t + ms(50));
        r.confirm(7, t + ms(200));
        assert!(r.key_in_flight(t + ms(380)));
        r.confirm(8, t + ms(390));
        assert!(!r.key_in_flight(t + ms(400)));
    }

    fn traffic(p: Profile, direct: bool, sizes: &[usize]) -> f64 {
        let mut rate = Rate::default();
        let start = Instant::now();
        let mut now = start;
        let interval = Duration::from_secs_f64(1. / f64::from(p.fps));
        let mut total = 0;
        let mut count = 0;
        while now.duration_since(start) < Duration::from_secs(60) {
            let (delay, quality, refresh) = rate.plan(p, now, direct);
            assert_eq!(quality, p.quality);
            assert!(!refresh);
            if delay.is_zero() {
                let bytes = sizes[count % sizes.len()];
                rate.sent(bytes, now);
                total += bytes;
                count += 1;
                now += interval;
            } else {
                now += delay;
            }
        }
        total as f64 * 8. / 60_000_000.
    }

    #[test]
    fn large_picture_is_repaid_in_steps_with_bounded_credit() {
        let ms = Duration::from_millis;
        assert_eq!(video_delay(ms(55)), Duration::ZERO);
        assert_eq!(video_delay(ms(80)), ms(20));
        assert_eq!(video_delay(ms(260)), ms(48));
        assert_eq!(video_delay(ms(640)), ms(280));
        let mut r = Rate::default();
        let p = Profile {
            mbps: 4,
            fps: 60,
            ..Profile::default()
        };
        let start = Instant::now();
        let mut now = start;
        let mut bytes = 0;
        for i in 0..1000 {
            now += r.plan(p, now, false).0;
            let size = if i % 20 == 0 { 180_000 } else { 7500 };
            r.video_sent(size, now);
            bytes += size;
            now += Duration::from_millis(16);
        }
        let charged = Duration::from_secs_f64(bytes as f64 / 500_000.);
        assert!(now.duration_since(start) + ms(360) >= charged);
    }
    #[test]
    fn video_charges_bursts_once_and_observes_a_manual_limit() {
        let p = Profile {
            fps: 60,
            mbps: 4,
            ..Default::default()
        };
        let mut r = Rate::default();
        let start = Instant::now();
        let mut now = start;
        let mut bytes = 0;
        for i in 0..600 {
            let wait = r.plan(p, now, false).0;
            now += wait;
            assert!(!r.early(p, now));
            let size = if i % 5 == 0 { 34_000 } else { 4_000 };
            r.video_sent(size, now);
            bytes += size;
            if i == 0 {
                assert!(r.early(p, now));
                assert!(!r.early(p, now + Duration::from_millis(16)));
            }
            now += Duration::from_secs_f64(1. / 60.);
        }
        let mbps = bytes as f64 * 8. / now.duration_since(start).as_secs_f64() / 1e6;
        assert!((3.9..4.05).contains(&mbps), "{mbps}");
    }

    #[test]
    fn relay_estimates_a_pixel_budget_when_the_target_is_automatic() {
        for (height, low, high) in [(720, 2., 4.), (1080, 5., 9.)] {
            let p = Profile {
                height,
                auto: false,
                ..Profile::default()
            };
            let mbps = traffic(p, false, &[64_000]);
            assert!((low..high).contains(&mbps), "{height}p {mbps} Mbps");
        }
    }

    #[test]
    fn selected_target_applies_to_both_paths_even_for_expensive_frames() {
        for direct in [false, true] {
            for target in [1, 3, 8, 16] {
                let p = Profile {
                    height: 2160,
                    quality: 95,
                    fps: 60,
                    auto: false,
                    mbps: target,
                };
                for sizes in [
                    &[256_000][..],
                    &[200_000, 1_000],
                    &[83_000, 14_000, 246_000, 2000],
                ] {
                    let mbps = traffic(p, direct, sizes);
                    let expected = f64::from(target);
                    // Allow one in-flight frame and the last frame of a burst.
                    assert!(
                        mbps <= expected + 2. * 256_000. * 8. / 60e6,
                        "{mbps} > {target}"
                    );
                    assert!(mbps >= expected * 0.91, "{mbps} < {target}");
                }
            }
        }
    }

    #[test]
    fn full_frame_then_pointer_updates_obey_the_requested_cadence() {
        let p = Profile {
            fps: 60,
            mbps: 3,
            ..Profile::default()
        };
        let mut now = Instant::now();
        let mut rate = Rate::default();
        for bytes in [256_000, 1_300, 1_100, 1_200, 1_400, 2_000, 1_300] {
            assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality, false));
            rate.sent(bytes, now);
            now += Duration::from_secs_f64(1. / 60.);
        }
        // The key frame wasn't free. Another big one needs to be paced.
        rate.sent(256_000, now);
        assert!(rate.plan(p, now, false).0 > Duration::from_millis(680));
    }

    #[test]
    fn leaving_relay_and_changing_target_clear_outstanding_work() {
        let p = Profile::default();
        let now = Instant::now();
        let mut rate = Rate::default();
        rate.plan(p, now, false);
        rate.sent(1 << 20, now);
        rate.sent(1 << 20, now);
        assert_eq!(rate.plan(p, now, false).0, AUTO_WAIT);
        assert_eq!(rate.plan(p, now, true), (Duration::ZERO, p.quality, false));
        rate.sent(1 << 20, now);
        assert_eq!(rate.plan(p, now, true), (Duration::ZERO, p.quality, false));
        let manual = Profile { mbps: 3, ..p };
        rate.plan(manual, now, true);
        rate.sent(1 << 20, now);
        assert_eq!(
            rate.plan(Profile { mbps: 8, ..manual }, now, true).0,
            Duration::ZERO
        );
    }

    #[test]
    fn idle_text_gets_one_sharp_repair_after_sustained_motion() {
        let mut now = Instant::now();
        let p = Profile::default();
        let mut rate = Rate::default();
        for _ in 0..3 {
            assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality, false));
            rate.sent(100_000, now);
            now += Duration::from_millis(125);
        }
        assert_eq!(
            rate.plan(p, now, false),
            (Duration::ZERO, p.quality - 8, false)
        );
        rate.sent(800, now);
        now += Duration::from_secs(1);
        assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality, true));
        assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality, false));
        rate.sent(200_000, now);
        now += Duration::from_secs(4);
        assert_eq!(rate.plan(p, now, false), (Duration::ZERO, p.quality, false));
    }
}
