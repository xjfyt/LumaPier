//! A controller login is not a host identity. Only an explicit, owned device
//! record from this site and account may be hidden as the local endpoint.
use super::*;
use component::{Disableable, IconName as Glyph, button::Button, h_flex, input::Input};
use gpui_kit::prelude::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn path(session: &Session) -> Option<PathBuf> {
    Some(
        settings::config_dir()?
            .join("local-peer")
            .join(format!("{}.json", recent::scope(session))),
    )
}

fn lookup(file: &Path, devices: &[Device]) -> std::io::Result<Option<usize>> {
    let data = match settings::read_config(file) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if data["row"].is_null() {
        return Ok(None);
    }
    let index = devices
        .iter()
        .position(|d| d.row_id.is_some_and(|id| id > 0 && data["row"] == id) && data["id"] == d.id);
    if index.is_none() {
        // Never reapply an orphaned binding after a removal or reassignment.
        persist(file, None)?;
    }
    Ok(index)
}

fn persist(file: &Path, device: Option<&Device>) -> std::io::Result<()> {
    let data = match device {
        Some(d) if d.row_id.is_some_and(|r| r > 0) => json!({"version":1,"id":d.id,"row":d.row_id}),
        Some(_) => return Err(std::io::ErrorKind::InvalidInput.into()),
        None => json!({"version":1,"row":Value::Null}),
    };
    settings::write_config(file, &data)
}

impl Desktop {
    pub(super) fn is_local_id(&self, id: &str, _cx: &Context<Self>) -> bool {
        self.local_peer.as_ref().is_some_and(|d| d.id == id.trim())
    }

    pub(super) fn separate_local_peer(&mut self, devices: &mut Vec<Device>) {
        let Some(file) = self.session.as_ref().and_then(path) else {
            return;
        };
        match lookup(&file, devices) {
            Ok(idx) => self.local_peer = idx.map(|i| devices.remove(i)),
            Err(_) => {
                self.notice = "读取本机标记失败，请在安全设置中重新标记".into();
                if let Some(local) = &self.local_peer {
                    devices.retain(|d| d.id != local.id);
                }
            }
        }
    }

    fn change_local_peer(&mut self, clear: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.session.is_none() {
            return;
        }
        let Some(file) = self.session.as_ref().and_then(path) else {
            self.notice = "无法保存本机标记，请检查本地配置目录".into();
            cx.notify();
            return;
        };
        let id = self.local_id_input.read(cx).value();
        let target = if clear {
            None
        } else {
            let Some(device) = self
                .directory
                .devices
                .iter()
                .find(|d| d.id == id.trim() && d.row_id.is_some_and(|r| r > 0))
            else {
                self.notice = "请填写该账号设备列表中的完整被控 ID".into();
                cx.notify();
                return;
            };
            Some(device)
        };
        if persist(&file, target).is_err() {
            self.notice = "保存本机标记失败，请检查配置目录写入权限".into();
            cx.notify();
            return;
        }
        self.local_id_input
            .update(cx, |input, cx| input.set_value("", w, cx));
        let mut devices = std::mem::take(&mut self.directory.devices);
        devices.extend(self.local_peer.take());
        self.apply_directory(devices, cx);
        self.listing.reset_scroll();
        self.notice = if clear {
            "已取消本机标记"
        } else {
            "已从远程设备中排除本机"
        }
        .into();
        cx.notify();
    }

    pub(super) fn local_peer_setting(&self, cx: &Context<Self>) -> Div {
        let clear = self.local_peer.is_some();
        let note = self
            .local_peer
            .as_ref()
            .map(|d| format!("{} · {}，已阻止连接本机", ui::device_name(d), d.id))
            .unwrap_or_else(|| "若本机也安装了被控端，可将它从远程列表中排除".into());
        settings::item(
            Glyph::LayoutDashboard,
            "本机被控设备",
            note,
            h_flex()
                .gap_2()
                .when(!clear, |row| {
                    row.child(div().w(px(130.)).child(Input::new(&self.local_id_input)))
                })
                .child(
                    Button::new("mark-local")
                        .label(if clear {
                            "取消标记"
                        } else {
                            "标记为本机"
                        })
                        .disabled(self.busy())
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.change_local_peer(clear, w, cx)),
                        ),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{account, lookup, persist};
    #[test]
    fn exact_record_only_and_reassignment_invalidates_the_marker() {
        let a = account::fixture("111111", "同名工作站", "Windows", Some(true));
        let b = account::fixture("222222", "同名工作站", "Windows", Some(true));
        let file = std::env::temp_dir().join(format!("lp-local-{}.json", uuid::Uuid::new_v4()));
        persist(&file, Some(&a)).unwrap();
        assert_eq!(lookup(&file, &[b, a.clone()]).unwrap(), Some(1));
        let mut changed = a.clone();
        changed.row_id = Some(88);
        assert!(lookup(&file, &[changed]).unwrap().is_none());
        assert!(lookup(&file, std::slice::from_ref(&a)).unwrap().is_none());
        let mut unverifiable = a;
        unverifiable.row_id = None;
        assert!(persist(&file, Some(&unverifiable)).is_err());
        std::fs::remove_file(file).unwrap();
    }
}
