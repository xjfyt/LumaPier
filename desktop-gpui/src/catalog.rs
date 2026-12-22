//! Hosts decide which local graphical applications to share. The viewer gets
//! labels, icons and opaque IDs. Paths and arguments never cross the wire.
use crate::{Desktop, account, known_apps, recent, settings};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppEntry {
    pub id: String,
    pub name: String,
    pub icon: String,
}
pub(crate) fn key(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
impl AppEntry {
    pub(crate) fn valid(&self) -> bool {
        key(&self.id)
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 64
            && !self.name.contains(['/', '\\', ':'])
            && !self.name.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            && (self.icon.is_empty()
                || (self.icon.len() <= 8192
                    && STANDARD.decode(&self.icon).is_ok_and(|bytes| {
                        bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                            && image::ImageReader::with_format(
                                std::io::Cursor::new(bytes),
                                image::ImageFormat::Png,
                            )
                            .into_dimensions()
                            .is_ok_and(|s| s == (32, 32))
                    })))
    }
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Event {
    #[serde(rename = "catalog_offer")]
    Offer { rid: String, peer: String },
    #[serde(rename = "catalog_result")]
    Result { rid: String, apps: Vec<AppEntry> },
    #[serde(rename = "catalog_error")]
    Error { rid: String },
}
#[derive(Default)]
pub(crate) enum Catalog {
    #[default]
    Idle,
    Waiting {
        rid: String,
        scope: String,
    },
    Offer {
        rid: String,
        peer: String,
        label: String,
        apps: Option<Vec<AppEntry>>,
        checked: Vec<String>,
    },
}
impl Catalog {
    pub(crate) fn busy(&self) -> bool {
        !matches!(self, Self::Idle)
    }
    pub(crate) fn waiting(&self) -> bool {
        matches!(self, Self::Waiting { .. })
    }
    fn matches(&self, id: &str) -> bool {
        match self {
            Self::Waiting { rid, .. } | Self::Offer { rid, .. } => rid == id,
            Self::Idle => false,
        }
    }
    pub(crate) fn offer(&self) -> Option<ShareView<'_>> {
        match self {
            Self::Offer {
                rid,
                label,
                apps,
                checked,
                ..
            } => Some((rid, label, apps.as_deref(), checked)),
            _ => None,
        }
    }
}
type ShareView<'a> = (&'a str, &'a str, Option<&'a [AppEntry]>, &'a [String]);
type Grants = BTreeMap<String, Vec<String>>;
fn read(path: &std::path::Path) -> Grants {
    std::fs::File::open(path)
        .ok()
        .and_then(|file| {
            use std::io::Read;
            serde_json::from_reader(file.take(512 * 1024)).ok()
        })
        .unwrap_or_default()
}
fn valid_list(apps: &[AppEntry]) -> bool {
    apps.len() <= 48
        && apps
            .iter()
            .enumerate()
            .all(|(i, a)| a.valid() && !apps[..i].iter().any(|b| a.id == b.id))
}
impl Desktop {
    fn grants_path(&self) -> Option<PathBuf> {
        let scope = recent::scope(self.session.as_ref()?);
        let local = &self.live.id;
        if !account::valid_id(local) {
            return None;
        }
        Some(
            settings::config_dir()?
                .join("shared-apps")
                .join(format!("{scope}-{local}.json")),
        )
    }
    fn granted(&self, peer: &str) -> Vec<String> {
        self.grants_path()
            .and_then(|p| read(&p).remove(peer))
            .unwrap_or_default()
    }
    pub(crate) fn app_permitted(&self, peer: &str, app: &str) -> bool {
        key(app) && self.granted(peer).iter().any(|id| id == app)
    }
    pub(crate) fn revoke_shares(&mut self, cx: &mut Context<Self>) {
        if let Catalog::Offer { rid, .. } = &self.catalog {
            self.decide_share(&rid.clone(), false, cx);
        }
        self.notice = if self
            .grants_path()
            .is_some_and(|p| !p.exists() || settings::write_config(&p, &json!({})).is_ok())
        {
            "已撤销本机的快速启动授权".into()
        } else {
            "无法撤销，请确认本机已连接并重试".into()
        };
        cx.notify();
    }
    fn expire_catalog(&self, rid: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(125))
                .await;
            let _ = this.update(cx, |v, cx| {
                if v.catalog.matches(&rid) {
                    v.on_catalog(Event::Error { rid }, cx);
                }
            });
        })
        .detach();
    }
    pub(crate) fn request_catalog(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((peer, _)) = self.selected_for_tool(true, cx) else {
            return false;
        };
        let Some(scope) = self.detail_scope() else {
            return false;
        };
        let rid = uuid::Uuid::new_v4().simple().to_string();
        if !self.live.catalog
            || !self.transfer_send(json!({"type":"catalog_request","peer":peer,"rid":rid}))
        {
            self.notice = "暂时无法获取应用，请检查连接和服务端版本".into();
            cx.notify();
            return false;
        }
        self.catalog = Catalog::Waiting {
            rid: rid.clone(),
            scope,
        };
        self.expire_catalog(rid, cx);
        true
    }
    pub(crate) fn cancel_catalog(&mut self, cx: &mut Context<Self>) {
        if let Catalog::Waiting { rid, .. } = &self.catalog {
            self.transfer_send(json!({"type":"catalog_cancel","rid":rid}));
            self.catalog = Catalog::Idle;
            cx.notify();
        }
    }
    pub(crate) fn catalog_lost(&mut self, cx: &mut Context<Self>) {
        if self.catalog.waiting() {
            self.catalog = Catalog::Idle;
            self.receive_catalog(Err("连接已断开，请稍后重试".into()), cx);
        }
    }
    pub(crate) fn on_catalog(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Offer { rid, peer } => {
                if !key(&rid)
                    || !account::valid_id(&peer)
                    || self.is_local_id(&peer, cx)
                    || !self.live.catalog
                    || self.task_busy()
                    || self.live.engaged()
                    || self.session.is_none()
                    || !cfg!(any(windows, target_os = "macos"))
                {
                    self.transfer_send(json!({"type":"catalog_error","rid":rid}));
                    return;
                }
                let label = self
                    .directory
                    .devices
                    .iter()
                    .find(|d| d.id == peer)
                    .map(|d| format!("{} · {}", crate::ui::device_name(d), peer))
                    .unwrap_or_else(|| peer.clone());
                let checked = self.granted(&peer);
                self.catalog = Catalog::Offer {
                    rid: rid.clone(),
                    peer,
                    label,
                    apps: None,
                    checked,
                };
                self.expire_catalog(rid.clone(), cx);
                cx.spawn(async move |this, cx| {
                    let entries = cx
                        .background_executor()
                        .spawn(async { known_apps::catalog() })
                        .await;
                    let _ = this.update(cx, |v, cx| v.scanned_apps(&rid, entries, cx));
                })
                .detach();
            }
            Event::Result { rid, apps } => {
                let Catalog::Waiting {
                    rid: expected,
                    scope,
                } = &self.catalog
                else {
                    return;
                };
                if rid != *expected {
                    return;
                }
                let valid = self.detail_scope().as_ref() == Some(scope) && valid_list(&apps);
                self.catalog = Catalog::Idle;
                self.receive_catalog(
                    if valid {
                        Ok(apps)
                    } else {
                        Err("设备或应用已变化，请重新选择".into())
                    },
                    cx,
                );
            }
            Event::Error { rid } if self.catalog.matches(&rid) => {
                let waiting = self.catalog.waiting();
                self.catalog = Catalog::Idle;
                if waiting {
                    self.receive_catalog(
                        Err("未收到应用列表，请确认对方已升级、在线并同意分享".into()),
                        cx,
                    );
                }
            }
            _ => return,
        }
        cx.notify();
    }
    fn scanned_apps(&mut self, id: &str, mut entries: Vec<AppEntry>, cx: &mut Context<Self>) {
        let Catalog::Offer {
            rid, apps, checked, ..
        } = &mut self.catalog
        else {
            return;
        };
        if rid != id {
            return;
        }
        entries.retain(AppEntry::valid);
        entries.truncate(48);
        if !checked.is_empty() || entries.is_empty() {
            entries.retain(|a| checked.contains(&a.id));
            self.transfer_send(json!({"type":"catalog_result","rid":id,"apps":entries}));
            self.catalog = Catalog::Idle;
        } else {
            *apps = Some(entries);
            self.foreground(cx);
        }
        cx.notify();
    }
    pub(crate) fn toggle_share(&mut self, id: &str, app: &str, cx: &mut Context<Self>) {
        if let Catalog::Offer {
            rid,
            apps: Some(entries),
            checked,
            ..
        } = &mut self.catalog
            && rid == id
            && entries.iter().any(|a| a.id == app)
        {
            if checked.iter().any(|a| a == app) {
                checked.retain(|a| a != app)
            } else {
                checked.push(app.to_string())
            }
            cx.notify();
        }
    }
    pub(crate) fn decide_share(&mut self, id: &str, allow: bool, cx: &mut Context<Self>) {
        if !self.catalog.matches(id) || self.catalog.waiting() {
            return;
        }
        let Catalog::Offer {
            peer,
            apps,
            checked,
            ..
        } = std::mem::take(&mut self.catalog)
        else {
            return;
        };
        let mut accepted = false;
        let mut saved = false;
        if allow
            && self.active
            && !self.live.engaged()
            && self.live.ready
            && !checked.is_empty()
            && let Some(path) = self.grants_path()
            && let Some(mut apps) = apps
        {
            apps.retain(|a| checked.contains(&a.id));
            if valid_list(&apps) && apps.len() == checked.len() {
                let mut grants = read(&path);
                grants.insert(peer, checked);
                if grants.len() <= 128 && settings::write_config(&path, &json!(grants)).is_ok() {
                    saved = true;
                    accepted =
                        self.transfer_send(json!({"type":"catalog_result","rid":id,"apps":apps}));
                }
            }
        }
        if !accepted {
            self.transfer_send(json!({"type":"catalog_error","rid":id}));
            if allow {
                self.notice = if saved {
                    "授权已保存，但连接已断开，请让对方重试"
                } else {
                    "分享失败，请确认本机可以保存授权并重试"
                }
                .into();
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accept_only_unique_application_ids_and_bounded_display_data() {
        let original = AppEntry {
            id: "a".repeat(32),
            name: "计算器".into(),
            icon: String::new(),
        };
        assert!(valid_list(std::slice::from_ref(&original)));
        assert!(!valid_list(&[original.clone(), original.clone()]));
        assert!(
            !AppEntry {
                id: "files".into(),
                ..original.clone()
            }
            .valid()
        );
        assert!(
            !AppEntry {
                name: "a\u{202e}exe".into(),
                ..original.clone()
            }
            .valid()
        );
        assert!(
            !AppEntry {
                icon: STANDARD.encode(b"bad"),
                ..original.clone()
            }
            .valid()
        );
        let mut value = json!(original);
        value["args"] = json!("anything");
        assert!(serde_json::from_value::<AppEntry>(value).is_err());
    }
    #[test]
    fn persisted_grants_separate_devices_and_can_be_revoked() {
        let path = std::env::temp_dir().join(format!("lp-grant-{}.json", uuid::Uuid::new_v4()));
        let app = "b".repeat(32);
        settings::write_config(&path, &json!({"1234567890":[app]})).unwrap();
        let grants = read(&path);
        assert_eq!(grants["1234567890"], [app]);
        assert!(!grants.contains_key("1234567891"));
        settings::write_config(&path, &json!({})).unwrap();
        assert!(read(&path).is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    #[ignore = "本机应用目录实测，仅核验目录和图标，不启动、不联网"]
    fn local_catalog_round_trip_without_launching() {
        let start = std::time::Instant::now();
        let entries = known_apps::catalog();
        let scan = start.elapsed();
        assert!(valid_list(&entries));
        let wire = serde_json::to_vec(
            &json!({"type":"catalog_result","rid":"a".repeat(32),"apps":entries}),
        )
        .unwrap();
        assert!(wire.len() <= 416 * 1024);
        let Event::Result { apps, .. } = serde_json::from_slice(&wire).unwrap() else {
            panic!()
        };
        assert!(apps == entries);
        let next = std::time::Instant::now();
        if let Some(app) = apps.first() {
            assert!(known_apps::resolve(&app.id).is_ok());
        }
        println!(
            "应用目录核验 {} 项，{} 个图标，{} 字节，扫描 {:?}，单项复核 {:?}",
            apps.len(),
            apps.iter().filter(|a| !a.icon.is_empty()).count(),
            wire.len(),
            scan,
            next.elapsed()
        );
    }
}
