//! A history item means a connection UI was opened, not that a peer accepted it.
//! Names, permissions and presence always come from the current owned directory.
use super::{
    Desktop, Device, Directory, Session, Target,
    directory::{ROW_GAP, ROW_ICON, list_card, list_empty},
    settings,
    ui::{INK, device_name, hint, platform_badge, status, title},
};
use chrono::{DateTime, Local, Utc};
use gpui_kit::{
    component::{
        Disableable, IconName as Glyph,
        button::{Button, ButtonVariants},
        h_flex, v_flex,
    },
    prelude::*,
    *,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: usize = 20;
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    id: String,
    row: i32,
    at: i64,
    watch: bool,
}

impl Entry {
    fn target(&self) -> Target {
        if self.watch {
            Target::Watch
        } else {
            Target::Web
        }
    }

    fn device<'a>(&self, directory: &'a Directory) -> Option<&'a Device> {
        directory
            .devices
            .iter()
            .find(|d| d.row_id == Some(self.row) && d.id == self.id)
    }

    fn parse(value: &Value) -> Option<Self> {
        let id = value["id"].as_str()?;
        let row = i32::try_from(value["row"].as_i64()?).ok()?;
        let at = value["at"].as_i64()?;
        if !(1..=64).contains(&id.len()) || row <= 0 || at <= 0 || at > 253_402_300_799 {
            return None;
        }
        Some(Self {
            id: id.into(),
            row,
            at,
            watch: value["watch"].as_bool()?,
        })
    }

    fn when(&self) -> String {
        let Some(t) = DateTime::from_timestamp(self.at, 0) else {
            return "时间未知".into();
        };
        let local = t.with_timezone(&Local);
        let today = Local::now().date_naive();
        let format = if local.date_naive() == today {
            "今天 %H:%M"
        } else if Some(local.date_naive()) == today.pred_opt() {
            "昨天 %H:%M"
        } else {
            "%Y-%m-%d %H:%M"
        };
        local.format(format).to_string()
    }
}

pub(super) fn scope(session: &Session) -> String {
    // site is the normalized HTTPS origin, never an arbitrary URL or a user name.
    let hash = Sha256::new()
        .chain_update(session.site.as_bytes())
        .chain_update([0])
        .chain_update(session.guid.as_bytes())
        .finalize();
    format!("{hash:x}")
}

fn read(path: &Path) -> io::Result<Vec<Entry>> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut data = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let rows: Vec<Value> = serde_json::from_slice(&data)?;
    let mut items: Vec<Entry> = Vec::new();
    for row in rows {
        let item = Entry::parse(&row).ok_or(io::ErrorKind::InvalidData)?;
        if items.len() == LIMIT || items.iter().any(|e| e.id == item.id) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        items.push(item);
    }
    Ok(items)
}

