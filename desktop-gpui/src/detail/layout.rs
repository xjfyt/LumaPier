//! Site, account and device isolate shortcuts. A stored value cannot introduce
//! arbitrary application names, paths or arguments into the launch request.
use super::*;
use gpui_kit_assets::IconName as Symbol;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub(super) const PINNED: usize = 4;

gpui_kit_assets::icon_assets!(
    ToolIcons,
    [
        FolderSync,
        RotateCw,
        Power,
        FolderOpen,
        Calculator,
        NotepadText,
        Activity
    ]
);

pub(super) fn icon(name: Symbol) -> Icon {
    match ToolIcons.load(&name.path()) {
        Ok(Some(data)) => Icon::default().data(&data),
        _ => Icon::new(name),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Shortcut {
    Files,
    Notes,
    Calculator,
    Monitor,
}

impl Shortcut {
    pub(super) const ALL: [Self; 4] = [Self::Files, Self::Notes, Self::Calculator, Self::Monitor];
    pub(super) fn info(self) -> (&'static str, &'static str, Symbol, u32) {
        match self {
            Self::Files => ("files", "文件管理器", Symbol::FolderOpen, 0xee9e28),
            Self::Notes => ("notes", "文本编辑", Symbol::NotepadText, 0x347afa),
            Self::Calculator => ("calculator", "计算器", Symbol::Calculator, 0x795fdd),
            Self::Monitor => ("monitor", "系统监视器", Symbol::Activity, 0x099780),
        }
    }

    pub(super) fn badge(self, size: f32) -> Div {
        let (_, _, symbol, color) = self.info();
        h_flex()
            .size(px(size))
            .rounded(px(size * 0.25))
            .justify_center()
            .bg(rgb(color))
            .child(icon(symbol).text_color(white()).size(px(size * 0.56)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    version: u8,
    pub(super) tools: [Tool; Tool::ORDER.len()],
    pub(super) apps: Vec<Shortcut>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            version: 1,
            tools: Tool::ORDER,
            apps: Vec::new(),
        }
    }
}

impl Layout {
    pub(super) fn toggle(&mut self, app: Shortcut) {
        if let Some(i) = self.apps.iter().position(|s| *s == app) {
            self.apps.remove(i);
        } else {
            self.apps.push(app);
        }
    }

    fn load(path: &Path) -> Option<Self> {
        let loaded: Self = serde_json::from_value(settings::read_config(path).ok()?).ok()?;
        if !Tool::ORDER.iter().all(|t| loaded.tools.contains(t))
            || loaded.apps.len() > Shortcut::ALL.len()
            || loaded
                .apps
                .iter()
                .enumerate()
                .any(|(i, a)| loaded.apps[..i].contains(a))
        {
            return None;
        }
        Some(loaded)
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        settings::write_config(path, &serde_json::to_value(self)?)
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
    pub(super) fn detail_scope(&self) -> Option<String> {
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
    use super::{Layout, Shortcut, Tool, account, scope, settings};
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
        layout.toggle(Shortcut::Files);
        layout.toggle(Shortcut::Monitor);
        layout.toggle(Shortcut::Files);
        assert_eq!(layout.apps, [Shortcut::Monitor]);
        let mut draft = layout.clone();
        draft.tools.swap(0, 5);
        draft.toggle(Shortcut::Calculator);
        draft.apps.swap(0, 1);
        assert_eq!(layout.tools, Tool::ORDER);
        assert_eq!(layout.apps, [Shortcut::Monitor]);
        draft.save(&path).unwrap();
        assert_eq!(Layout::load(&path).unwrap(), draft);
        for apps in [
            vec!["arbitrary"],
            vec!["files", "files"],
            vec!["calculator --test"],
        ] {
            let mut doc = settings::read_config(&path).unwrap();
            doc["apps"] = serde_json::json!(apps);
            settings::write_config(&path, &doc).unwrap();
            assert!(Layout::load(&path).is_none());
        }
        draft.tools[1] = draft.tools[0];
        draft.save(&path).unwrap();
        assert!(Layout::load(&path).is_none());
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
