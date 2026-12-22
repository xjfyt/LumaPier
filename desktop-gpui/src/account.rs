//! Native account API. The GPUI host runs each operation on a background worker.
//! No console cookies, saved passwords or configuration from another host are used.
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder, Response},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use url::Url;

mod identity;
mod login_devices;
mod remembered;
mod socket;
pub use identity::{local_name, local_platform};
pub use login_devices::LoginDevice;
pub use remembered::{CAN_REMEMBER, forget_site, restore};

#[cfg(test)]
mod tests;

pub const EXPIRED: &str = "登录已失效，请重新登录";
const BAD_RESPONSE: &str = "站点返回的数据不完整，请检查服务端版本";
const BAD_SITE: &str = "请输入 HTTPS 站点根地址，例如 https://example.com";
const SSO_TIMEOUT: &str = "网页授权超时，请重新发起";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const SSO_WINDOW: Duration = Duration::from_secs(180);
const UPGRADE: &str = "站点未提供桌面设备服务，请升级 LumaPierServer 后重试";
const MAX_RESPONSE_SIZE: u64 = 2 * 1024 * 1024;
const MAX_DEVICES: usize = 10_000;

/// Never normalize arbitrary path components away before validating the site.
pub fn normalize_site(site: &str) -> Result<String, String> {
    let raw = site.trim();
    let (scheme, host) = raw.split_once("://").ok_or(BAD_SITE)?;
    let authority = host.strip_suffix('/').unwrap_or(host);
    if !scheme.eq_ignore_ascii_case("https")
        || authority.is_empty()
        || authority.contains(['@', '/', '\\', '#', '?', '%'])
        || authority.ends_with(':')
        || authority
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(BAD_SITE.into());
    }
    let parsed = Url::parse(raw).map_err(|_| BAD_SITE)?;
    if !parsed.has_host() || parsed.port() == Some(0) {
        return Err(BAD_SITE.into());
    }
    Ok(parsed.origin().ascii_serialization())
}

#[derive(Clone)]
struct Api {
    origin: String,
    client: Client,
    installation: OnceLock<String>,
}

impl Api {
    fn new(site: &str) -> Result<Self, String> {
        let origin = normalize_site(site)?;
        let client = Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(6))
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| "无法初始化安全连接")?;
        Ok(Self {
            origin,
            client,
            installation: OnceLock::new(),
        })
    }

    fn get(&self, endpoint: &str) -> RequestBuilder {
        self.client.get(format!("{}/api/{endpoint}", self.origin))
    }

    fn post(&self, endpoint: &str, value: &Value) -> RequestBuilder {
        self.client
            .post(format!("{}/api/{endpoint}", self.origin))
            .json(value)
    }
}

// Never return the raw HTTP error, URL or response body to a UI or log.
// The native auth-query URL contains the private, one-time polling code.
fn request(req: RequestBuilder, rejected: &str) -> Result<Value, String> {
    read_response(send(req)?, rejected)
}

fn send(req: RequestBuilder) -> Result<Response, String> {
    req.header("Cache-Control", "no-store").send().map_err(|e| {
        if e.is_timeout() {
            "请求超时，请检查网络".into()
        } else {
            "无法连接站点，请检查地址、网络和证书".into()
        }
    })
}

fn read_response(response: Response, rejected: &str) -> Result<Value, String> {
    match response.status() {
        StatusCode::UNAUTHORIZED => return Err(EXPIRED.into()),
        StatusCode::FORBIDDEN => return Err("当前账户没有执行此操作的权限".into()),
        StatusCode::CONFLICT => return Err("设备状态已更新，请刷新设备列表".into()),
        StatusCode::TOO_MANY_REQUESTS => return Err("请求过于频繁，请稍后再试".into()),
        status if status.is_server_error() => return Err("站点暂不可用，请稍后再试".into()),
        status if !status.is_success() => return Err(rejected.to_owned()),
        _ => {}
    }
    let mut body = Vec::new();
    response
        .take(MAX_RESPONSE_SIZE + 1)
        .read_to_end(&mut body)
        .map_err(|_| BAD_RESPONSE)?;
    if body.len() as u64 > MAX_RESPONSE_SIZE {
        return Err(BAD_RESPONSE.into());
    }
    let value: Value = serde_json::from_slice(&body).map_err(|_| BAD_RESPONSE)?;
    if value["code"].as_i64().is_some_and(|code| code != 0) {
        return Err(rejected.to_owned());
    }
    Ok(value)
}

fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| BAD_RESPONSE.to_string())
}

