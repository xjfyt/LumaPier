//! A low-frequency controller for whole-frame delivery. Feedback describes
//! completed messages, so this cannot infer packet loss or one-way delay.
//! Compare each report with bytes admitted locally over the same interval
//! and require a trend before changing the budget.
use super::{AUTO_WAIT, Duration, Instant, Profile, bytes_per_second};

const EXPIRE: Duration = Duration::from_secs(3);
const REPEATED_CUT: Duration = Duration::from_secs(15);
const RAISE_GUARD: Duration = Duration::from_secs(20);
const COLLAPSE_RATIO: f64 = 0.35;
const FLOOR: f64 = 600_000. / 8.;
const CEILING: f64 = 25_000_000. / 8.;

#[derive(Default)]
struct Window {
    bytes: u64,
    frames: u32,
    limited: u32,
    video: u32,
    largest: u64,
}

// A newer JPEG may permanently replace a queued picture at the relay.
// Compare complete groups of reports before retiring that old deficit.
// Allow one picture to cross a clock boundary, but never carry a fresh
// shortfall for more than four reports or across a pause.
#[derive(Default)]
struct JpegProgress {
    missing: i64,
    undecoded: i64,
    offered: f64,
    delivered: f64,
    reports: u8,
    matches: u8,
    varied: bool,
}

impl JpegProgress {
    fn settled(&mut self, sent: &Window, received: u16, decoded: u16, delivered: f64) -> bool {
        self.missing += i64::from(sent.frames) - i64::from(received);
        self.undecoded += i64::from(sent.frames) - i64::from(decoded);
        self.offered += sent.bytes as f64;
        self.delivered += delivered;
        self.reports += 1;
        // Near-constant packet sizes can make a queue of older pictures
        // look current. Require twice as much evidence unless at least
        // one report has a JPEG more than 2% above its mean size.
        self.varied |= sent.largest * u64::from(sent.frames) * 100 > sent.bytes * 102;
        if self.missing == 0 && self.undecoded == 0 {
            // A delayed stream can also deliver the right frame count.
            // Require a tighter byte match than for ordinary probing.
            let matched = (self.offered - self.delivered).abs() <= self.offered * 0.01;
            let count = self.matches + 1;
            let varied = self.varied;
            *self = Self::default();
            if matched {
                let required = if varied { 8 } else { 16 };
                if count >= required {
                    return true;
                }
                self.matches = count;
                self.varied = varied;
            }
        } else if self.reports >= 4 || self.missing.abs() > 1 || self.undecoded.abs() > 1 {
            *self = Self::default();
        }
        false
    }
}

#[derive(Default)]
pub(super) struct Delivery {
    start: Option<Instant>,
    sent: Window,
    #[cfg(all(windows, any(test, feature = "office-observer")))]
    pub(super) video_sample: Option<(Instant, u32)>,
    target: Option<f64>,
    slow: u8,
    healthy: u8,
    last_cut: Option<Instant>,
    video_raises: Option<u8>,
    peak_video: usize,
    retry: Option<Instant>,
    skip_report: bool,
    drain_until: Option<Instant>,
    // Track missing JPEGs only after low-cadence recovery starts. A one-frame
    // offset is normal when the sender and viewer sample on different clocks.
    jpeg_lag: Option<u32>,
    jpeg_progress: JpegProgress,
}

impl Delivery {
    // One estimate can cover several reports already in transit. Wait
    // longer to probe again when the previous increase hit the same cap.
    fn reduce(&mut self, now: Instant, target: f64, video: bool) {
        self.target = Some(target.max(FLOOR));
        self.slow = 0;
        self.healthy = 0;
        self.video_raises = video.then_some(0);
        self.peak_video = 0;
        if video {
            let repeated = self
                .last_cut
                .is_some_and(|at| now.saturating_duration_since(at) < REPEATED_CUT);
            self.last_cut = Some(now);
            self.retry = Some(now + Duration::from_secs(if repeated { 10 } else { 5 }));
        }
    }

