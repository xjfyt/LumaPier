//! Scheduling decisions depend only on the supplied monotonic time and server replies.
use std::time::{Duration, Instant};

pub const TIME_CONN: Duration = Duration::from_secs(3);
const UPLOAD_SYSINFO_TIMEOUT: Duration = Duration::from_secs(120);
const MIN_IDLE_SECS: u64 = 15;
const MAX_IDLE_SECS: u64 = 300;

pub fn idle_heartbeat_interval(value: &str) -> Duration {
    let seconds = value.trim().parse::<u64>().unwrap_or(MIN_IDLE_SECS);
    Duration::from_secs(seconds.clamp(MIN_IDLE_SECS, MAX_IDLE_SECS))
}

pub enum HeartbeatReply {
    Accepted(Option<u64>),
    Failed,
}

#[derive(Default)]
pub struct HeartbeatSchedule {
    url: String,
    last_idle: Option<Instant>,
    max_idle: Option<Duration>,
}

impl HeartbeatSchedule {
    pub fn idle_due(&self, url: &str, configured: Duration, now: Instant) -> bool {
        self.url != url
            || self.last_idle.map_or(true, |at| {
                now.duration_since(at)
                    >= self.max_idle.map_or(configured, |cap| configured.min(cap))
            })
    }

    pub fn sent(&mut self, url: String, idle: bool, at: Instant, reply: HeartbeatReply) {
        // Retry clearing the last active snapshot on the next tick. During a
        // sustained outage, idle clients must not poll at the active rate.
        self.max_idle = match reply {
            HeartbeatReply::Accepted(max_idle_seconds) => max_idle_seconds
                .filter(|seconds| (MIN_IDLE_SECS..=MAX_IDLE_SECS).contains(seconds))
                .map(Duration::from_secs),
            HeartbeatReply::Failed if self.url == url && self.last_idle.is_none() => {
                Some(TIME_CONN)
            }
            HeartbeatReply::Failed => Some(Duration::from_secs(MIN_IDLE_SECS)),
        };
        self.url = url;
        self.last_idle = idle.then_some(at);
    }
}

#[derive(Default)]
pub struct InfoUploaded {
    pub uploaded: bool,
    url: String,
    id: String,
    username: String,
    pub last_uploaded: Option<Instant>,
}

impl InfoUploaded {
    pub fn uploaded(url: String, id: String, username: String) -> Self {
        Self {
            uploaded: true,
            url,
            id,
            username,
            last_uploaded: None,
        }
    }

    pub fn invalidate_if_changed(&mut self, url: &str, id: &str) -> bool {
        if self.uploaded && (url != self.url || id != self.id) {
            self.uploaded = false;
            return true;
        }
        false
    }

    pub fn pending_sysinfo<T>(
        &self,
        username: &str,
        now: Instant,
        collect: impl FnOnce(&str) -> T,
    ) -> Option<T> {
        if (self.uploaded && self.username == username)
            || self
                .last_uploaded
                .is_some_and(|at| now.duration_since(at) < UPLOAD_SYSINFO_TIMEOUT)
        {
            return None;
        }
        Some(collect(username))
    }
}

#[cfg(test)]
mod tests {
    use super::{HeartbeatReply::*, *};

    #[test]
    fn sysinfo_is_collected_only_for_uploads() {
        let mut samples = 0;
        let mut collect = |user: &str| {
            samples += 1;
            (user.to_owned(), samples)
        };
        let mut now = Instant::now();
        let mut info = InfoUploaded::default();
        assert_eq!(
            info.pending_sysinfo("", now, &mut collect),
            Some(("".into(), 1))
        );
        info = InfoUploaded::uploaded("api".into(), "device".into(), "".into());
        for _ in 0..20 {
            now += TIME_CONN;
            assert!(!info.invalidate_if_changed("api", "device"));
            assert!(info.pending_sysinfo("", now, &mut collect).is_none());
        }
        assert_eq!(
            info.pending_sysinfo("alice", now, &mut collect),
            Some(("alice".into(), 2))
        );
        info = InfoUploaded::uploaded("api".into(), "device".into(), "alice".into());
        assert!(info.pending_sysinfo("alice", now, &mut collect).is_none());
        assert_eq!(
            info.pending_sysinfo("bob", now, &mut collect),
            Some(("bob".into(), 3))
        );
        info = InfoUploaded::uploaded("api".into(), "device".into(), "bob".into());
        info.uploaded = false; // The server requested a refresh.
        assert_eq!(
            info.pending_sysinfo("bob", now, &mut collect),
            Some(("bob".into(), 4))
        );
        info.last_uploaded = Some(now);
        now += UPLOAD_SYSINFO_TIMEOUT - TIME_CONN;
        assert!(info.pending_sysinfo("bob", now, &mut collect).is_none());
        now += TIME_CONN;
        assert_eq!(
            info.pending_sysinfo("bob", now, &mut collect),
            Some(("bob".into(), 5))
        );
    }

    #[test]
    fn new_server_or_device_needs_a_fresh_snapshot() {
        for (url, id) in [("other", "device"), ("api", "other")] {
            let mut info = InfoUploaded::uploaded("api".into(), "device".into(), "user".into());
            assert!(info.invalidate_if_changed(url, id));
            assert!(info
                .pending_sysinfo("user", Instant::now(), |_| ())
                .is_some());
        }
    }

    #[test]
    fn switching_api_bypasses_the_idle_interval() {
        let url = "https://a.example/api/heartbeat";
        let other = "https://b.example/api/heartbeat";
        let configured = Duration::from_secs(300);
        let mut schedule = HeartbeatSchedule::default();
        let mut now = Instant::now();
        schedule.sent(url.into(), true, now, Accepted(Some(45)));
        now += Duration::from_secs(42);
        assert!(!schedule.idle_due(url, configured, now));
        assert!(schedule.idle_due(url, Duration::from_secs(15), now));
        assert!(schedule.idle_due(other, configured, now));
        now += TIME_CONN;
        assert!(schedule.idle_due(url, configured, now));
        schedule.sent(other.into(), true, now, Accepted(None));
        now += Duration::from_secs(45);
        assert!(!schedule.idle_due(other, configured, now));
    }

    #[test]
    fn clearing_last_connection_is_immediate_and_retries_once_before_backoff() {
        let url = "https://a.example/api/heartbeat";
        let configured = Duration::from_secs(120);
        let mut schedule = HeartbeatSchedule::default();
        let mut now = Instant::now();
        schedule.sent(url.into(), false, now, Accepted(None));
        now += TIME_CONN;
        assert!(schedule.idle_due(url, configured, now));
        schedule.sent(url.into(), true, now, Failed);
        now += TIME_CONN;
        assert!(schedule.idle_due(url, configured, now));
        schedule.sent(url.into(), true, now, Failed);
        now += TIME_CONN;
        assert!(!schedule.idle_due(url, configured, now));
        now += Duration::from_secs(12);
        assert!(schedule.idle_due(url, configured, now));
        schedule.sent(url.into(), true, now, Accepted(None));
        now += Duration::from_secs(15);
        assert!(!schedule.idle_due(url, configured, now));
    }

    #[test]
    fn configured_idle_heartbeat_interval() {
        let actual = ["", "invalid", "10", "60", "600"]
            .map(|value| idle_heartbeat_interval(value).as_secs());
        assert_eq!(actual, [15, 15, 15, 60, 300]);
    }
}
