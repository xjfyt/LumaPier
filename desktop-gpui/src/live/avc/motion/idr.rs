//! Windows office-observer experiment. Never alter an established reference
//! chain, the requested settings, or the wire format. Times are local only.
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

const MAX_WAIT_US: u64 = 500_000;
const BACKOFF: Duration = Duration::from_secs(5);
const MAX_HOLDS: u8 = 2;
const TRACE_DURATION: Duration = Duration::from_secs(900);

pub(super) fn eligible(
    current: Option<&super::Worker>,
    next: &super::Worker,
    now: Instant,
) -> bool {
    current.is_some_and(|w| {
        w.settings.auto
            && w.settings.mbps == 0
            && w.bps < next.bps
            && w.predictions > 0
            && w.delivery.is_some_and(|(_, last)| {
                now.saturating_duration_since(last) < super::idle_window(w.settings)
            })
            && w.task.as_ref().is_some_and(|task| !task.is_finished())
    })
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Mode {
    Off,
    Observe,
    Guard,
}

impl Mode {
    fn configured() -> Self {
        static SETTING: OnceLock<Mode> = OnceLock::new();
        *SETTING.get_or_init(|| {
            if cfg!(test) {
                return Self::Off;
            }
            match std::env::var("LUMAPIER_IDR_EXPERIMENT").as_deref() {
                Ok("observe") => Self::Observe,
                Ok("guard") => Self::Guard,
                _ => Self::Off,
            }
        })
    }
}

pub(in crate::live) struct Trial {
    pub(super) mode: Mode,
    pub(super) held_at: Option<Instant>,
    holds: u8,
    reason: &'static str,
    delivered: Option<u32>,
    queued: u64,
    relay: bool,
}

impl Default for Trial {
    fn default() -> Self {
        Self {
            mode: Mode::configured(),
            held_at: None,
            holds: 0,
            reason: "startup",
            delivered: None,
            queued: 0,
            relay: false,
        }
    }
}

impl Trial {
    pub(in crate::live) fn sample(
        &mut self,
        relay: bool,
        delivered: Option<u32>,
        budget_bps: u32,
        debt: Duration,
    ) {
        if self.mode == Mode::Off {
            return;
        }
        self.relay = relay;
        self.delivered = delivered.filter(|&rate| relay && rate != 0);
        // The pacer's remaining service time is an estimate of outstanding
        // work, not a measurement of OS buffers or end-to-end queue delay.
        self.queued = (debt.as_secs_f64() * f64::from(budget_bps) / 8.).ceil() as u64;
        if !relay {
            self.holds = 0;
            self.held_at = None;
        }
    }

    fn cost_us(&self, bytes: usize) -> Option<u64> {
        let rate = u64::from(self.delivered?);
        Some(
            self.queued
                .saturating_add(bytes as u64)
                .saturating_mul(1_000_000)
                .div_ceil(rate),
        )
    }

    pub(super) fn cooling_down(&self, now: Instant) -> bool {
        self.held_at
            .is_some_and(|at| now.saturating_duration_since(at) < BACKOFF)
    }

    pub(super) fn reset(&mut self, reason: &'static str) {
        self.held_at = None;
        self.holds = 0;
        self.reason = reason;
    }

    pub(super) fn hold(&mut self, bytes: usize, now: Instant, active: bool) -> bool {
        let over = active && self.cost_us(bytes).is_some_and(|us| us > MAX_WAIT_US);
        let decision = match self.mode {
            Mode::Off => return false,
            _ if !over => "accept",
            Mode::Observe => "would_hold",
            Mode::Guard if self.holds >= MAX_HOLDS => "retry_limit",
            Mode::Guard => {
                self.holds += 1;
                self.held_at = Some(now);
                self.record("background_raise", "hold", bytes);
                return true;
            }
        };
        self.record("background_raise", decision, bytes);
        self.reset("encoder_key");
        false
    }

    pub(super) fn key(&mut self, bytes: usize, refresh: bool) {
        self.record(
            if refresh { "repair" } else { self.reason },
            "encode",
            bytes,
        );
        self.reason = "encoder_key";
    }

    pub(super) fn online_change(&self, raising: bool) {
        self.record(
            if raising {
                "online_raise"
            } else {
                "online_cut"
            },
            "retune",
            0,
        );
    }

    pub(in crate::live) fn jpeg(&self, bytes: usize, still: bool) {
        self.record(if still { "still" } else { "jpeg" }, "encode", bytes);
    }

    fn record(&self, reason: &'static str, decision: &'static str, bytes: usize) {
        if self.mode == Mode::Off || cfg!(test) {
            return;
        }
        static TRACE: OnceLock<Option<(Instant, mpsc::SyncSender<String>)>> = OnceLock::new();
        let Some((start, tx)) = TRACE.get_or_init(start_trace) else {
            return;
        };
        let elapsed = start.elapsed();
        if elapsed < TRACE_DURATION {
            // Best effort only. No file I/O or blocking send on the encode thread.
            let _ = tx.try_send(format!(
                "{},{},{},{reason},{decision},{bytes},{},{},{}",
                elapsed.as_micros(),
                self.mode == Mode::Guard,
                self.relay,
                self.queued,
                self.delivered.unwrap_or_default(),
                if bytes == 0 {
                    0
                } else {
                    self.cost_us(bytes).unwrap_or_default()
                },
            ));
        }
    }
}

fn start_trace() -> Option<(Instant, mpsc::SyncSender<String>)> {
    let path = PathBuf::from(std::env::var_os("LUMAPIER_IDR_TRACE")?);
    if !path.is_absolute() {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel::<String>(64);
    let start = Instant::now();
    std::thread::Builder::new()
        .name("idr-observer".into())
        .spawn(move || -> std::io::Result<()> {
            let mut file = File::create_new(path)?;
            writeln!(file, "elapsed_us,guard,relay,reason,decision,bytes,estimated_queued_bytes,delivered_Bps,estimated_wait_us")?;
            for _ in 0..8192 {
                let timeout = TRACE_DURATION.saturating_sub(start.elapsed());
                let Ok(row) = rx.recv_timeout(timeout) else { break };
                writeln!(file, "{row}")?;
            }
            Ok(())
        })
        .ok()?;
    Some((start, tx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idr_gate_is_opt_in_and_requires_current_relay_evidence() {
        let at = Instant::now();
        for (mode, relay, rate, active) in [
            (Mode::Off, true, Some(150_000), true),
            (Mode::Observe, true, Some(150_000), true),
            (Mode::Guard, false, Some(150_000), true),
            (Mode::Guard, true, None, true),
            (Mode::Guard, true, Some(0), true),
            (Mode::Guard, true, Some(150_000), false),
        ] {
            let mut t = Trial {
                mode,
                ..Default::default()
            };
            t.sample(relay, rate, 1_200_000, Duration::ZERO);
            assert!(!t.hold(159_601, at, active));
            assert!(!t.cooling_down(at));
        }
    }

    #[test]
    fn idr_gate_charges_debt_once_and_releases_the_third_attempt() {
        let mut t = Trial {
            mode: Mode::Guard,
            ..Default::default()
        };
        let at = Instant::now();
        t.sample(true, Some(150_000), 1_200_000, Duration::ZERO);
        assert_eq!(t.cost_us(159_601), Some(1_064_007));
        assert!(!t.hold(75_000, at, true));
        t.sample(true, Some(150_000), 1_200_000, Duration::from_millis(100));
        assert_eq!(t.cost_us(60_000), Some(500_000));
        assert!(t.hold(60_001, at, true));
        assert!(t.cooling_down(at + Duration::from_millis(4999)));
        assert!(!t.cooling_down(at + BACKOFF));
        assert!(t.hold(114_733, at + BACKOFF, true));
        assert!(!t.hold(114_733, at + BACKOFF * 2, true));
        assert!(t.held_at.is_none());
    }
}
