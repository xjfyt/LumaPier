//! Seed one editable profile before the first server lookup. Deliberately avoid
//! DEFAULT_SETTINGS: clearing just the API or relay must never restore our site.
mod format;

use base::config::keys;
use hbb_common::config::{self, Config, Config2};
use std::path::Path;

fn absent(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.symlink_metadata(), Err(err) if err.kind() == std::io::ErrorKind::NotFound)
}

fn is_fresh(identity: &Path, settings: &Path, local: &Path) -> bool {
    absent(identity) && absent(settings) && absent(local)
}

pub(crate) fn seed() {
    let Some(raw) = option_env!("LUMAPIER_PUBLIC_PROFILE").filter(|s| !s.is_empty()) else {
        return;
    };
    // A renamed executable, an imported configuration or explicit CLI settings
    // own the entire profile, even when only some of their fields are present.
    #[cfg(windows)]
    if crate::platform::windows::get_license_from_exe_name().is_ok() {
        return;
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if matches!(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(|arg| arg.to_str()),
        Some(
            "--config"
                | "--import-config"
                | "--option"
                | "--deploy"
                | "--version"
                | "--build-date"
                | "--uninstall"
                | "--before-uninstall"
                | "--write-plists"
        )
    ) {
        return;
    }
    let local = format!("{}_local.toml", config::APP_NAME.read().unwrap());
    if !is_fresh(&Config::file(), &Config2::file(), &Config::path(local))
        || !config::PROD_RENDEZVOUS_SERVER.read().unwrap().is_empty()
        || !config::EXE_RENDEZVOUS_SERVER.read().unwrap().is_empty()
        || !Config::get_options().is_empty()
        || Config2::get() != Config2::default()
    {
        return;
    }
    let Some(profile) = format::parse(raw) else {
        hbb_common::log::error!("Invalid public connection profile");
        return;
    };
    Config::set_options(
        [
            (
                keys::OPTION_CUSTOM_RENDEZVOUS_SERVER.to_owned(),
                profile.host,
            ),
            (keys::OPTION_RELAY_SERVER.to_owned(), profile.relay),
            (keys::OPTION_API_SERVER.to_owned(), profile.api),
            (keys::OPTION_KEY.to_owned(), profile.key),
        ]
        .into(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_seed_an_initialized_directory_without_any_profile_files() {
        let dir = std::env::temp_dir().join(hbb_common::uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let paths = ["client.toml", "client2.toml", "client_local.toml"].map(|p| dir.join(p));
        let [identity, settings, local] = &paths;
        assert!(!is_fresh(identity, Path::new("client2.toml"), local));
        assert!(is_fresh(identity, settings, local));
        for path in &paths {
            // Even a cleared or unreadable profile is an existing installation.
            std::fs::write(path, []).unwrap();
            assert!(!is_fresh(identity, settings, local));
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
