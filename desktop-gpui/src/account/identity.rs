//! Public labels for the account's list of signed-in computers. No hardware
//! identifiers, session tokens or remote-control credentials are stored here.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};
use uuid::Uuid;

pub(super) const PREFIX: &str = "lumapier-desktop:";

pub fn local_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        _ => "Desktop",
    }
}

fn display_name(hostname: &str) -> String {
    // Avoid reporting a DNS suffix, control characters and bidi formatting.
    let host = hostname.split('.').next().unwrap_or_default();
    let mut name = String::new();
    for ch in host.trim().chars() {
        if ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            continue;
        }
        if PREFIX.len() + name.len() + ch.len_utf8() > 96 {
            break;
        }
        name.push(ch);
    }
    if name.trim().is_empty() || name.eq_ignore_ascii_case("localhost") {
        format!("{} 电脑", local_platform())
    } else {
        name
    }
}

pub fn local_name() -> String {
    #[cfg(test)]
    let os_name = std::ffi::OsString::from("本机工作站");
    #[cfg(not(test))]
    let os_name = gethostname::gethostname();
    display_name(&os_name.to_string_lossy())
}

#[cfg(not(test))]
fn data_home() -> Option<std::path::PathBuf> {
    use std::{env, path::PathBuf};
    let home = |var| {
        env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = match env::consts::OS {
        "windows" => home("LOCALAPPDATA")?,
        "macos" => home("HOME")?.join("Library/Application Support"),
        _ => home("XDG_STATE_HOME").or_else(|| home("HOME").map(|h| h.join(".local/state")))?,
    };
    Some(base.join("LumaPier").join("desktop").join("login-devices"))
}

fn persistent_id(base: &Path, origin: &str) -> io::Result<Uuid> {
    fs::create_dir_all(base)?;
    // File names carry no plain-text server address. Each origin receives an
    // independent random ID, unrelated to the user or the computer's hardware.
    let file = base.join(format!("{:x}.id", Sha256::digest(origin.as_bytes())));
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    match opts.open(&file) {
        Ok(mut handle) => {
            let id = Uuid::new_v4();
            handle.write_all(
                id.hyphenated()
                    .encode_lower(&mut Uuid::encode_buffer())
                    .as_bytes(),
            )?;
            Ok(id)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(&file)?;
            if !meta.is_file() || meta.len() != 36 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut bytes = [0; 36];
            fs::File::open(file)?.read_exact(&mut bytes)?;
            let id = Uuid::try_parse_ascii(&bytes).map_err(|_| io::ErrorKind::InvalidData)?;
            if id.get_version_num() != 4 || id.get_variant() != uuid::Variant::RFC4122 {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Ok(id)
        }
        Err(e) => Err(e),
    }
}

pub(super) fn login_id(origin: &str) -> String {
    #[cfg(test)]
    let base: Option<std::path::PathBuf> = None;
    #[cfg(not(test))]
    let base = data_home();
    if let Some(base) = base {
        match persistent_id(&base, origin) {
            Ok(id) => return id.to_string(),
            Err(_) => eprintln!("无法保存本机登录标识，本次登录使用临时标识"),
        }
    }
    // Read-only profiles can sign in. A missing local label grants nothing.
    Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_label_is_a_bounded_display_name() {
        assert_eq!(display_name("Desk\n-01.domain.invalid"), "Desk-01");
        assert_eq!(display_name("x\u{202e}y"), "xy");
        assert!(!display_name("localhost").is_empty());
        assert!(display_name(&"台".repeat(100)).len() + PREFIX.len() <= 96);
    }

    #[test]
    fn site_ids_survive_restart_without_reusing_other_sites_or_corrupt_files() {
        let base = std::env::temp_dir().join(format!("lp-device-{}", Uuid::new_v4()));
        let site = "https://a.example.org";
        let id = persistent_id(&base, site).unwrap();
        assert_eq!(id, persistent_id(&base, site).unwrap());
        assert_ne!(id, persistent_id(&base, "https://b.example.org").unwrap());
        let first = base.join(format!("{:x}.id", Sha256::digest(site.as_bytes())));
        fs::write(&first, "invalid").unwrap();
        assert!(persistent_id(&base, site).is_err());
        assert_eq!(fs::read(&first).unwrap(), b"invalid");
        fs::remove_dir_all(base).unwrap();
    }
}