    // Two 20% increases exceed the encoder's 4/3 restart threshold.
    // A restart can stall delivery even on a moderate link if a single
    // frame has already cost more than a full pacing interval. Count the
    // next healthy report as the first of two again while transit remains
    // slow. Measure the deadline from the cut, independent of backlog.
    pub(super) fn defer_video_raise(&mut self, p: Profile, now: Instant) {
        if self.video_raises == Some(1)
            && self.sent.video > 0
            && self.sent.video * 4 >= self.sent.frames * 3
            && self.target.is_some_and(|rate| {
                let baseline = bytes_per_second(p);
                rate < baseline
                    && (rate <= baseline * COLLAPSE_RATIO
                        || self.peak_video as f64 > rate * AUTO_WAIT.as_secs_f64())
            })
            && self
                .last_cut
                .is_some_and(|cut| now.saturating_duration_since(cut) < RAISE_GUARD)
        {
            self.healthy = 0;
        }
    }

    pub(super) fn pressure(&mut self, p: Profile, kbps: u32, offered_kbps: u32, now: Instant) {
        let current = self.budget(p, now);
        // Apply the same activity test as the ordinary report. Sparse
        // updates cannot measure capacity even when their echoes slow down.
        if f64::from(offered_kbps) * 125. < (current * 0.45).max(FLOOR * 0.5) {
            return;
        }
        let estimate = f64::from(kbps) * 125.;
        let age = self.last_cut.map(|t| now.saturating_duration_since(t));
        // A one-second report received just before the frame sample can
        // still contain mostly fast traffic. Correct that one estimate
        // without counting another failed probe or extending its hold.
        let correction = !self.skip_report
            && self.start == self.last_cut
            && age.is_some_and(|d| d < Duration::from_millis(300))
            && estimate < current * 0.5;
        if kbps != 0
            && estimate < current * 0.85
            && self.start.is_some()
            && (correction || age.is_none_or(|d| d >= Duration::from_secs(2)))
        {
            let target = (estimate * 0.9).max(current * 0.14);
            if correction {
                self.target = Some(target.max(FLOOR));
            } else {
                self.reduce(now, target, true);
            }
            if target < current * 0.6 {
                self.backlog(now);
            }
            // The next report straddles this cut even if most of its
            // interval is still ahead. A probe isn't a feedback report
            // and must not extend the estimate's expiry.
            self.skip_report = true;
            self.sent = Window::default();
        }
    }