fn save(path: &Path, entries: &[Entry]) -> io::Result<()> {
    if entries.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        };
    }
    let data = entries
        .iter()
        .map(|e| json!({"id":e.id, "row":e.row, "at":e.at, "watch":e.watch}))
        .collect::<Vec<_>>();
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut out = opts.open(&tmp)?;
    let result = (|| {
        out.write_all(&serde_json::to_vec(&data)?)?;
        out.flush()?;
        drop(out);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

enum Change<'a> {
    Open(Entry),
    Remove(&'a Entry),
    Prune(&'a Directory),
    Clear,
}

impl Change<'_> {
    fn apply(&self, entries: &mut Vec<Entry>) {
        match self {
            Self::Open(e) => {
                entries.retain(|old| old.id != e.id);
                entries.insert(0, e.clone());
                entries.truncate(LIMIT);
            }
            Self::Remove(e) => entries.retain(|old| old != *e),
            Self::Prune(directory) => entries.retain(|e| e.device(directory).is_some()),
            Self::Clear => entries.clear(),
        }
    }
}

// A protocol launch can run in a second process. Re-read under a short,
// non-blocking lock so an old window cannot restore a cleared history.
fn edit(path: &Path, change: &Change<'_>) -> io::Result<Vec<Entry>> {
    if let Some(root) = path.parent() {
        fs::create_dir_all(root)?;
    }
    let guard = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path.with_extension("lock"))?;
    guard.try_lock()?;
    let mut entries = if matches!(change, Change::Clear) {
        Vec::new()
    } else {
        read(path)?
    };
    change.apply(&mut entries);
    save(path, &entries)?;
    Ok(entries)
}

#[derive(Default)]
pub(super) struct Recents {
    owner: Option<String>,
    file: Option<PathBuf>,
    entries: Vec<Entry>,
    warning: Option<&'static str>,
    clearing: bool,
}

impl Recents {
    pub(super) fn can_reopen(&self, device: &Device, target: Target) -> bool {
        !self.clearing
            && self
                .entries
                .iter()
                .any(|e| e.id == device.id && Some(e.row) == device.row_id && e.target() == target)
    }

    pub(super) fn devices<'a>(
        &'a self,
        directory: &'a Directory,
    ) -> impl Iterator<Item = &'a Device> {
        self.entries.iter().filter_map(|e| e.device(directory))
    }

    #[cfg(test)]
    pub(super) fn len_for_test(&self) -> usize {
        self.entries.len()
    }
    pub(super) fn cancel_clear(&mut self) -> bool {
        std::mem::take(&mut self.clearing)
    }

    fn can_clear(&self) -> bool {
        !self.entries.is_empty() || self.warning.is_some() && self.file.is_some()
    }

    fn confirm_clear(&mut self) {
        if self.clearing && self.can_clear() {
            self.update(Change::Clear);
        }
    }

    pub(super) fn sync(&mut self, session: Option<&Session>, directory: &Directory) {
        self.load(session, directory, settings::config_dir());
    }

    fn load(&mut self, session: Option<&Session>, directory: &Directory, root: Option<PathBuf>) {
        let Some(key) = session.map(scope) else {
            *self = Self::default();
            return;
        };
        if self.owner.as_ref() != Some(&key) {
            *self = Self {
                file: root.map(|root| root.join("recent-v1").join(format!("{key}.json"))),
                owner: Some(key),
                ..Default::default()
            };
        }
        if let Some(path) = &self.file {
            match read(path) {
                Ok(rows) => {
                    if self.entries != rows {
                        self.clearing = false;
                    }
                    self.entries = rows;
                    self.warning = None;
                }
                Err(_) => {
                    // Another window may already have cleared the history.
                    self.entries.clear();
                    self.clearing = false;
                    self.warning = Some("读取最近记录失败。可清空本机记录后重试。");
                }
            }
        }
        if self.entries.iter().any(|e| e.device(directory).is_none()) {
            self.update(Change::Prune(directory));
        }
    }

    fn update(&mut self, change: Change<'_>) {
        self.cancel_clear();
        if let Some(path) = &self.file {
            match edit(path, &change) {
                Ok(entries) => {
                    self.entries = entries;
                    self.warning = None;
                }
                Err(_) => {
                    if matches!(change, Change::Prune(_)) {
                        change.apply(&mut self.entries);
                    }
                    self.warning = Some("未能保存更改，请重新读取记录后再试。");
                }
            }
        } else {
            change.apply(&mut self.entries);
            #[cfg(not(test))]
            {
                self.warning = Some("无法访问配置目录，最近记录仅在本次登录期间保留。");
            }
        }
    }

    fn record(
        &mut self,
        session: Option<&Session>,
        directory: &Directory,
        id: &str,
        row: Option<i32>,
        target: Target,
    ) {
        let (Some(session), Some(row)) = (session, row) else {
            return;
        };
        if self.owner.as_ref() != Some(&scope(session)) || row <= 0 || !(1..=64).contains(&id.len())
        {
            return;
        }
        let opened = Entry {
            id: id.to_owned(),
            row,
            at: Utc::now().timestamp(),
            watch: target == Target::Watch,
        };
        if opened.device(directory).is_some() {
            self.update(Change::Open(opened));
        }
    }
}

impl Desktop {
    pub(super) fn note_opened(&mut self, id: &str, row: Option<i32>, target: Target) {
        if !self.settings.remember_devices {
            return;
        }
        self.recent
            .record(self.session.as_ref(), &self.directory, id, row, target);
    }

