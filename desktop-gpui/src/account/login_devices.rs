use super::{BAD_RESPONSE, Session, request, required};
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
};

/// A signed-in desktop, not a connection target. The number is an account
/// session row, never a remote ID. Names are self-reported by other clients.
#[derive(Clone)]
pub struct LoginDevice {
    pub session_id: i32,
    pub name: String,
    pub platform: String,
    pub current: bool,
    pub created_at: i64,
    pub expires_at: i64,
    // Do not keep signed-out credentials alive. A stale dialog cannot revoke
    // a row with the same number after switching accounts or servers.
    source: Weak<str>,
}

impl Session {
    /// Server cap: 100 most recent desktop sessions including this one.
    pub fn login_devices(&self) -> Result<Vec<LoginDevice>, String> {
        let response = request(
            self.api
                .get("login-devices")
                .bearer_auth(self.token.as_ref()),
            "该站点暂不支持查询登录设备",
        )?;
        let rows = response["data"]
            .as_array()
            .filter(|rows| !rows.is_empty() && rows.len() <= 100)
            .ok_or(BAD_RESPONSE)?;
        let mut seen = HashSet::new();
        let mut devices = Vec::with_capacity(rows.len());
        for row in rows {
            let session_id = row["session_id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|&n| n > 0 && seen.insert(n))
                .ok_or(BAD_RESPONSE)?;
            let current = row["current"].as_bool().ok_or(BAD_RESPONSE)?;
            if current != devices.is_empty() {
                return Err(BAD_RESPONSE.into());
            }
            let name = required(row, "name")?;
            // Legacy native login logs may omit the operating system.
            let platform = match row["platform"].as_str() {
                Some("") => "未知系统",
                _ => required(row, "platform")?,
            };
            if name.len() > 256 || platform.len() > 128 {
                return Err(BAD_RESPONSE.into());
            }
            devices.push(LoginDevice {
                session_id,
                name: name.to_owned(),
                platform: platform.to_owned(),
                current,
                created_at: row["created_at"].as_i64().ok_or(BAD_RESPONSE)?,
                expires_at: row["expires_at"].as_i64().ok_or(BAD_RESPONSE)?,
                source: Arc::downgrade(&self.token),
            });
        }
        Ok(devices)
    }

    pub fn revoke_login(&self, device: &LoginDevice) -> Result<(), String> {
        if device.current {
            return Err("请通过本机的退出登录操作结束此会话".into());
        }
        if device.session_id <= 0 || !device.source.ptr_eq(&Arc::downgrade(&self.token)) {
            return Err("登录状态已变化，请刷新后重试".into());
        }
        let url = format!(
            "{}/api/login-devices/{}/revoke",
            self.api.origin, device.session_id
        );
        let response = request(
            self.api.client.post(url).bearer_auth(self.token.as_ref()),
            "无法退出这台设备，请刷新登录列表",
        )?;
        if response["revoked"] != true {
            return Err(BAD_RESPONSE.into());
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn fixture_login(
        &self,
        session_id: i32,
        name: &str,
        platform: &str,
        current: bool,
    ) -> LoginDevice {
        LoginDevice {
            session_id,
            name: name.to_owned(),
            platform: platform.to_owned(),
            current,
            created_at: 1_750_000_000,
            expires_at: 1_750_003_600,
            source: Arc::downgrade(&self.token),
        }
    }
}
