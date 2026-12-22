//! Permissions for sharing this Mac. A remote request never opens a prompt.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Screen,
    Control,
}

// Must match LPMacPermissions in live/capture.m.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub major: u32,
    pub supported: bool,
    pub screen: bool,
    pub control: bool,
    pub installed: bool,
}

impl Status {
    pub fn pane(self) -> &'static str {
        match self.major {
            ..=12 => "系统偏好设置 → 安全性与隐私 → 隐私",
            13..=26 => "系统设置 → 隐私与安全性",
            _ => "系统设置 → 隐私与安全",
        }
    }

    pub fn label(self, permission: Permission) -> &'static str {
        match permission {
            Permission::Screen if self.major <= 13 => "屏幕录制",
            Permission::Screen => "录屏与系统录音",
            Permission::Control if self.major <= 26 => "辅助功能",
            Permission::Control => "无障碍",
        }
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn lp_mac_access_status() -> Status;
    fn lp_mac_request_access(screen: bool) -> bool;
    fn lp_mac_reveal_app() -> bool;
}

/// Check both grants independently, even when neither has been requested.
pub fn status() -> Option<Status> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: the native function only returns a copy of the current flags.
        Some(unsafe { lp_mac_access_status() })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// A successful launch is not an authorization. Recheck upon returning.
pub fn request(permission: Permission) -> Result<(), String> {
    let current = status().ok_or("此操作仅适用于 Mac")?;
    if !current.supported {
        return Err("共享这台 Mac 需要 macOS 12.3 或更高版本".into());
    }
    #[cfg(target_os = "macos")]
    // SAFETY: the native side checks for a foreground UI thread before AppKit.
    if unsafe { lp_mac_request_access(permission == Permission::Screen) } {
        return Ok(());
    }
    Err(format!(
        "请手动打开「{} → {}」，允许 LumaPier",
        current.pane(),
        current.label(permission)
    ))
}

pub fn reveal() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit resolves the current bundle and rejects off-main calls.
    if unsafe { lp_mac_reveal_app() } {
        return Ok(());
    }
    Err("无法定位当前应用，请在访达的「应用程序」中选择 LumaPier.app".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_chinese_system_settings_across_macos_versions() {
        let system = |major| Status {
            major,
            ..Default::default()
        };
        assert!(system(12).pane().starts_with("系统偏好设置"));
        assert_eq!(system(13).label(Permission::Screen), "屏幕录制");
        assert_eq!(system(14).label(Permission::Screen), "录屏与系统录音");
        assert_eq!(system(26).pane(), "系统设置 → 隐私与安全性");
        assert_eq!(system(26).label(Permission::Control), "辅助功能");
        assert_eq!(system(27).pane(), "系统设置 → 隐私与安全");
        assert_eq!(system(27).label(Permission::Control), "无障碍");
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn other_platforms_offer_no_mac_prompts() {
        assert!(status().is_none());
        assert!(request(Permission::Screen).is_err());
        assert!(request(Permission::Control).is_err());
        assert!(reveal().is_err());
    }
}
