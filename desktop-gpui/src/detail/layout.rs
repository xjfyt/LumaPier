//! Site, account and device isolate shortcuts. A stored value cannot introduce
//! paths or arguments into the launch request. Only opaque app IDs are sent.
use super::*;
use gpui_kit_assets::IconName as Symbol;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) const PINNED: usize = 4;

gpui_kit_assets::icon_assets!(ToolIcons, [FolderSync, RotateCw, Power, GripVertical]);
pub(super) fn icon(name: Symbol) -> Icon {
    match ToolIcons.load(&name.path()) {
        Ok(Some(data)) => Icon::default().data(&data),
        _ => Icon::new(name),
    }
}

pub(super) const LIMIT: usize = 48;
const MAX_FILE: u64 = 512 * 1024;

// Keep a single GPUI image per app. Hover, filtering and dragging only clone
// the Arc; none of them parse the bytes or create a fresh image ID.
pub(crate) fn app_icon(app: &AppEntry) -> Option<Arc<Image>> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    if app.icon.is_empty() || app.icon.len() > 8192 {
        return None;
    }
    let bytes = STANDARD.decode(&app.icon).ok()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0 \0\0\0 ") {
        return None;
    }
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

pub(crate) fn app_badge(app: &AppEntry, icon: Option<Arc<Image>>, size: f32) -> Div {
    let badge = h_flex().flex_none().justify_center().size(px(size));
    if let Some(picture) = icon {
        badge.child(img(picture).size_full().object_fit(ObjectFit::Contain))
    } else {
        badge
            .rounded(px(size * 0.23))
            .bg(rgb(0xe2ebff))
            .text_color(rgb(0x3064c9))
            .text_size(px(size * 0.46))
            .font_weight(FontWeight::MEDIUM)
            .child(app.name.chars().next().unwrap_or('?').to_string())
    }
}

pub(super) struct Listed {
    pub(super) entry: AppEntry,
    pic: Option<Arc<Image>>,
}

impl Listed {
    pub(super) fn new(entry: AppEntry) -> Arc<Self> {
        Arc::new(Self {
            pic: app_icon(&entry),
            entry,
        })
    }
    pub(super) fn badge(&self, size: f32) -> Div {
        app_badge(&self.entry, self.pic.clone(), size)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u8,
    tools: [Tool; Tool::ORDER.len()],
    skip: bool,
    apps: Vec<AppEntry>,
}

#[derive(Clone)]
pub(super) struct Layout {
    pub(super) tools: [Tool; Tool::ORDER.len()],
    pub(super) apps: Vec<Arc<Listed>>,
    pub(super) skip: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            tools: Tool::ORDER,
            apps: Vec::new(),
            skip: false,
        }
    }
}

impl Layout {
    pub(super) fn contains(&self, id: &str) -> bool {
        self.apps.iter().any(|app| app.entry.id == id)
    }
    fn load(path: &Path) -> Option<Self> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() > MAX_FILE as usize {
            return None;
        }
        let stored: Stored = serde_json::from_slice(&bytes).ok()?;
        if stored.version != 2
            || !Tool::ORDER.iter().all(|t| stored.tools.contains(t))
            || stored.apps.len() > LIMIT
        {
            return None;
        }
        let mut ids = HashSet::new();
        if !stored
            .apps
            .iter()
            .all(|app| app.valid() && ids.insert(&app.id))
        {
            return None;
        }
        Some(Self {
            tools: stored.tools,
            skip: stored.skip,
            apps: stored.apps.into_iter().map(Listed::new).collect(),
        })
    }
    fn save(&self, path: &Path) -> std::io::Result<()> {
        let data = Stored {
            version: 2,
            tools: self.tools,
            skip: self.skip,
            apps: self.apps.iter().map(|a| a.entry.clone()).collect(),
        };
        settings::write_config(path, &serde_json::to_value(data)?)
    }
}

fn scope(session: &Session, d: &Device) -> String {
    let hash = Sha256::new()
        .chain_update(recent::scope(session))
        .chain_update([0])
        .chain_update(d.id.as_bytes())
        .chain_update([0])
        .chain_update(d.row_id.unwrap_or_default().to_be_bytes())
        .finalize();
    format!("{hash:x}")
}
fn file(scope: &str) -> Option<std::path::PathBuf> {
    Some(
        settings::config_dir()?
            .join("device-tools")
            .join(format!("{scope}.json")),
    )
}

impl DetailState {
    pub(super) fn layout(&self, scope: &str) -> Layout {
        self.layouts
            .borrow_mut()
            .entry(scope.into())
            .or_insert_with(|| {
                file(scope)
                    .and_then(|p| Layout::load(&p))
                    .unwrap_or_default()
            })
            .clone()
    }
}

impl Desktop {
    pub(crate) fn detail_scope(&self) -> Option<String> {
        if self.page != Page::Device {
            return None;
        }
        let d = self.directory.selected()?;
        Some(scope(self.session.as_ref()?, d))
    }

    pub(super) fn save_layout(&mut self, scope: String, layout: Layout, cx: &mut Context<Self>) {
        if self.detail_scope().as_deref() != Some(scope.as_str()) {
            return;
        }
        if !file(&scope).is_some_and(|p| layout.save(&p).is_ok()) {
            self.notice = "本机无法保存设置，重新打开应用后会恢复原样".into();
        }
        self.details.layouts.get_mut().insert(scope, layout);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{AppEntry, Layout, Listed, Tool, account, scope, settings};
    use std::fs;

    #[test]
    fn layout_keys_depend_on_origin_account_and_device_without_storing_names_or_ids() {
        let mut session = account::fixture_session();
        let mut device = account::fixture("1234567890", "Desk", "Windows", Some(true));
        let key = scope(&session, &device);
        assert!(key.len() == 64 && key.chars().all(|c| c.is_ascii_hexdigit()));
        device.name = "renamed".into();
        assert_eq!(key, scope(&session, &device));
        device.id = "9876543210".into();
        assert_ne!(key, scope(&session, &device));
        device.id = "1234567890".into();
        device.row_id = Some(2);
        assert_ne!(key, scope(&session, &device));
        device.row_id = Some(1);
        session.site = "https://other.example.org".into();
        assert_ne!(key, scope(&session, &device));
        session.site = "https://example.org".into();
        session.guid = "other".into();
        assert_ne!(key, scope(&session, &device));
    }

    #[test]
    fn layout_rejects_unknown_programs_and_invalid_tool_orders() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = root.join("layout.json");
        let mut layout = Layout::default();

        let item = Listed::new(AppEntry {
            id: "a".repeat(32),
            name: "画图".into(),
            icon: String::new(),
        });
        layout.apps.push(item.clone());
        let mut draft = layout.clone();
        draft.skip = true;
        draft.tools.swap(0, 5);
        draft.save(&path).unwrap();
        let loaded = Layout::load(&path).unwrap();
        assert!(loaded.skip);
        assert_eq!(layout.tools, Tool::ORDER);
        assert_eq!(loaded.tools, draft.tools);
        assert_eq!(loaded.apps[0].entry, item.entry);
        draft.apps.push(item);
        draft.save(&path).unwrap();
        assert!(Layout::load(&path).is_none());
        draft.apps.pop();
        draft.save(&path).unwrap();
        let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        doc["apps"][0]["id"] = serde_json::json!("files");
        settings::write_config(&path, &doc).unwrap();
        assert!(Layout::load(&path).is_none());
        draft.tools[1] = draft.tools[0];
        draft.save(&path).unwrap();
        assert!(Layout::load(&path).is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
