//! A click requests a local confirmation. A URI is public input, never a grant.
use crate::account::normalize_site;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Web,
    Native,
    FileTransfer,
    ViewOnly,
}

pub fn supported(target: Target) -> bool {
    match target {
        Target::Web => true,
        Target::Native | Target::FileTransfer | Target::ViewOnly => cfg!(windows),
    }
}

fn destination(
    site: &str,
    account_guid: &str,
    id: &str,
    row_id: Option<i32>,
    target: Target,
) -> Result<Url, String> {
    // Deliberately narrower than manual connect: no IPs, alternate servers,
    // relay suffixes, command line options or embedded parameters.
    if !(1..=64).contains(&id.len())
        || !id.as_bytes()[0].is_ascii_alphanumeric()
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err("请输入有效的设备 ID，仅支持字母、数字、下划线和短横线".into());
    }
    let site = normalize_site(site)?;
    let mode = match target {
        Target::Web => {
            let mut url = Url::parse(&site).map_err(|_| "无效的站点地址")?;
            url.set_path("/webclient/");
            url.set_fragment(Some(&format!("/{id}")));
            return Ok(url);
        }
        Target::Native => "desktop",
        Target::ViewOnly => "view",
        Target::FileTransfer => "file",
    };
    let row = row_id
        .filter(|n| *n > 0)
        .ok_or("原生连接需要新版服务端的账户设备目录，请刷新或使用网页连接")?;
    if !account_guid
        .parse::<i32>()
        .is_ok_and(|n| n > 0 && n.to_string() == account_guid)
    {
        return Err("账户信息不完整，请重新登录".into());
    }
    let mut link = Url::parse("lumapier://handoff-v1").map_err(|_| "无法生成连接请求")?;
    link.set_path(&format!("/{mode}/{id}"));
    link.query_pairs_mut()
        .append_pair("site", &site)
        .append_pair("account", account_guid)
        .append_pair("row", &row.to_string());
    Ok(link)
}

pub fn launch(
    site: &str,
    account_guid: &str,
    id: &str,
    row_id: Option<i32>,
    target: Target,
) -> Result<(), String> {
    if !supported(target) {
        return Err("此平台暂不支持该操作，请使用网页连接".into());
    }
    let url = destination(site, account_guid, id, row_id, target)?;
    if target == Target::Web {
        return open::that_detached(url.as_str()).map_err(|_| "无法打开默认浏览器".into());
    }
    #[cfg(windows)]
    return installed::request(&url);
    #[cfg(not(windows))]
    Err("请使用网页连接".into())
}

#[cfg(windows)]
mod installed {
    use std::{
        ffi::OsString,
        fs,
        os::windows::{ffi::OsStringExt, fs::MetadataExt},
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };

    // Resolve the system installation directory independently of PATH, the
    // working directory, environment overrides and protocol registrations.
    fn program_files() -> Option<PathBuf> {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHGetFolderPathW(
                hwnd: isize,
                folder: i32,
                token: isize,
                flags: u32,
                path: *mut u16,
            ) -> i32;
        }
        const CSIDL_PROGRAM_FILES: i32 = 0x26;
        let mut path = [0u16; 260];
        // SAFETY: SHGetFolderPathW writes at most MAX_PATH UTF-16 code units
        // into this live stack buffer. Both optional handles are null.
        if unsafe { SHGetFolderPathW(0, CSIDL_PROGRAM_FILES, 0, 0, path.as_mut_ptr()) } != 0 {
            return None;
        }
        let len = path.iter().position(|c| *c == 0)?;
        Some(PathBuf::from(OsString::from_wide(&path[..len])))
    }

    fn regular(path: &Path, directory: bool) -> bool {
        const REPARSE_POINT: u32 = 0x400;
        fs::symlink_metadata(path).is_ok_and(|meta| {
            meta.file_attributes() & REPARSE_POINT == 0
                && if directory {
                    meta.is_dir()
                } else {
                    meta.is_file()
                }
        })
    }

    pub(super) fn executable(root: &Path) -> Option<PathBuf> {
        let app = root.join("LumaPier");
        if !root.is_absolute() || !regular(root, true) || !regular(&app, true) {
            return None;
        }
        ["LumaPier.exe", "librustdesk.dll", "flutter_windows.dll"]
            .iter()
            .all(|name| regular(&app.join(name), false))
            .then(|| app.join("LumaPier.exe"))
    }

    pub(super) fn request(url: &url::Url) -> Result<(), String> {
        let exe = program_files()
            .and_then(|root| executable(&root))
            .ok_or("未找到标准目录中的 LumaPier 安装版，请安装新版客户端或使用网页连接")?;
        let dir = exe.parent().ok_or("客户端安装路径无效")?;
        Command::new(&exe)
            .current_dir(dir)
            .arg(url.as_str())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|_| "无法启动 LumaPier 安装版".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SITE: &str = "https://example.test:8443";

    #[test]
    fn web_only_prefills_the_target_in_the_fragment() {
        let url = destination(SITE, "42", "Desk_A-2", None, Target::Web).unwrap();
        assert_eq!(
            url.as_str(),
            "https://example.test:8443/webclient/#/Desk_A-2"
        );
    }

    #[test]
    fn handoff_matches_flutter_protocol_for_each_allowed_mode() {
        for (target, mode) in [
            (Target::Native, "desktop"),
            (Target::ViewOnly, "view"),
            (Target::FileTransfer, "file"),
        ] {
            let url = destination(SITE, "42", "001234567", Some(9), target).unwrap();
            assert_eq!(
                url.as_str(),
                format!(
                    "lumapier://handoff-v1/{mode}/001234567?site=https%3A%2F%2Fexample.test%3A8443&account=42&row=9"
                )
            );
        }
    }

    #[test]
    fn rejects_direct_connections_overrides_and_missing_identity() {
        for id in [
            "",
            "a/b",
            "a&b",
            "a@host",
            "127.0.0.1",
            "-arg",
            "a\nb",
            "a?token",
            &"a".repeat(65),
        ] {
            assert!(destination(SITE, "42", id, Some(1), Target::Native).is_err());
        }
        for account in ["", "0", "-1", "042", "42&password=123"] {
            assert!(destination(SITE, account, "desk", Some(1), Target::Native).is_err());
        }
        for row in [None, Some(0), Some(-1)] {
            assert!(destination(SITE, "42", "desk", row, Target::ViewOnly).is_err());
        }
        for site in [
            "http://example.test",
            "https://x@example.test",
            "https://example.test/?id",
        ] {
            assert!(destination(site, "42", "desk", Some(1), Target::Web).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn only_accepts_an_installed_flutter_layout() -> std::io::Result<()> {
        use std::fs;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dir = root.join("LumaPier");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("LumaPier.exe"), [])?;
        assert_eq!(installed::executable(&root), None);
        fs::write(dir.join("librustdesk.dll"), [])?;
        fs::write(dir.join("flutter_windows.dll"), [])?;
        assert_eq!(installed::executable(&root), Some(dir.join("LumaPier.exe")));
        for name in ["LumaPier.exe", "librustdesk.dll", "flutter_windows.dll"] {
            fs::remove_file(dir.join(name))?;
        }
        fs::remove_dir(dir)?;
        fs::remove_dir(root)
    }
}