    // A sender can match a saturated path indefinitely while several
    // seconds of old pictures remain queued. Charge extra capture time
    // while recent probes still see that queue. Never retune the device
    // for this short-lived reservation.
    pub(super) fn backlog(&mut self, now: Instant) {
        if self
            .start
            .is_some_and(|at| now.saturating_duration_since(at) < EXPIRE)
            && self
                .last_cut
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(12))
        {
            self.drain_until = Some(now + Duration::from_millis(950));
            self.retry = self.retry.max(Some(now + Duration::from_secs(2)));
            self.healthy = 0;
        }
    }

    pub(super) fn draining(&self, now: Instant) -> bool {
        self.drain_until.is_some_and(|until| now < until)
    }

    // A prompt ACK for the latest numbered JPEG retires only earlier
    // missing JPEGs. It is not a rate sample or a video acknowledgement.
    pub(super) fn confirm_jpeg(&mut self) {
        if let Some(lag) = &mut self.jpeg_lag {
            *lag = 0;
        }
    }

    pub(super) fn resume(&mut self, now: Instant) {
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        {
            self.video_sample = None;
        }
        self.jpeg_lag = None;
        self.jpeg_progress = JpegProgress::default();
        self.drain_until = None;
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

    pub(super) fn sent(&mut self, bytes: usize, limited: bool, video: bool) {
        // If feedback is absent, stop accounting after expiry. The next
        // report starts a new window rather than averaging across the gap.
        if self.start.is_some() {
            self.sent.bytes += bytes as u64;
            self.sent.frames += 1;
            self.sent.limited += u32::from(limited);
            self.sent.video += u32::from(video);
            if video {
                self.peak_video = self.peak_video.max(bytes);
            }
            self.sent.largest = self.sent.largest.max(bytes as u64);
        }
    }

    // True only for a sudden video collapse where the first report
    // likely mixes fast and slow pictures. Let the pacer drain briefly.
    pub(super) fn observe(
        &mut self,
        p: Profile,
        kbps: u32,
        received: u16,
        decoded: u16,
        decode_ms: u16,
        now: Instant,
    ) -> bool {
        let budget = self.budget(p, now);
        let Some(prev) = self.start.replace(now) else {
            return false;
        };
        let elapsed = now.saturating_duration_since(prev).as_secs_f64();
        let sent = std::mem::take(&mut self.sent);
        let regular = !std::mem::take(&mut self.skip_report) && (0.65..=1.65).contains(&elapsed);
        let baseline = bytes_per_second(p);
        let paced_jpeg = regular
            && sent.video == 0
            && sent.limited == sent.frames
            && (2..=8).contains(&sent.frames);
        // A 330 ms pacing cap plus encode time gives alternating two- and
        // three-picture reports. Track any accumulating deficit through the
        // first faster windows too, so isolated good reports cannot hide it.
        let recovering_jpeg = paced_jpeg && sent.frames <= 4 && budget < baseline;
        self.jpeg_lag = (paced_jpeg && (recovering_jpeg || self.jpeg_lag.is_some())).then(|| {
            (self.jpeg_lag.unwrap_or(0) + sent.frames)
                .saturating_sub(u32::from(received))
                .min(3)
        });
        let offered = sent.bytes as f64 / elapsed.max(0.01);
        let delivered = f64::from(kbps) * 125.;
        // This observation never drives the ordinary rate controller. Exclude
        // quiet desktops, mixed windows, bursts draining previous pictures and
        // slow decoders. A new unusable report invalidates the previous sample.
        #[cfg(all(windows, any(test, feature = "office-observer")))]
        {
            self.video_sample = (regular
                && sent.frames >= 5
                && sent.video == sent.frames
                && received >= 5
                && u32::from(decoded) * 10 >= u32::from(received) * 9
                && offered >= budget * 0.45
                && (FLOOR..=CEILING).contains(&delivered)
                && delivered <= offered * 1.2)
                .then_some((now, delivered as u32));
        }
        if self.jpeg_lag.is_some_and(|lag| lag >= 2) && budget < baseline {
            if self
                .jpeg_progress
                .settled(&sent, received, decoded, delivered * elapsed)
            {
                self.jpeg_lag = Some(0);
            }
        } else {
            self.jpeg_progress = JpegProgress::default();
        }
        let lagging = self.jpeg_lag.is_some_and(|lag| lag >= 2);
        let verified_jpeg = recovering_jpeg
            && u32::from(received) == sent.frames
            && decoded == received
            && (offered * 0.95..=offered * 1.05).contains(&delivered);
        if !regular || (sent.frames < 3 && !verified_jpeg) {
            self.slow = 0;
            self.healthy = 0;
            return false;
        }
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
            // A large simultaneous deficit in frame count and bytes on a
            // steady video stream costs another second of backlog if we
            // wait. Exclude isolated keys and mixed JPEG/video windows.
            let collapse = sent.frames >= 12
                && sent.video == sent.frames
                && sent.largest * 4 <= sent.bytes
                && received >= 3
                && u32::from(received) * 4 < sent.frames * 3
                && delivered < offered * 0.7;
            if self.slow >= 2 || collapse || lagging {
                // Leave headroom to drain the queue. Bound each step in
                // case the clocks straddle different large frames.
                let fraction = if busy {
                    f64::from(decoded) / f64::from(received)
                } else {
                    1.
                };
                let lower = if collapse { COLLAPSE_RATIO } else { 0.5 };
                self.reduce(
                    now,
                    (delivered * fraction * 0.9).clamp(budget * lower, budget * 0.85),
                    sent.video * 4 >= sent.frames * 3,
                );
                return collapse;
            }
        } else {
            self.slow = 0;
            let paced = offered >= budget * 0.8 && sent.limited * 4 >= sent.frames;
            // A constrained AVC encoder targets 90% of the estimate. It
            // can run at full cadence with no pacer waits. Let the budget
            // grow in steps even between encoder changes, but only toward
            // the ordinary initial path budget.
            let recovering =
                budget < baseline && sent.video * 4 >= sent.frames * 3 && offered >= budget * 0.5;
            if !lagging
                && (paced || recovering || (verified_jpeg && offered >= budget * 0.65))
                && self.retry.is_none_or(|at| now >= at)
                && delivered >= offered * 0.95
                && u32::from(received) * 10 >= sent.frames * 9
                && u32::from(decoded) * 10 >= u32::from(received) * 9
            {
                self.healthy += 1;
                if self.healthy >= 2 {
                    let max = if paced {
                        (baseline * 3.).min(CEILING)
                    } else {
                        baseline
                    };
                    // The soft minimum cadence can already deliver many times
                    // the stale budget. Reclaim only measured capacity and
                    // never use that shortcut above the starting budget.
                    let proven = if verified_jpeg {
                        (offered.min(delivered) * 0.9).min(baseline)
                    } else {
                        0.
                    };
                    self.target = Some((budget * 1.2).max(proven).min(max));
                    if recovering {
                        self.video_raises = self.video_raises.map(|n| n.saturating_add(1));
                    }
                    self.healthy = 0;
                }
            } else {
                self.healthy = 0;
            }
        }
        false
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
    fn frame_progress_reacts_before_the_report_but_never_overrides_manual_or_lan() {
        for (direct, mbps) in [(true, 0), (false, 4), (false, 0)] {
            let t = Instant::now();
            let p = Profile {
                mbps,
                ..Profile::default()
            };
            let mut rate = Rate::default();
            rate.plan(p, t, direct);
            for n in 0..12 {
                rate.video_sent(20_000, t + Duration::from_millis(n * 33));
            }
            rate.pressure(1100, 4800, t + Duration::from_millis(400));
            rate.pressure(500, 4800, t + Duration::from_millis(600));
            rate.feedback(900, 7, 7, 5, t + Duration::from_secs(1));
            if direct || mbps != 0 {
                assert!(rate.delivery.target.is_none());
            } else {
                assert_eq!(rate.delivery.target, Some(123_750.));
                assert_eq!(rate.delivery.slow, 0);
            }
        }
    }

    #[test]
    fn sparse_video_with_delayed_echoes_does_not_cap_the_next_scroll() {
        let p = Profile::default();
        let t = Instant::now();
        let mut d = Delivery::default();
        d.resume(t);
        for n in 0..3 {
            d.pressure(p, 150, 242, t + Duration::from_millis(535 + n * 265));
        }
        assert!(d.target.is_none());
        assert!(!d.skip_report);
        assert!(!d.draining(t + Duration::from_millis(1100)));
        d.pressure(p, 1100, 4850, t + Duration::from_millis(1400));
        assert_eq!(d.target, Some(123_750.));
    }

    #[test]
    fn corroborated_activity_can_cross_the_gate_without_raising_delivery() {
        // The matched frames in a scroll spanned an encoder pause. The
        // activity estimate can change, but the 1047 kbps delivery sample
        // and the 14% floor on the first reduction must remain unchanged.
        let p = Profile::default();
        let t = Instant::now();
        let current = 855_360.;
        for (offered, accepted) in [(2555, false), (3079, false), (3080, true), (3406, true)] {
            let mut d = Delivery::default();
            d.resume(t);
            d.target = Some(current);
            let at = t + Duration::from_millis(590);
            d.pressure(p, 1047, offered, at);
            assert_eq!(d.skip_report, accepted);
            assert_eq!(d.draining(at), accepted);
            assert_eq!(
                d.budget(p, at),
                if accepted { current * 0.14 } else { current }
            );
        }
    }

    #[test]
    fn pressure_skips_one_mixed_report_without_extending_feedback_lifetime() {
        let p = Profile::default();
        let t = Instant::now();
        let mut d = Delivery::default();
        d.resume(t);
        d.pressure(p, 1600, 4900, t + Duration::from_millis(175));
        let after_cut = d.target;
        assert_eq!(after_cut, Some(180_000.));
        for second in 1..=2 {
            for _ in 0..24 {
                d.sent(7000, false, true);
            }
            d.observe(p, 500, 9, 9, 5, t + Duration::from_secs(second));
            assert_eq!(d.target == after_cut, second == 1);
        }

        let mut silent = Delivery::default();
        silent.resume(t);
        silent.pressure(p, 1600, 4900, t + Duration::from_secs(2));
        assert_eq!(silent.budget(p, t + EXPIRE), bytes_per_second(p));
    }

    #[test]
    fn fast_sample_can_correct_a_just_received_mixed_rate_report() {
        let t = Instant::now();
        let p = Profile::default();
        let mut mixed = Delivery::default();
        mixed.resume(t);
        for _ in 0..30 {
            mixed.sent(23_000, false, true);
        }
        let report = t + Duration::from_secs(1);
        mixed.observe(p, 3500, 19, 19, 5, report);
        let retry = mixed.retry;
        assert_eq!(mixed.target, Some(393_750.));
        mixed.pressure(p, 960, 5200, report + Duration::from_millis(85));
        assert_eq!(mixed.target, Some(108_000.));
        assert_eq!(mixed.retry, retry);

        mixed.pressure(p, 300, 5200, report + Duration::from_millis(120));
        assert_eq!(mixed.target, Some(108_000.));
    }

    #[test]
    fn a_collapsing_stream_waits_for_a_finer_estimate_before_retuning() {
        let mut rate = Rate::default();
        let p = Profile::default();
        let start = Instant::now();
        rate.plan(p, start, false);
        for n in 0..30 {
            rate.video_sent(23_000, start + Duration::from_millis(n * 33));
        }
        let end = start + Duration::from_secs(1);
        let encoding = end - Duration::from_millis(7);
        assert!(!rate.early(p, encoding));
        rate.feedback(3544, 19, 19, 7, end);
        assert!(rate.early(p, end + Duration::from_millis(10)));
        // This P-frame was admitted before the report, but finishes
        // afterwards and is charged from its admission time.
        rate.video_sent(23_000, encoding);
        rate.pressure(982, 5200, end + Duration::from_millis(84));
        assert!(rate.early(p, end + Duration::from_millis(199)));
        let next = end + Duration::from_millis(200);
        assert_eq!(rate.plan(p, next, false).0, Duration::ZERO);
        assert_eq!(rate.delivery.budget(p, next), 110_475.);
    }

    #[test]
    fn queued_video_pays_down_debt_without_retuning_or_extending_stale_reports() {
        let p = Profile::default();
        let mut rate = Rate::default();
        let t = Instant::now();
        rate.plan(p, t, false);
        rate.backlog(t);
        assert!(!rate.delivery.draining(t));
        rate.pressure(1000, 5200, t);
        let target = rate.delivery.budget(p, t);
        let later = t + Duration::from_millis(750);
        rate.backlog(later);
        let next = t + Duration::from_secs(1);
        assert!(rate.delivery.draining(next));
        assert_eq!(rate.delivery.budget(p, next), target);
        rate.video_sent(11250, next);
        assert!(rate.plan(p, next, false).0 >= Duration::from_millis(90));
        let clear = next + Duration::from_secs(1);
        assert!(!rate.delivery.draining(clear));
        assert_eq!(rate.delivery.budget(p, clear), target);
        rate.backlog(t + EXPIRE);
        assert_eq!(rate.delivery.budget(p, t + EXPIRE), bytes_per_second(p));
        assert!(!rate.delivery.draining(t + EXPIRE));
    }

    #[test]
    fn only_a_steady_video_deficit_cuts_the_first_window() {
        let p = Profile::default();
        let start = Instant::now();
        let end = start + Duration::from_secs(1);
        let baseline = bytes_per_second(p);
        for (first, video, received, cut) in [
            (21_000, true, 15, true),
            (21_000, false, 15, false),
            (250_000, true, 15, false),
            (21_000, true, 27, false),
            (21_000, true, 1, false),
        ] {
            let mut d = Delivery::default();
            d.resume(start);
            d.sent(first, false, video);
            for _ in 1..30 {
                d.sent(21_000, false, true);
            }
            d.observe(p, 2600, received, received, 4, end);
            let expected = if cut { baseline * 0.35 } else { baseline };
            assert_eq!(d.budget(p, end), expected);
        }
    }

    #[test]
    fn a_slow_path_only_delays_the_second_video_raise_after_a_cut() {
        let p = Profile::default();
        let t = Instant::now();
        for (slow_through, second_raise) in [(0, 8), (8, 9), (30, 20)] {
            let mut rate = Rate::default();
            rate.plan(p, t, false);
            rate.delivery.resume(t);
            rate.delivery.reduce(t, 120_000., true);
            for second in 1..=second_raise {
                // 30 packets of 4 kB, paced at 960 kbps, plus full reports.
                for _ in 0..30 {
                    rate.delivery.sent(4000, false, true);
                }
                let now = t + Duration::from_secs(second);
                if second <= slow_through {
                    rate.defer_video_raise(now);
                }
                rate.feedback(960, 30, 30, 5, now);
                let expected = if second < 6 {
                    120_000.
                } else if second < second_raise {
                    144_000.
                } else {
                    172_800.
                };
                assert_eq!(rate.delivery.budget(p, now), expected, "second {second}");
            }
        }
    }

    #[test]
    fn transit_delay_does_not_block_a_further_cut_or_a_jpeg_report() {
        let p = Profile::default();
        let t = Instant::now();
        let mut d = Delivery::default();
        d.resume(t);
        d.reduce(t, 150_000., true);
        d.video_raises = Some(1);
        d.healthy = 1;
        d.sent(120_000, true, false);
        d.defer_video_raise(p, t);
        assert_eq!(d.healthy, 1);
        d.sent = Window::default();
        for _ in 0..30 {
            d.sent(5000, false, true);
        }
        let now = t + Duration::from_secs(1);
        d.defer_video_raise(p, now);
        assert!(d.observe(p, 500, 12, 12, 5, now));
        assert_eq!(d.video_raises, Some(0));
        assert_eq!(d.budget(p, now), FLOOR);
    }

    #[test]
    fn advisory_delay_cannot_move_its_deadline_or_delay_a_moderate_cut_with_small_frames() {
        let p = Profile::default();
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let mut d = Delivery::default();
        d.resume(t);
        d.reduce(t, 120_000., true);
        d.start = Some(at(11));
        d.backlog(at(11));
        assert_eq!(d.retry, Some(at(13)));
        d.video_raises = Some(1);
        d.sent(6000, false, true);
        d.healthy = 1;
        d.defer_video_raise(p, at(19));
        assert_eq!(d.healthy, 0);
        d.healthy = 1;
        d.defer_video_raise(p, at(20));
        assert_eq!(d.healthy, 1);
        d.reduce(at(21), bytes_per_second(p) * 0.4, true);
        d.video_raises = Some(1);
        d.healthy = 1;
        d.defer_video_raise(p, at(28));
        assert_eq!(d.healthy, 1);
        d.reduce(at(29), 120_000., false);
        assert!(d.video_raises.is_none());
    }

    #[test]
    fn only_video_since_the_last_cut_counts_toward_the_single_frame_cost() {
        let p = Profile::default();
        let t = Instant::now();
        let mut d = Delivery::default();
        d.resume(t);
        d.sent(280_000, true, true);
        d.reduce(t, 400_000., true);
        d.video_raises = Some(1);
        d.healthy = 1;
        d.sent(300_000, true, false);
        for _ in 0..12 {
            d.sent(8000, false, true);
        }
        d.sent(132_000, true, true);
        d.defer_video_raise(p, t);
        assert_eq!(d.healthy, 1, "exactly 330 ms is allowed");
        d.sent(132_001, true, true);
        d.defer_video_raise(p, t);
        assert_eq!(d.healthy, 0);
        d.healthy = 1;
        d.video_raises = Some(2);
        d.defer_video_raise(p, t);
        assert_eq!(d.healthy, 1);
        d.reduce(t, 390_000., true);
        assert_eq!(d.peak_video, 0);
    }

    #[test]
    fn budget_capped_video_can_recover_without_pacer_waits() {
        let p = Profile::default();
        let mut rate = Rate::default();
        let mut now = Instant::now();
        rate.plan(p, now, false);
        let low = 250_000.; // 2 Mbps
        rate.delivery.target = Some(low);
        // A worker tuned for 1.8 Mbps may stay there for three probes.
        // A sparse stream, JPEGs and decode deficits must not probe.
        for (bytes, video, decoded) in [
            (1_000, true, 30),
            (7_500, false, 30),
            (7_500, true, 24),
            (7_500, true, 30),
        ] {
            for _ in 0..6 {
                for i in 0..30 {
                    let at = now + Duration::from_secs_f64(f64::from(i) / 30.);
                    assert_eq!(rate.plan(p, at, false).0, Duration::ZERO);
                    if video {
                        rate.video_sent(bytes, at);
                    } else {
                        rate.sent(bytes, at);
                    }
                }
                now += Duration::from_secs(1);
                rate.feedback((bytes * 30 / 125) as u32, 30, decoded, 5, now);
            }
            let budget = rate.delivery.budget(p, now);
            if bytes == 7_500 && video && decoded == 30 {
                assert!(budget > low * 1.5 && budget <= bytes_per_second(p));
            } else {
                assert_eq!(budget, low);
            }
        }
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
    fn only_a_prompt_latest_key_ack_retires_the_jpeg_deficit() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        for (id, age, replaced, expected) in [
            (7, 169, false, 0),
            (7, 170, false, 3),
            (6, 20, false, 3),
            (7, 20, true, 3),
        ] {
            let mut r = Rate::default();
            r.plan(Profile::default(), t, false);
            r.penalty = 32;
            r.sent(144_000, t);
            r.key_sent(7, t);
            if replaced {
                r.sent(900, t + ms(10));
            }
            r.delivery.jpeg_lag = Some(3);
            r.delivery.target = Some(FLOOR);
            r.delivery.retry = Some(t + ms(500));
            r.delivery.sent(8000, true, true);
            let paid = r.paid_at;
            r.confirm(id, t + ms(age));
            assert_eq!(r.delivery.jpeg_lag, Some(expected));
            assert_eq!(r.delivery.target, Some(FLOOR));
            assert_eq!(r.delivery.retry, Some(t + ms(500)));
            assert_eq!(r.delivery.sent.video, 1);
            assert_eq!(r.paid_at, paid);
        }
    }

    #[test]
    fn paced_jpegs_recover_across_two_and_three_picture_reports() {
        let p = Profile::default();
        let mut now = Instant::now();
        let mut d = Delivery::default();
        d.resume(now);
        d.target = Some(FLOOR);
        // G1 after relay recovery: ~144 kB pictures, 330 ms minimum wait
        // plus capture and encode. Every picture arrives and decodes.
        for n in [3, 2, 3, 3, 3, 2, 3, 3] {
            for _ in 0..n {
                d.sent(144_000, true, false);
            }
            now += Duration::from_secs(1);
            d.observe(p, u32::from(n) * 1152, n, n, 7, now);
        }
        let recovered = d.budget(p, now);
        assert!(recovered > 144_000. / 0.33 && recovered <= bytes_per_second(p));

        // Two deficits separated by a good window can otherwise grow a
        // queue silently. Track them even after cadence has risen to 5.
        for n in [4, 5, 4] {
            for _ in 0..5 {
                d.sent(144_000, true, false);
            }
            now += Duration::from_secs(1);
            d.observe(p, u32::from(n) * 1152, n, n, 7, now);
        }
        assert!(d.budget(p, now) < recovered);
        d.resume(now);
        assert!(d.jpeg_lag.is_none());
    }

    #[test]
    fn replaced_jpegs_do_not_block_recovery_after_delivery_stabilizes() {
        let p = Profile::default();
        let mut d = Delivery::default();
        let mut now = Instant::now();
        d.resume(now);
        d.target = Some(FLOOR);
        let mut report = |d: &mut Delivery, sent: u16, received: u16, decoded, kbps| {
            for _ in 0..sent {
                d.sent(144_000, true, false);
            }
            now += Duration::from_secs(1);
            d.observe(p, kbps, received, decoded, 7, now);
        };

        // Two JPEGs were replaced. Repeated fresh deficits, incomplete
        // decode or stale bytes must still prevent a probe.
        report(&mut d, 4, 2, 2, 2304);
        for (rx, dx, kbps) in [(2, 2, 2304), (3, 2, 3456), (3, 3, 3350)] {
            for _ in 0..7 {
                report(&mut d, 3, 3, 3, 3456);
            }
            report(&mut d, 3, rx, dx, kbps);
            assert_eq!(d.target, Some(FLOOR));
        }
        // Uniform sizes require extra proof even when counts line up.
        for _ in 0..2 {
            for n in [3, 2, 3, 3, 3, 2, 3, 3] {
                report(&mut d, n, n, n, u32::from(n) * 1152);
            }
            assert_eq!(d.target, Some(FLOOR));
        }
        report(&mut d, 3, 3, 3, 3456);
        assert!(d.target.is_some_and(|budget| budget > FLOOR));
        assert_eq!(d.jpeg_lag, Some(0));
    }

    #[test]
    fn replaced_jpegs_can_recover_across_report_boundaries() {
        let p = Profile::default();
        let mut d = Delivery::default();
        let mut now = Instant::now();
        d.resume(now);
        d.target = Some(FLOOR);
        // A burst of two replacements, then one frame crossing each
        // pair of intervals. All later pictures arrive and decode.
        let cycle = [(3, 2), (2, 3)];
        for (tx, rx) in [(4, 2)]
            .into_iter()
            .chain(cycle.into_iter().cycle().take(16))
        {
            for &bytes in &[138_000, 150_000, 144_000, 144_000][..tx] {
                d.sent(bytes, true, false);
            }
            now += Duration::from_secs(1);
            d.observe(p, u32::from(rx) * 1152, rx, rx, 7, now);
            assert_eq!(d.target, Some(FLOOR));
        }
        assert_eq!(d.jpeg_lag, Some(0));
        for _ in 0..2 {
            for _ in 0..3 {
                d.sent(144_000, true, false);
            }
            now += Duration::from_secs(1);
            d.observe(p, 3456, 3, 3, 7, now);
        }
        assert!(d.budget(p, now) > FLOOR);
    }

    #[test]
    fn two_picture_feedback_must_prove_paced_jpeg_delivery() {
        let p = Profile::default();
        for (paced, video, kbps, received, decoded) in [
            (false, false, 2304, 2, 2),
            (true, true, 2304, 2, 2),
            (true, false, 2304, 2, 1),
            (true, false, 2304, 3, 3),
            (true, false, 3500, 2, 2),
            (true, false, 1800, 2, 2),
        ] {
            let mut now = Instant::now();
            let mut d = Delivery::default();
            d.resume(now);
            d.target = Some(FLOOR);
            for _ in 0..4 {
                d.sent(144_000, paced, video);
                d.sent(144_000, paced, false);
                now += Duration::from_secs(1);
                d.observe(p, kbps, received, decoded, 7, now);
            }
            assert_eq!(d.budget(p, now), FLOOR);
        }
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