// Keep secrets private and out of Debug representations. Only the native
// vault may persist a completed session, never a password or MFA challenge.
#[derive(Clone)]
pub struct Session {
    api: Api,
    token: Arc<str>,
    persistence: Arc<remembered::Persistence>,
    local_id: Arc<OnceLock<String>>,
    pub site: String,
    pub username: String,
    pub guid: String,
}

#[derive(Clone)]
pub struct Challenge {
    api: Api,
    secret: Arc<str>,
    guid: String,
    totp: bool,
}

#[derive(Clone)]
pub enum LoginStep {
    SignedIn(Session),
    Verify(Challenge),
}

fn login_step(api: &Api, result: &Value) -> Result<LoginStep, String> {
    if !result["error"].is_null() {
        return Err("登录未完成，请重试".into());
    }
    let user = &result["user"];
    let guid = required(user, "guid")?.to_string();
    let kind = required(result, "type")?;
    match kind {
        "access_token"
            if ["secret", "tfa_type"]
                .iter()
                .all(|&key| result[key].is_null() || result[key] == "") =>
        {
            Ok(LoginStep::SignedIn(Session {
                api: api.clone(),
                persistence: Arc::default(),
                local_id: Arc::default(),
                token: required(result, "access_token")?.into(),
                site: api.origin.clone(),
                username: required(user, "name")?.to_string(),
                guid,
            }))
        }
        "email_check" if result["access_token"].is_null() || result["access_token"] == "" => {
            let totp = match required(result, "tfa_type")? {
                "tfa_check" => true,
                "email_check" => false,
                _ => return Err(BAD_RESPONSE.into()),
            };
            Ok(LoginStep::Verify(Challenge {
                api: api.clone(),
                secret: required(result, "secret")?.into(),
                totp,
                guid,
            }))
        }
        _ => Err(BAD_RESPONSE.into()),
    }
}

fn device_info(api: &Api) -> Result<Value, String> {
    // The installation UUID supports registration on the authenticated account.
    // Only the server-issued ID can route a call. Never route by this label.
    let name = local_name();
    let installation = identity::login_id(&api.origin)?;
    if api.installation.get_or_init(|| installation.clone()) != &installation {
        return Err("本机标识已变化，请重新登录".into());
    }
    Ok(json!({
        "id": format!("{}{name}", identity::PREFIX),
        "uuid": installation,
        "deviceInfo": {"type":"client", "name":name, "os":local_platform()}
    }))
}

pub fn login(site: &str, username: &str, password: &str) -> Result<LoginStep, String> {
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return Err("请填写账号和密码".into());
    }
    login_with_api(Api::new(site)?, username, password)
}

fn login_with_api(api: Api, username: &str, password: &str) -> Result<LoginStep, String> {
    let mut payload = device_info(&api)?;
    payload["type"] = json!("account");
    payload["username"] = json!(username);
    payload["password"] = json!(password);
    let result = request(
        api.post("login", &payload),
        "登录失败，请核对账号和密码，或使用单点登录",
    )?;
    login_step(&api, &result)
}

impl Challenge {
    pub fn is_totp(&self) -> bool {
        self.totp
    }

    pub fn verify(&self, code: &str) -> Result<LoginStep, String> {
        let code = code.trim();
        if code.is_empty() {
            return Err("请输入验证码".into());
        }
        let field = if self.totp {
            "tfaCode"
        } else {
            "verificationCode"
        };
        let body = json!({"secret":self.secret.as_ref(), (field):code});
        let result = request(self.api.post("login", &body), "验证码无效或已过期，请重试")?;
        match login_step(&self.api, &result)? {
            LoginStep::SignedIn(session) if self.guid == session.guid => {
                Ok(LoginStep::SignedIn(session))
            }
            _ => Err(BAD_RESPONSE.into()),
        }
    }
}

fn read_providers(value: &Value) -> Result<Vec<String>, String> {
    let mut providers = Vec::new();
    for line in value
        .as_array()
        .ok_or(BAD_RESPONSE)?
        .iter()
        .filter_map(Value::as_str)
    {
        let mut add = |name: &str| {
            let name = name.trim();
            if !name.is_empty()
                && name.len() <= 128
                && !name.chars().any(char::is_control)
                && !providers.iter().any(|seen| seen == name)
            {
                providers.push(name.to_owned());
            }
        };
        if let Some(name) = line.strip_prefix("oidc/") {
            add(name);
        } else if let Some(json) = line.strip_prefix("common-oidc/")
            && let Ok(items) = serde_json::from_str::<Vec<Value>>(json)
        {
            for item in items {
                if let Some(name) = item["name"].as_str() {
                    add(name);
                }
            }
        }
    }
    Ok(providers)
}