    pub(super) fn recent_heading(&self, cx: &Context<Self>) -> Div {
        // A second click in the original clear button must land on Cancel.
        let clear_width = px(108.);
        let mut header = h_flex()
            .w_full()
            .gap_2()
            .child(title("最近打开").text_size(px(16.)))
            .child(div().flex_1());
        if self.recent.clearing {
            header = header
                .child(
                    Button::new("erase-history")
                        .danger()
                        .rounded(px(16.))
                        .label("确认清空本机记录")
                        .disabled(self.busy())
                        .on_click(cx.listener(|v, _, _, cx| {
                            if !v.busy() {
                                v.recent.confirm_clear();
                                cx.notify();
                            }
                        })),
                )
                .child(
                    Button::new("keep-history")
                        .ghost()
                        .w(clear_width)
                        .label("取消")
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.recent.cancel_clear();
                            cx.notify();
                        })),
                );
        } else {
            header = header.child(
                Button::new("clear-history")
                    .ghost()
                    .w(clear_width)
                    .icon(Glyph::Delete)
                    .label("清空记录")
                    .disabled(self.busy() || !self.recent.can_clear())
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.busy() && v.recent.can_clear() {
                            v.recent.clearing = true;
                            cx.notify();
                        }
                    })),
            );
        }
        header
    }

    pub(super) fn recent_page(&self, cx: &Context<Self>) -> Div {
        let mut content = v_flex().flex_none().gap(px(ROW_GAP));
        if self.recent.clearing || !self.recent.entries.is_empty() {
            content = content.child(hint(if self.recent.clearing {
                "仅清空这台电脑上当前账号的打开记录，不会移除设备。"
            } else if !self.settings.remember_devices {
                "已暂停记录，可在「设置 → 安全」中重新开启。"
            } else {
                "仅保留本账号在这台电脑上最近打开的 20 台设备。"
            }));
        }
        if let Some(warning) = self.recent.warning {
            content = content.child(
                h_flex()
                    .gap_2()
                    .child(hint(warning).flex_1().min_w_0().text_color(rgb(0xa6530a)))
                    .when(self.recent.file.is_some(), |row| {
                        row.child(
                            Button::new("reload-recent")
                                .label("重新读取")
                                .disabled(self.busy() || self.recent.clearing)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.recent.sync(v.session.as_ref(), &v.directory);
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
        let mut shown = 0;
        for e in &self.recent.entries {
            if let Some(d) = e.device(&self.directory)
                && (self.settings.show_offline || d.online != Some(false))
            {
                content = content.child(self.recent_row(e, d, cx));
                shown += 1;
            }
        }
        if shown == 0 && (self.recent.warning.is_none() || self.recent.file.is_none()) {
            content = content.child(if self.directory_pending {
                self.pending_devices(cx)
            } else if !self.settings.show_offline && !self.recent.entries.is_empty() {
                self.hidden_offline_devices(cx)
            } else if !self.settings.remember_devices {
                list_empty(
                    Glyph::Inbox,
                    "已暂停记录",
                    "可在「设置 → 安全」中重新开启最近打开记录。",
                    Button::new("remember-devices")
                        .label("打开安全设置")
                        .on_click(cx.listener(|v, _, _, cx| v.open_security(cx))),
                )
            } else {
                list_empty(
                    Glyph::Inbox,
                    "还没有打开记录",
                    "打开设备的远程桌面或观看模式后，会在这里显示。",
                    Button::new("browse-devices")
                        .label("查看全部设备")
                        .on_click(cx.listener(|v, _, w, cx| v.show_all_devices(w, cx))),
                )
            });
        }
        content
    }

    fn recent_row(&self, e: &Entry, d: &Device, cx: &Context<Self>) -> Div {
        let selected = e.clone();
        let remove = e.clone();
        let name = device_name(d);
        let (state, color) = status(d);
        let mode = if e.watch {
            "观看模式"
        } else {
            "远程桌面"
        };
        let open = h_flex()
            .id("recent-detail")
            .role(Role::Button)
            .aria_label(format!(
                "打开设备详情，{name}，{}，{state}，上次使用{mode}",
                d.platform
            ))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(16.))
            .gap(px(12.))
            .tab_index(0)
            .rounded(px(13.))
            .focus_visible(|s| s.bg(rgb(0xe7f0ff)))
            .active(|s| s.bg(rgb(0xe7f0ff)))
            .cursor_pointer()
            .child(platform_badge(
                &d.platform,
                d.online != Some(true),
                ROW_ICON,
            ))
            .child(
                v_flex()
                    .gap(px(2.))
                    .min_w_0()
                    .flex_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(INK))
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(name.clone()),
                            )
                            .child(
                                hint(state)
                                    .flex_none()
                                    .text_color(rgb(color))
                                    .text_size(px(12.)),
                            ),
                    )
                    .child(
                        hint(format!("{}   ·   {}", d.id, e.when()))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .truncate(),
                    ),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if selected.device(&v.directory).is_some() {
                    v.select_device(selected.id.clone(), cx);
                }
            }));
        div().child(
            list_card(format!("recent-{}-{}", e.row, e.id).into())
                .h(px(56.))
                .child(open)
                .child(self.list_connection(d, e.target(), cx))
                .child(
                    Button::new("remove-recent")
                        .ghost()
                        .disabled(self.recent.clearing)
                        .size(px(36.))
                        .rounded(px(8.))
                        .icon(Glyph::Close)
                        .tooltip("移除这条记录")
                        .accessibility_label(format!("移除 {name} 的打开记录"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.recent.update(Change::Remove(&remove));
                            cx.notify();
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Directory, LIMIT, MAX_BYTES, Recents, Target, read};
    use crate::account::{fixture, fixture_session};
    use std::{fs, io, path::PathBuf};

    fn devices(count: usize) -> Directory {
        let mut directory = Directory::default();
        directory.replace(
            (1..=count)
                .map(|i| {
                    let mut d = fixture(&i.to_string(), "Account desktop", "Windows", Some(true));
                    d.row_id = Some(i as i32);
                    d
                })
                .collect(),
        );
        directory
    }

    #[test]
    fn only_verified_owned_launches_in_current_account() {
        let session = fixture_session();
        let mut other = session.clone();
        other.guid.push('2');
        let mut directory = devices(2);
        directory.devices[1].row_id = None;
        let mut history = Recents::default();
        history.sync(Some(&session), &directory);
        // Manual assistance carries no binding, even for a known device.
        history.record(Some(&session), &directory, "1", None, Target::Web);
        history.record(Some(&session), &directory, "1", Some(2), Target::Web);
        history.record(Some(&session), &directory, "2", Some(2), Target::Web);
        history.record(Some(&other), &directory, "1", Some(1), Target::Web);
        history.record(None, &directory, "1", Some(1), Target::Web);
        assert!(history.entries.is_empty());
        history.record(Some(&session), &directory, "1", Some(1), Target::Web);
        assert_eq!(history.entries.len(), 1);
        history.sync(None, &directory);
        assert!(history.owner.is_none() && history.entries.is_empty());
    }

    #[test]
    fn reopening_requires_the_same_binding_and_latest_explicit_mode() {
        let session = fixture_session();
        let directory = devices(1);
        let d = &directory.devices[0];
        let mut history = Recents::default();
        history.sync(Some(&session), &directory);
        history.record(Some(&session), &directory, &d.id, d.row_id, Target::Watch);
        assert_eq!(history.entries[0].target(), Target::Watch);
        assert!(history.can_reopen(d, Target::Watch));
        assert!(!history.can_reopen(d, Target::Web));
        let mut replacement = d.clone();
        replacement.row_id = Some(2);
        assert!(!history.can_reopen(&replacement, Target::Watch));
        history.clearing = true;
        assert!(!history.can_reopen(d, Target::Watch));
        history.cancel_clear();
        history.record(Some(&session), &directory, &d.id, d.row_id, Target::Web);
        assert!(history.can_reopen(d, Target::Web));
        assert!(!history.can_reopen(d, Target::Watch));
        history.update(Change::Clear);
        assert!(!history.can_reopen(d, Target::Web));
    }

    #[test]
    fn latest_mode_wins_and_remove_preserves_other_devices() {
        let session = fixture_session();
        let directory = devices(LIMIT + 1);
        let mut history = Recents::default();
        history.sync(Some(&session), &directory);
        for d in &directory.devices {
            history.record(Some(&session), &directory, &d.id, d.row_id, Target::Web);
        }
        history.record(Some(&session), &directory, "2", Some(2), Target::Watch);
        assert_eq!(history.entries.len(), LIMIT);
        let newest = history.entries[0].clone();
        assert!(newest.watch && newest.at > 0 && newest.id == "2");
        assert_eq!(history.entries[1].row, (LIMIT + 1) as i32);
        history.update(Change::Remove(&newest));
        assert_eq!(history.entries.len(), LIMIT - 1);
        assert!(history.entries.iter().all(|e| e.row > 2));
        history.update(Change::Clear);
        assert!(history.entries.is_empty());
    }

    fn scratch() -> PathBuf {
        std::env::temp_dir().join(format!("lp-recents-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn dismissed_clear_cannot_erase_a_record_or_leave_a_clear_action_on_an_empty_list() {
        let session = fixture_session();
        let directory = devices(1);
        let mut history = Recents::default();
        history.load(Some(&session), &directory, None);
        history.record(Some(&session), &directory, "1", Some(1), Target::Web);
        history.clearing = true;
        assert!(history.cancel_clear());
        assert!(!history.cancel_clear());
        history.confirm_clear();
        assert_eq!(history.entries.len(), 1);
        history.clearing = true;
        history.confirm_clear();
        assert!(history.entries.is_empty());
        history.warning = Some("仅在本次登录期间保留");
        assert!(!history.can_clear());
    }

    #[test]
    fn storage_is_scoped_and_prunes_missing_or_rebound_devices() -> io::Result<()> {
        let root = scratch();
        let session = fixture_session();
        let mut directory = devices(3);
        let mut history = Recents::default();
        history.load(Some(&session), &directory, Some(root.clone()));
        for d in &directory.devices {
            history.record(Some(&session), &directory, &d.id, d.row_id, Target::Web);
        }
        let file = history.file.clone().unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.as_object().unwrap().len() == 4));
        assert_eq!(read(&file)?, history.entries);
        let mut other = session.clone();
        other.guid.push('2');
        history.load(Some(&other), &directory, Some(root.clone()));
        assert!(history.entries.is_empty());
        other = session.clone();
        other.site = "https://example.net".into();
        history.load(Some(&other), &directory, Some(root.clone()));
        assert!(history.entries.is_empty());
        directory.devices.pop();
        directory.devices[0].row_id = Some(10);
        directory.devices[1].online = Some(false);
        history.load(Some(&session), &directory, Some(root.clone()));
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].row, 2);
        assert_eq!(read(&file)?, history.entries);
        directory.devices[1].row_id = None;
        history.load(Some(&session), &directory, Some(root.clone()));
        assert!(history.entries.is_empty() && !file.exists());
        fs::remove_file(file.with_extension("lock"))?;
        fs::remove_dir(root.join("recent-v1"))?;
        fs::remove_dir(root)
    }

    #[test]
    fn stale_windows_do_not_restore_cleared_rows_and_bad_files_need_explicit_reset()
    -> io::Result<()> {
        let root = scratch();
        let session = fixture_session();
        let directory = devices(2);
        let mut first = Recents::default();
        let mut second = Recents::default();
        first.load(Some(&session), &directory, Some(root.clone()));
        first.record(Some(&session), &directory, "1", Some(1), Target::Web);
        second.load(Some(&session), &directory, Some(root.clone()));
        first.update(Change::Clear);
        second.record(Some(&session), &directory, "2", Some(2), Target::Watch);
        let file = first.file.clone().unwrap();
        let entries = read(&file)?;
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].row, 2);
        let guard = fs::File::open(file.with_extension("lock"))?;
        guard.try_lock()?;
        second.update(Change::Clear);
        assert!(second.warning.is_some());
        assert_eq!(read(&file)?, entries);
        drop(guard);
        second.load(Some(&session), &directory, Some(root.clone()));
        assert!(second.warning.is_none());
        assert_eq!(second.entries, entries);
        fs::write(&file, vec![0; MAX_BYTES as usize + 1])?;
        second.load(Some(&session), &directory, Some(root.clone()));
        assert!(second.warning.is_some() && second.entries.is_empty());
        assert!(second.can_clear());
        first.record(Some(&session), &directory, "1", Some(1), Target::Web);
        assert_eq!(fs::metadata(&file)?.len(), MAX_BYTES + 1);
        first.update(Change::Clear);
        assert!(first.warning.is_none() && !file.exists());
        fs::remove_file(file.with_extension("lock"))?;
        fs::remove_dir(root.join("recent-v1"))?;
        fs::remove_dir(root)
    }
}
