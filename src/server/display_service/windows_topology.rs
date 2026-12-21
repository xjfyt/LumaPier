use super::*;
use std::time::Instant;

pub(crate) fn is_available(d: &DisplayInfo) -> bool {
    d.online && d.width > 0 && d.height > 0
}

pub(crate) fn available_primary(displays: &[DisplayInfo]) -> Option<usize> {
    // Use the exact snapshot sent to this connection, not a second enumeration.
    displays
        .iter()
        .position(|d| is_available(d) && (d.x, d.y) == (0, 0))
        .or_else(|| displays.iter().position(is_available))
}

pub(super) fn layout_changed(previous: &[DisplayInfo], current: &[DisplayInfo]) -> bool {
    // A change in the saved resolution alone does not invalidate a capturer.
    previous.len() != current.len()
        || previous.iter().zip(current).any(|(a, b)| {
            a.name != b.name
                || a.online != b.online
                || (a.x, a.y, a.width, a.height) != (b.x, b.y, b.width, b.height)
        })
}

fn allowed(sp: &EmptyExtraFieldService) -> bool {
    if !sp.ok()
        || TEMP_IGNORE_DISPLAYS_CHANGED.load(Ordering::Relaxed)
        || Config::get_option(base::config::keys::OPTION_RECOVER_HEADLESS_DISPLAY) != "Y"
        || crate::privacy_mode::is_in_privacy_mode()
    {
        return false;
    }
    let authorized: Vec<i32> = AUTHED_CONNS
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.conn_type == AuthConnType::Remote)
        .map(|c| c.conn_id)
        .collect();
    authorized.into_iter().any(|id| sp.is_subed(id))
}

#[derive(Default)]
pub(super) struct Recovery {
    empty_since: Option<(u64, Instant)>,
    last_attempt: Option<Instant>,
    plugged: bool,
}

impl Recovery {
    fn due(&mut self, empty_generation: Option<u64>, now: Instant) -> bool {
        let Some(generation) = empty_generation else {
            self.empty_since = None;
            return false;
        };
        let (last, since) = *self.empty_since.get_or_insert((generation, now));
        if last != generation {
            self.empty_since = Some((generation, now));
            return false;
        }
        // Display mode changes briefly expose no outputs. Let Windows settle.
        if self.plugged
            || now.duration_since(since) < Duration::from_millis(1200)
            || self
                .last_attempt
                .is_some_and(|t| now.duration_since(t) < Duration::from_secs(15))
        {
            return false;
        }
        self.last_attempt = Some(now);
        true
    }

    pub(super) fn poll(&mut self, sp: &EmptyExtraFieldService) -> Option<Message> {
        // The login helper can install a driver. Never use it during a session.
        let Ok(displays) = Display::all() else {
            self.empty_since = None;
            return None;
        };
        check_update_displays(&displays);
        if !displays.is_empty() {
            self.plugged = false;
        }
        let empty = (displays.is_empty() && allowed(sp)).then(display_generation);
        if self.due(empty, Instant::now()) {
            // No cache or subscriber lock is held during driver I/O.
            match virtual_display_manager::try_recover_installed_headless(|| {
                empty == Some(display_generation()) && allowed(sp)
            }) {
                Ok(true) => self.plugged = true,
                Ok(false) => {}
                Err(e) => log::warn!("Virtual display recovery unavailable: {e}"),
            }
        }
        get_displays_msg()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: i32) -> DisplayInfo {
        DisplayInfo {
            name: name.into(),
            x,
            width: 1920,
            height: 1080,
            online: true,
            ..Default::default()
        }
    }

    #[test]
    fn primary_follows_the_origin_and_ignores_detached_outputs() {
        let mut screens = [screen("left", -1920), screen("main", 0)];
        assert_eq!(available_primary(&screens), Some(1));
        screens[1].online = false;
        assert_eq!(available_primary(&screens), Some(0));
        screens[0].width = 0;
        assert_eq!(available_primary(&screens), None);
        assert_eq!(available_primary(&[]), None);
    }

    #[test]
    fn empty_snapshot_is_internal_and_the_same_screen_is_republished() {
        let screens = [screen("main", 0)];
        let mut state = SyncDisplaysInfo::default();
        state.check_changed(&screens);
        assert_eq!(state.get_update_sync_displays().unwrap(), screens);
        state.check_changed(&[]);
        let generation = display_generation();
        assert!(state.get_update_sync_displays().is_none());
        state.check_changed(&[]);
        assert_eq!(display_generation(), generation);
        state.check_changed(&screens);
        assert_ne!(display_generation(), generation);
        assert_eq!(state.get_update_sync_displays().unwrap(), screens);
        assert!(state.get_update_sync_displays().is_none());
    }

    #[test]
    fn track_screen_identity_position_and_resize() {
        let original = [screen("left", -1920), screen("main", 0)];
        let mut next = original.clone();
        assert!(!layout_changed(&original, &next));
        next[1].name = "replacement".into();
        assert!(layout_changed(&original, &next));
        next[1] = screen("main", 1920);
        assert!(layout_changed(&original, &next));
        next[1] = screen("main", 0);
        next[1].height = 1024;
        assert!(layout_changed(&original, &next));
        assert!(layout_changed(&original, &original[1..]));
    }

    #[test]
    fn recovery_requires_uninterrupted_absence_and_throttles_retries() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut r = Recovery::default();
        assert!(!r.due(Some(1), start));
        assert!(!r.due(None, at(1000)));
        assert!(!r.due(Some(1), at(1500)));
        assert!(!r.due(Some(3), at(2700)));
        assert!(!r.due(Some(3), at(3899)));
        assert!(r.due(Some(3), at(3900)));
        assert!(!r.due(Some(3), at(18899)));
        assert!(r.due(Some(3), at(18900)));
        r.plugged = true;
        assert!(!r.due(Some(3), at(40000)));
    }
}