pub fn providers(site: &str) -> Result<Vec<String>, String> {
    let api = Api::new(site)?;
    read_providers(&request(api.get("login-options"), "无法查询站点登录方式")?)
}

#[derive(Clone)]
pub struct BrowserLogin {
    api: Api,
    code: Arc<str>,
    started: Instant,
    pub url: String,
}

fn browser_link(site: &str, provider: &str, value: &str) -> Result<String, String> {
    let link = Url::parse(value).map_err(|_| BAD_RESPONSE)?;
    if link.scheme() != "https"
        || !link.has_host()
        || !link.username().is_empty()
        || link.password().is_some()
        || (provider == "webauth" && link.origin().ascii_serialization() != site)
    {
        return Err("站点返回的授权地址无效".into());
    }
    Ok(link.to_string())
}

pub fn begin_sso(site: &str, provider: &str) -> Result<BrowserLogin, String> {
    begin_sso_with_api(Api::new(site)?, provider)
}

fn begin_sso_with_api(api: Api, provider: &str) -> Result<BrowserLogin, String> {
    let mut payload = device_info(&api)?;
    payload["op"] = json!(provider);
    payload["apiDomain"] = json!(api.origin);
    let result = request(api.post("oidc/auth", &payload), "暂时无法发起网页授权")?;
    Ok(BrowserLogin {
        url: browser_link(&api.origin, provider, required(&result, "url")?)?,
        code: required(&result, "code")?.into(),
        started: Instant::now(),
        api,
    })
}

impl BrowserLogin {
    /// One poll per call. The window owns the schedule and cancels it on navigation.
    pub fn poll(&self) -> Result<Option<LoginStep>, String> {
        let remaining = SSO_WINDOW.saturating_sub(self.started.elapsed());
        if remaining.is_zero() {
            return Err(SSO_TIMEOUT.into());
        }
        let poll = self
            .api
            .get("oidc/auth-query")
            .timeout(remaining.min(REQUEST_TIMEOUT))
            .query(&[("code", self.code.as_ref())]);
        let result = request(poll, "授权未完成或已过期，请检查账号绑定后重新授权")?;
        if self.started.elapsed() >= SSO_WINDOW {
            return Err(SSO_TIMEOUT.into());
        }
        if result["error"] == "No authed oidc is found" {
            return Ok(None);
        }
        login_step(&self.api, &result).map(Some)
    }
}

#[derive(Clone)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub alias: String,
    pub platform: String,
    pub online: Option<bool>,
    pub row_id: Option<i32>,
    pub favorite: Option<bool>,
    preference_version: Option<u64>,
}

#[cfg(test)]
pub fn fixture_session() -> Session {
    let api = Api::new("https://example.org").expect("test HTTP client");
    Session {
        site: api.origin.clone(),
        api,
        token: "test-token".into(),
        persistence: Arc::default(),
        local_id: Arc::default(),
        username: "Alex".into(),
        guid: "123".into(),
    }
}

#[cfg(test)]
pub fn fixture(id: &str, name: &str, platform: &str, online: Option<bool>) -> Device {
    Device {
        id: id.to_owned(),
        name: name.to_owned(),
        alias: String::new(),
        platform: platform.to_owned(),
        online,
        row_id: Some(1),
        favorite: None,
        preference_version: None,
    }
}

fn valid_label(text: &str) -> bool {
    text.chars().count() <= 128
        && !text.chars().any(|ch| {
            ch.is_control() || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 10 && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit())
}

fn device_id<'a>(data: &'a Value, key: &str) -> Result<&'a str, String> {
    let id = required(data, key)?;
    if !valid_id(id) {
        return Err(BAD_RESPONSE.into());
    }
    Ok(id)
}

impl Session {
    // Keep the registered identity consistent across the UI, periodic refresh
    // and live transport, including reconnects on a clone of this session.
    fn confirm_local_id(&self, id: &str) -> Result<(), String> {
        if self.local_id.get_or_init(|| id.to_owned()) != id {
            return Err("本机设备 ID 已变化，请重新登录".into());
        }
        Ok(())
    }

    pub fn register(&self) -> Result<String, String> {
        let result = request(
            self.api
                .post("desktop/register", &json!({}))
                .bearer_auth(self.token.as_ref()),
            UPGRADE,
        )?;
        if result["code"] != 0 {
            return Err(UPGRADE.into());
        }
        let id = device_id(&result, "id")?;
        self.confirm_local_id(id)?;
        Ok(id.to_owned())
    }

