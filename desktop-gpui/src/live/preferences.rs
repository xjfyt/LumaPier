//! Video preferences are local to the viewer. A saved value never carries
//! control rights and cannot turn a watch session into a control session.
use super::{Desktop, Profile};
use crate::{account, recent, settings};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn key(account: &str, id: &str, row: Option<i32>) -> String {
    let sum = Sha256::new()
        .chain_update(account)
        .chain_update([0])
        .chain_update(id)
        .chain_update([0])
        .chain_update(row.unwrap_or_default().to_be_bytes())
        .finalize();
    format!("{sum:x}.json")
}
fn load(path: &Path, android: bool) -> Option<Profile> {
    let data = settings::read_config(path).ok()?;
    let p: Profile = serde_json::from_value(data.get("profile")?.clone()).ok()?;
    (p.valid()
        && (matches!(p.fps, 10 | 15 | 24 | 30 | 45 | 60) || (android && p.fps == 5))
        && matches!(p.quality, 40 | 56 | 72 | 85 | 95))
    .then_some(p)
}
fn save(path: &Path, p: Profile) -> std::io::Result<()> {
    settings::write_config(path, &serde_json::json!({"version":1,"profile":p}))
}

impl Desktop {
    pub(super) fn begin_profile(&mut self, row: Option<i32>) {
        self.live.preference = self.preference_path(row);
        let android = self.live.android_host();
        self.live.profile = self.live.session_profile(Profile::default());
        let Some(p) = self
            .live
            .preference
            .as_deref()
            .and_then(|path| load(path, android))
        else {
            return;
        };
        let p = self.live.session_profile(p);
        if self.live.modern && p != self.live.profile && !self.live.send_profile(p) {
            self.live.profile_notice = Some("传输设置未送达，请重新连接");
            return;
        }
        self.live.profile = p;
    }

    fn preference_path(&self, row: Option<i32>) -> Option<PathBuf> {
        let id = &self.live.target;
        if !account::valid_id(id) {
            return None;
        }
        let scope = recent::scope(self.session.as_ref()?);
        Some(
            settings::config_dir()?
                .join("display")
                .join(key(&scope, id, row)),
        )
    }

    pub(super) fn persist_profile(&mut self) {
        let ok = self
            .live
            .preference
            .as_deref()
            .is_some_and(|path| save(path, self.live.profile).is_ok());
        self.live.profile_notice = match (self.live.modern, ok) {
            (true, true) => None,
            (true, false) => Some("已发送，本机未能保存"),
            (false, true) => Some("已保存，升级对方并重连后生效"),
            (false, false) => Some("本机未能保存预设"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_preferences_are_isolated_and_corrupt_values_are_ignored() {
        let k = key("site-and-account", "1234567890", Some(2));
        assert_ne!(k, key("another", "1234567890", Some(2)));
        assert_ne!(k, key("site-and-account", "1234567890", Some(3)));
        assert_ne!(k, key("site-and-account", "2234567890", Some(2)));
        let p = Profile {
            height: 1080,
            quality: 85,
            fps: 45,
            auto: false,
            mbps: 8,
        };
        let path = std::env::temp_dir().join(format!("lp-video-{}.json", uuid::Uuid::new_v4()));
        save(&path, p).unwrap();
        assert_eq!(load(&path, false), Some(p));
        let low = Profile { fps: 5, ..p };
        save(&path, low).unwrap();
        assert_eq!(load(&path, true), Some(low));
        assert_eq!(load(&path, false), None);
        save(&path, Profile { height: 0, ..p }).unwrap();
        assert_eq!(load(&path, false), None);
        std::fs::remove_file(path).unwrap();
    }
}
