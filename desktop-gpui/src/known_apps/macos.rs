use super::{Candidate, LIMIT, excluded, id, name, png};
use std::{
    ffi::{CStr, CString, c_char},
    fs,
    path::Path,
};

unsafe extern "C" {
    fn lp_mac_power_dialog(restart: bool) -> bool;
    fn lp_mac_app_identity(path: *const c_char, output: *mut c_char, size: usize) -> bool;
    fn lp_mac_app_trusted(path: *const c_char, launching: bool) -> bool;
    fn lp_mac_app_icon(path: *const c_char, rgba: *mut u8) -> bool;
}

pub(super) fn scan(wanted: Option<&str>) -> Vec<Candidate> {
    let mut apps = Vec::new();
    for root in ["/Applications", "/System/Applications"] {
        let Ok(dir) = fs::read_dir(root) else {
            continue;
        };
        for entry in dir.flatten().take(1024) {
            let path = entry.path();
            if path.extension().is_none_or(|s| s != "app")
                || !entry.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|v| v.to_str()).and_then(name) else {
                continue;
            };
            let Ok(url) = CString::new(path.as_os_str().as_encoded_bytes()) else {
                continue;
            };
            let mut buf = [0i8; 512];
            // SAFETY: call is synchronous and guarantees NUL-termination on success.
            if !unsafe { lp_mac_app_identity(url.as_ptr(), buf.as_mut_ptr(), buf.len()) } {
                continue;
            }
            let Ok(identity) = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str() else {
                continue;
            };
            if excluded(identity) {
                continue;
            }
            let key = id(&path, identity);
            let matched = wanted == Some(&key);
            // Skip expensive package verification for unrelated applications
            // during launch. Only a current signed match can be opened.
            if (wanted.is_some() && !matched)
                || !unsafe { lp_mac_app_trusted(url.as_ptr(), matched) }
            {
                continue;
            }
            apps.push(Candidate {
                id: key,
                name,
                path,
            });
            if matched || apps.len() >= LIMIT {
                return apps;
            }
        }
    }
    apps
}

pub(super) fn icon(path: &Path) -> String {
    let Ok(path) = CString::new(path.as_os_str().as_encoded_bytes()) else {
        return String::new();
    };
    let mut rgba = [0u8; 4096];
    // SAFETY: the native renderer writes exactly 32 x 32 RGBA pixels.
    if unsafe { lp_mac_app_icon(path.as_ptr(), rgba.as_mut_ptr()) } {
        png(&mut rgba)
    } else {
        String::new()
    }
}

pub(super) fn launch(path: &Path) -> Result<(), String> {
    if std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
    {
        Ok(())
    } else {
        Err("无法打开应用，请确认应用仍在「应用程序」中".into())
    }
}
pub(super) fn confirm_power(restart: bool) -> Result<(), String> {
    // SAFETY: the native entry point accepts only a boolean and checks
    // both the main thread and application activation before requesting UI.
    if unsafe { lp_mac_power_dialog(restart) } {
        Ok(())
    } else {
        Err("无法打开系统确认窗口，请检查 Mac 的自动化权限或使用苹果菜单".into())
    }
}
