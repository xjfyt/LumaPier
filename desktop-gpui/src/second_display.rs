//! A phone may receive only the independent desktop approved on this PC.
//! The selected GDI name, like a display number, can be reused after hotplug.
#![cfg(any(windows, test))]

#[cfg(windows)]
mod driver;
#[cfg(windows)]
mod topology;

#[cfg(windows)]
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[cfg(windows)]
static QUITTING: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub(crate) fn shutting_down() -> bool {
    QUITTING.load(Ordering::Acquire)
}

/// Called after the UI loop exits. The detached capture thread normally
/// observes a closed grant, but the process could exit before it handles it.
#[cfg(windows)]
pub(crate) fn shutdown() {
    QUITTING.store(true, Ordering::Release);
    driver::wait_for_release();
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Selection {
    Existing(Box<Screen>),
    Virtual,
}

impl Selection {
    pub(crate) fn label(&self) -> String {
        match self {
            Self::Existing(screen) => screen.label(),
            Self::Virtual => "新建虚拟副屏".into(),
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Screen {
    pub(crate) device: [u16; 32],
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
    // Adapter LUID and local ID for each end of the active path.
    source: (i32, u32, u32),
    target: (i32, u32, u32),
    path: [u16; 128],
    monitor: usize,
    number: usize,
}

impl std::fmt::Debug for Screen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label())
    }
}

impl Screen {
    // GPUI's Windows DisplayId uses HMONITOR, independent of DPI scaling.
    #[cfg(windows)]
    pub(crate) fn monitor_id(&self) -> u64 {
        self.monitor as u64
    }

    fn label(&self) -> String {
        format!("{} 号屏 · {} × {}", self.number, self.width, self.height)
    }

    fn primary(&self) -> bool {
        self.x == 0 && self.y == 0
    }

    fn independent(&self, screens: &[Self]) -> bool {
        !self.primary()
            && self.path[0] != 0
            && screens.iter().any(Self::primary)
            && screens.iter().all(|other| {
                std::ptr::eq(other, self)
                    || (other.source != self.source
                        && other.target != self.target
                        && other.path != self.path
                        && other.device != self.device
                        && (other.x + other.width <= self.x
                            || self.x + self.width <= other.x
                            || other.y + other.height <= self.y
                            || self.y + self.height <= other.y))
            })
    }

    fn check(&self, current: &[Self]) -> Result<(), String> {
        if current
            .iter()
            .any(|screen| screen == self && screen.independent(current))
        {
            Ok(())
        } else {
            Err("副屏已断开或布局已改变，请重新选择扩展屏".into())
        }
    }
}

fn options(screens: &[Screen], driver: bool) -> Result<Vec<Selection>, String> {
    let mut list: Vec<_> = screens
        .iter()
        .filter(|screen| screen.independent(screens))
        .map(|screen| Selection::Existing(Box::new(screen.clone())))
        .collect();
    if driver {
        list.push(Selection::Virtual);
    }
    if list.is_empty() {
        return Err(
            "没有可用的扩展屏或 RustDeskIddDriver，请先在 Windows 显示设置中启用扩展".into(),
        );
    }
    Ok(list)
}

#[cfg(windows)]
pub(crate) fn choices() -> Result<Vec<Selection>, String> {
    options(&topology::active()?, driver::available())
}

#[cfg(windows)]
pub(crate) struct ScreenLease {
    screen: Box<Screen>,
    // Drop disconnects only the connector allocated by this request.
    created: Option<driver::VirtualMonitor>,
}

#[cfg(windows)]
impl ScreenLease {
    pub(crate) fn screen(&self) -> &Screen {
        &self.screen
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if shutting_down() {
            return Err("正在退出，副屏连接已结束".into());
        }
        self.screen.check(&topology::active()?)?;
        if let Some(created) = &self.created
            && !created.is_ours(&self.screen.path)
        {
            return Err("虚拟副屏已断开，请重新连接".into());
        }
        Ok(())
    }

    /// Runs on the capture thread, after the local user approved a specific output.
    pub(crate) fn acquire(
        selection: Selection,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self, String> {
        const CANCELLED: &str = "副屏请求已取消";
        let before = topology::active()?;
        if cancelled() || shutting_down() {
            return Err(CANCELLED.into());
        }
        if let Selection::Existing(screen) = selection {
            screen.check(&before)?;
            return Ok(Self {
                screen,
                created: None,
            });
        }

        let created = driver::VirtualMonitor::create()?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if shutting_down() {
                return Err(CANCELLED.into());
            }
            if cancelled() {
                // Wait only for PnP ownership to become verifiable at teardown.
                if created.present() {
                    return Err(CANCELLED.into());
                }
            } else if let Ok(screens) = topology::active()
                && let Some(screen) = added_extension(&before, &screens)
                && created.is_ours(&screen.path)
                && !cancelled()
            {
                return Ok(Self {
                    screen: Box::new(screen.clone()),
                    created: Some(created),
                });
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(if cancelled() {
            CANCELLED
        } else {
            "Windows 未启用独立的虚拟副屏，请检查驱动和显示设置中的扩展模式"
        }
        .into())
    }
}

fn added_extension<'a>(before: &[Screen], after: &'a [Screen]) -> Option<&'a Screen> {
    if after.len() != before.len() + 1
        || !before.iter().all(|old| {
            after.iter().any(|now| {
                now.target == old.target
                    && now.path == old.path
                    && (now.x, now.y, now.width, now.height)
                        == (old.x, old.y, old.width, old.height)
            })
        })
    {
        return None;
    }
    after.iter().find(|screen| {
        screen.independent(after) && !before.iter().any(|old| old.target == screen.target)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(number: u16, x: i32) -> Screen {
        let mut device = [0; 32];
        let mut path = [0; 128];
        device[0] = number;
        path[0] = number;
        Screen {
            device,
            path,
            x,
            y: 0,
            width: 1920,
            height: 1080,
            source: (0, 1, number.into()),
            target: (0, 1, number.into()),
            monitor: number.into(),
            number: number.into(),
        }
    }

    #[test]
    fn invitations_only_offer_independent_desktops_or_an_available_driver() {
        let primary = output(1, 0);
        let left = output(2, -1920);
        let clone = output(3, -1920);
        assert!(options(std::slice::from_ref(&primary), false).is_err());
        assert_eq!(
            options(&[primary.clone(), left.clone(), clone], true).unwrap(),
            [Selection::Virtual]
        );
        let list = options(&[primary, left], true).unwrap();
        assert_eq!(list[0].label(), "2 号屏 · 1920 × 1080");
        assert_eq!(list[1], Selection::Virtual);
    }

    #[test]
    fn approval_does_not_survive_unplug_reused_name_or_change_to_primary() {
        let primary = output(1, 0);
        let approved = output(2, 1920);
        assert!(approved.check(&[primary.clone(), approved.clone()]).is_ok());
        assert!(approved.check(std::slice::from_ref(&primary)).is_err());
        let mut other = approved.clone();
        other.path[0] = 3;
        assert!(approved.check(&[primary.clone(), other]).is_err());
        assert!(approved.check(&[output(1, -1920), output(2, 0)]).is_err());
        assert!(
            approved
                .check(&[primary, approved.clone(), output(3, 1920)])
                .is_err()
        );
    }

    #[test]
    fn virtual_extension_must_add_one_display_and_leave_old_layout_intact() {
        let before = [output(1, 0)];
        let after = [output(1, 0), output(2, 1920)];
        assert_eq!(added_extension(&before, &after), Some(&after[1]));
        assert!(added_extension(&before, &[output(1, 0), output(2, 0)]).is_none());
        assert!(added_extension(&before, &[output(1, -1920), output(2, 0)]).is_none());
        assert!(
            added_extension(&before, &[output(1, 0), output(2, 1920), output(3, -1920)]).is_none()
        );
    }
}
