//! Local discovery only. A peer can reference a previously shared opaque
//! identifier, never a path, a command line or application arguments.
use crate::catalog::AppEntry;
#[cfg(windows)]
#[path = "known_apps/windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "known_apps/macos.rs"]
mod platform;

#[cfg(any(windows, target_os = "macos", test))]
use std::path::Path;

#[cfg(any(windows, target_os = "macos", test))]
const LIMIT: usize = 48;

#[cfg(any(windows, target_os = "macos", test))]
fn id(path: &Path, identity: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::new()
        .chain_update(b"LumaPier.application.v1\0")
        .chain_update(path.as_os_str().as_encoded_bytes())
        .chain_update([0])
        .chain_update(identity.as_bytes())
        .finalize();
    format!("{digest:x}")[..32].to_owned()
}

fn valid_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[cfg(any(windows, target_os = "macos", test))]
fn excluded(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.is_empty()
        || lower
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || [
            "installer",
            "uninstall",
            "setup",
            "updater",
            "update.exe",
            "maintenance",
            "repair",
            "powershell",
            "cmd.exe",
            "terminal",
            "command prompt",
            "console",
            "system settings",
            "script",
            "wsl.exe",
            "bash",
            "python",
            "node.exe",
            "pwsh",
            "rundll",
            "mshta",
            "regedit",
            "taskmgr",
            "windows tools",
            "control panel",
            "system preferences",
            "utilities",
            "automator",
            "shortcuts",
            "activity monitor",
            "disk utility",
            "keychain",
            "admin",
            "service.exe",
            "helper.exe",
            "diagnostic",
            "安装",
            "更新程序",
            "卸载",
            "修复",
            "命令提示符",
            "终端",
            "脚本",
            "系统工具",
            "实用工具",
            "控制面板",
            "系统设置",
            "远程桌面",
            "remote desktop",
            "lumapier",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

#[cfg(any(windows, target_os = "macos", test))]
fn name(value: &str) -> Option<String> {
    let s = value.trim();
    (!excluded(s) && !s.contains(['/', '\\', ':']) && s.chars().count() <= 64).then(|| s.to_owned())
}

#[cfg(any(windows, target_os = "macos", test))]
fn png(pixels: &mut [u8; 4096]) -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::{ImageEncoder, codecs::png::PngEncoder};
    // Both native paths render premultiplied alpha. PNG stores straight RGBA.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha != 0 && alpha != 255 {
            for c in &mut pixel[..3] {
                *c = ((u16::from(*c) * 255 / u16::from(alpha)).min(255)) as u8;
            }
        }
    }
    let mut bytes = Vec::new();
    if PngEncoder::new(&mut bytes)
        .write_image(pixels, 32, 32, image::ExtendedColorType::Rgba8)
        .is_ok()
        && bytes.len() <= 6144
    {
        STANDARD.encode(bytes)
    } else {
        String::new()
    }
}

#[cfg(any(windows, target_os = "macos"))]
struct Candidate {
    id: String,
    name: String,
    path: std::path::PathBuf,
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn catalog() -> Vec<AppEntry> {
    let mut apps = platform::scan(None)
        .into_iter()
        .map(|item| AppEntry {
            id: item.id,
            name: item.name,
            icon: platform::icon(&item.path),
        })
        .collect::<Vec<_>>();
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn catalog() -> Vec<AppEntry> {
    Vec::new()
}

/// Neither serializable nor printable. Only the local host sees a path.
pub(crate) struct ResolvedApp {
    #[cfg(any(windows, target_os = "macos"))]
    path: std::path::PathBuf,
}

impl ResolvedApp {
    /// Consume immediately after rechecking consent and connection state.
    pub(crate) fn launch(self) -> Result<(), String> {
        #[cfg(any(windows, target_os = "macos"))]
        return platform::launch(&self.path);
        #[cfg(not(any(windows, target_os = "macos")))]
        Err("当前系统不支持快速启动".into())
    }
}

/// Call on a background worker only after the host approved this identifier.
pub(crate) fn resolve(app: &str) -> Result<ResolvedApp, String> {
    if !valid_id(app) {
        return Err("无效的应用编号".into());
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(found) = platform::scan(Some(app))
        .into_iter()
        .find(|item| item.id == app)
    {
        return Ok(ResolvedApp { path: found.path });
    }
    Err("未找到此应用，请重新选择".into())
}

/// Success only means the system accepted the local dialog request.
pub(super) fn confirm_power(restart: bool) -> Result<(), String> {
    #[cfg(any(windows, target_os = "macos"))]
    return platform::confirm_power(restart);
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = restart;
        Err("当前系统不支持电源请求".into())
    }
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, Path, excluded, id, name, png, valid_id};
    #[test]
    fn identities_do_not_accept_paths_or_legacy_actions() {
        let path = Path::new("/Applications/Example.app");
        let key = id(path, "org.example.app");
        assert!(valid_id(&key));
        assert_eq!(key, id(path, "org.example.app"));
        assert_ne!(key, id(path, "org.example.replacement"));
        assert_ne!(
            key,
            id(Path::new("/Applications/Copy.app"), "org.example.app")
        );
        for raw in [
            "",
            "calculator",
            "notes",
            "restart",
            "notes.txt",
            "/bin/notes",
            "file:///foo",
            "BAD00000000000000000000000000000",
        ] {
            assert!(!valid_id(raw));
        }
    }
    #[test]
    fn unusable_names_and_helpers_are_not_offered() {
        assert_eq!(name(" 演示文档 ").as_deref(), Some("演示文档"));
        assert!(name(&"文".repeat(65)).is_none());
        assert!(name("file:open").is_none());
        for raw in [
            "PowerShell",
            "Example Setup",
            "Installer",
            "卸载",
            "System Settings",
            "x\u{202e}y",
            "cmd.exe",
            "Terminal.app",
            "Script Editor",
            "Example Updater",
        ] {
            assert!(excluded(raw));
        }
    }
    #[test]
    fn icons_are_small_standard_pngs() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let encoded = png(&mut [128; 4096]);
        assert!(encoded.len() <= 8192);
        let img = image::load_from_memory(&STANDARD.decode(encoded).unwrap()).unwrap();
        assert_eq!((img.width(), img.height()), (32, 32));
        assert_eq!(LIMIT, 48);
    }
}
