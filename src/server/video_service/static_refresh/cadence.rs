use std::time::Duration;

// At 30 capture ticks/s this permits about ten seconds of refinement.
// Keep smaller codec-specific budgets, and let a quality recovery resume
// the normal budget without pretending that a new capture has arrived.
pub(super) fn output_limit(codec_budget: usize, low_rate: bool) -> usize {
    if low_rate {
        codec_budget.min(50)
    } else {
        codec_budget
    }
}

// Leave the initial refinement burst and encoder drain alone. Once the desktop
// has settled, spend fewer weak-link slots refining the same image. A new
// capture resets the successful-output count before it reaches this path.
pub(super) fn repeat_interval(base: Duration, low_rate: bool, outputs: usize) -> Duration {
    if !low_rate || outputs < 6 {
        return base;
    }
    let floor = match outputs {
        6..=9 => 100,
        10..=14 => 150,
        _ => 250,
    };
    base.max(Duration::from_millis(floor))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_warmup_and_never_exceeds_qos() {
        assert_eq!(output_limit(0, true), 0);
        assert_eq!(output_limit(20, true), 20);
        assert_eq!(output_limit(200, true), 50);
        assert_eq!(output_limit(200, false), 200);
        let fast = Duration::from_secs(1) / 30;
        for count in 0..6 {
            assert_eq!(repeat_interval(fast, true, count), fast);
        }
        for count in 0..200 {
            assert_eq!(repeat_interval(fast, false, count), fast);
            let slow = Duration::from_millis(300);
            assert_eq!(repeat_interval(slow, true, count), slow);
        }
        for (count, ms) in [(6, 100), (10, 150), (15, 250)] {
            assert_eq!(
                repeat_interval(fast, true, count),
                Duration::from_millis(ms)
            );
        }
        assert_eq!(repeat_interval(fast, true, 0), fast);
    }

    #[test]
    fn reduces_three_second_static_bursts_without_discarding_frames() {
        // Ideal timing, one successful output each attempt. The real encoder
        // has its own codec-specific budget and may produce fewer frames.
        let simulate = |low_rate| {
            let mut at = Duration::ZERO;
            let mut count = 0;
            loop {
                let step = if count == 0 {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(1) / 30
                };
                at += repeat_interval(step, low_rate, count);
                if at > Duration::from_secs(3) {
                    break count;
                }
                count += 1;
            }
        };
        assert_eq!(simulate(false), 88);
        assert_eq!(simulate(true), 21);
    }
}