    fn owned_device(&self, row: &Value) -> Result<Device, String> {
        if row["status"] != 1
            || row["owned"] != true
            || row["owner_guid"].as_str() != Some(&self.guid)
        {
            return Err("设备归属已变更，请重新登录并刷新列表".into());
        }
        let id = device_id(row, "id")?;
        let row_id = row["row_id"]
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n > 0)
            .ok_or(BAD_RESPONSE)?;
        let pref = &row["preference"];
        if pref["id"] != id {
            return Err(BAD_RESPONSE.into());
        }
        let alias = pref["alias"].as_str().ok_or(BAD_RESPONSE)?.trim();
        let info = &row["info"];
        let name = if alias.is_empty() {
            required(info, "device_name")?
        } else {
            alias
        };
        if !valid_label(name) {
            return Err(BAD_RESPONSE.into());
        }
        Ok(Device {
            id: id.to_owned(),
            name: name.to_owned(),
            alias: alias.to_owned(),
            platform: required(info, "os")?.to_owned(),
            online: Some(row["online"].as_bool().ok_or(BAD_RESPONSE)?),
            row_id: Some(row_id),
            favorite: Some(pref["favorite"].as_bool().ok_or(BAD_RESPONSE)?),
            preference_version: Some(pref["version"].as_u64().ok_or(BAD_RESPONSE)?),
        })
    }

    pub fn directory(&self) -> Result<(Device, Vec<Device>), String> {
        let result = request(
            self.api
                .get("desktop/devices")
                .bearer_auth(self.token.as_ref()),
            UPGRADE,
        )?;
        if result["code"] != 0 {
            return Err(UPGRADE.into());
        }
        let local_id = device_id(&result, "local_id")?;
        let rows = result["data"]
            .as_array()
            .filter(|rows| rows.len() <= MAX_DEVICES)
            .ok_or(BAD_RESPONSE)?;
        if result.get("scope").is_some_and(|scope| scope != "owned")
            || result.get("total").is_some_and(|total| total != rows.len())
        {
            return Err(BAD_RESPONSE.into());
        }
        let mut local = None;
        let mut devices = Vec::with_capacity(rows.len());
        let mut ids = HashSet::new();
        let mut records = HashSet::new();
        for row in rows {
            let device = self.owned_device(row)?;
            if !ids.insert(device.id.clone()) || !records.insert(device.row_id) {
                return Err("设备编号重复，请刷新后重新选择".into());
            }
            if device.id == local_id {
                local = Some(device);
            } else {
                devices.push(device);
            }
        }
        let local = local.ok_or(BAD_RESPONSE)?;
        self.confirm_local_id(local_id)?;
        Ok((local, devices))
    }

    pub fn set_favorite(&self, device: &Device, favorite: bool) -> Result<(), String> {
        self.save_preference(device, "favorite", json!(favorite))
    }

    pub fn set_alias(&self, device: &Device, alias: &str) -> Result<(), String> {
        if !valid_label(alias) {
            return Err("别名最多 128 个字符，不能包含控制字符".into());
        }
        self.save_preference(device, "alias", json!(alias.trim()))
    }

    // Preserve changes made by other devices with a versioned partial write.
    fn save_preference(&self, device: &Device, field: &str, value: Value) -> Result<(), String> {
        let version = device
            .preference_version
            .ok_or("该站点不支持同步设备偏好")?;
        let body = json!({"id":device.id,"expected_version":version,(field):value});
        let result = request(
            self.api
                .post("desktop/preference", &body)
                .bearer_auth(self.token.as_ref()),
            "无法更新设备偏好，请刷新设备列表",
        )?;
        if result["code"] != 0
            || result["id"] != device.id
            || result[field] != value
            || version
                .checked_add(1)
                .is_none_or(|n| result["version"] != n)
        {
            return Err(BAD_RESPONSE.into());
        }
        Ok(())
    }

    pub fn logout(&self) -> Result<(), String> {
        let request_builder = self
            .api
            .post("logout", &json!({}))
            .bearer_auth(self.token.as_ref());
        match request(request_builder, "服务器未确认退出") {
            Ok(Value::Null) => Ok(()),
            Err(reason) if reason == EXPIRED => Ok(()),
            Err(reason) => Err(reason),
            _ => Err(BAD_RESPONSE.into()),
        }
    }
}
