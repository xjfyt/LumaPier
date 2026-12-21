//! Native account API. The GPUI host runs each operation on a background worker.
//! No console cookies, saved passwords or configuration from another host are used.
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::Read,
    sync::Arc,
    time::{Duration, Instant},
};
use url::Url;

mod identity;
mod login_devices;
pub use identity::{local_name, local_platform};
pub use login_devices::LoginDevice;

#[cfg(test)]
mod tests;

pub const EXPIRED: &str = "登录已失效，请重新登录";
const BAD_RESPONSE: &str = "站点返回的数据不完整，请检查服务端版本";
const BAD_SITE: &str = "请输入 HTTPS 站点根地址，例如 https://example.com";
const SSO_TIMEOUT: &str = "网页授权超时，请重新发起";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const SSO_WINDOW: Duration = Duration::from_secs(180);
const DIRECTORY_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_RESPONSE_SIZE: u64 = 2 * 1024 * 1024;
const PAGE_SIZE: usize = 100;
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
        Ok(Self { origin, client })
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
    let response = req
        .header("Cache-Control", "no-store")
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "请求超时，请检查网络"
            } else {
                "无法连接站点，请检查地址、网络和证书"
            }
        })?;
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

// Keep secrets private, in memory only, and out of Debug representations.
#[derive(Clone)]
pub struct Session {
    api: Api,
    token: Arc<str>,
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

fn device_info(api: &Api) -> Value {
    // A login device is not a peer. Its name and random label are not proof
    // of ownership and must never be used to select a remote control target.
    let name = local_name();
    json!({
        "id": format!("{}{name}", identity::PREFIX),
        "uuid": identity::login_id(&api.origin),
        "deviceInfo": {"type":"client", "name":name, "os":local_platform()}
    })
}

pub fn login(site: &str, username: &str, password: &str) -> Result<LoginStep, String> {
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return Err("请填写账号和密码".into());
    }
    login_with_api(Api::new(site)?, username, password)
}

fn login_with_api(api: Api, username: &str, password: &str) -> Result<LoginStep, String> {
    let mut payload = device_info(&api);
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
    let mut payload = device_info(&api);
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

impl Session {
    fn owned_device(&self, row: &Value, scoped: bool) -> Result<Option<Device>, String> {
        if row["status"] != 1 {
            return Ok(None);
        }
        let id = required(row, "id")?;
        // Old servers ignore scope and can return the entire shared group,
        // or every account to an administrator. Only match an exact login name
        // for display. No legacy record can prove a binding for account launch.
        let row_id = if scoped {
            if row["owned"] != true || row["owner_guid"].as_str() != Some(&self.guid) {
                return Err("设备归属已变更，请重新登录并刷新列表".into());
            }
            let id = row["row_id"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .filter(|n| *n > 0);
            Some(id.ok_or(BAD_RESPONSE)?)
        } else {
            if row["user_name"].as_str() != Some(&self.username)
                || row["owned"] == false
                || row
                    .get("owner_guid")
                    .is_some_and(|g| g.as_str() != Some(&self.guid))
            {
                return Ok(None);
            }
            None
        };
        let pref = &row["preference"];
        let has_pref = scoped && pref["id"].as_str() == Some(id);
        let alias = if has_pref {
            pref["alias"].as_str()
        } else {
            None
        };
        let name = [
            alias,
            row["note"].as_str(),
            row["info"]["device_name"].as_str(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or(id);
        let version = pref["version"].as_u64().filter(|_| has_pref);
        Ok(Some(Device {
            id: id.to_owned(),
            name: name.to_owned(),
            alias: alias.unwrap_or_default().to_owned(),
            platform: row["info"]["os"].as_str().unwrap_or_default().to_owned(),
            online: row["online"].as_bool(),
            row_id,
            favorite: version.and_then(|_| pref["favorite"].as_bool()),
            preference_version: version,
        }))
    }

    pub fn directory(&self) -> Result<Vec<Device>, String> {
        // One total budget for all pages, including legacy group listings.
        let started = Instant::now();
        let mut devices = Vec::new();
        let mut seen = HashSet::new();
        let mut count = 0;
        let mut expected = None;
        for page in 1..=MAX_DEVICES.div_ceil(PAGE_SIZE) {
            let remaining = DIRECTORY_TIMEOUT.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err("同步设备超时，请刷新重试".into());
            }
            let req = self
                .api
                .get("peers")
                .timeout(remaining.min(REQUEST_TIMEOUT))
                .query(&[("scope", "owned"), ("status", "1")])
                .query(&[("current", page), ("pageSize", PAGE_SIZE)])
                .bearer_auth(self.token.as_ref());
            let result = request(req, "无法读取设备列表")?;
            let total = result["total"].as_u64().ok_or(BAD_RESPONSE)?;
            if total > MAX_DEVICES as u64 {
                return Err("设备数量超过一万，请在管理台筛选".into());
            }
            let scoped = match result.get("scope") {
                Some(value) if value == "owned" => true,
                None => false,
                _ => return Err(BAD_RESPONSE.into()),
            };
            if *expected.get_or_insert((total, scoped)) != (total, scoped)
                || result.get("current").is_some_and(|n| n != page)
            {
                return Err("设备列表在读取时发生变化，请刷新重试".into());
            }
            let rows = result["data"].as_array().ok_or(BAD_RESPONSE)?;
            count += rows.len();
            if rows.len() > PAGE_SIZE
                || count > total as usize
                || (rows.is_empty() && count < total as usize)
            {
                return Err(BAD_RESPONSE.into());
            }
            for row in rows {
                if let Some(device) = self.owned_device(row, scoped)? {
                    if !seen.insert(device.id.clone()) {
                        return Err("设备编号重复，请刷新后重新选择".into());
                    }
                    devices.push(device);
                }
            }
            if count == total as usize {
                return Ok(devices);
            }
        }
        Err(BAD_RESPONSE.into())
    }

    pub fn set_favorite(&self, device: &Device, favorite: bool) -> Result<(), String> {
        self.save_preference(device, "favorite", json!(favorite))
    }

    pub fn set_alias(&self, device: &Device, alias: &str) -> Result<(), String> {
        if alias.chars().any(char::is_control) || alias.chars().count() > 128 {
            return Err("别名最多 128 个字符，不能包含控制字符".into());
        }
        self.save_preference(device, "alias", json!(alias.trim()))
    }

    // Send just the changed field. Editing an alias must not clear a star,
    // tags or notes saved on another device.
    fn save_preference(&self, device: &Device, field: &str, value: Value) -> Result<(), String> {
        let version = device
            .preference_version
            .ok_or("该站点不支持同步设备偏好")?;
        let body = json!({"id":device.id,"expected_version":version,(field):value});
        let result = request(
            self.api
                .post("device-preferences", &body)
                .bearer_auth(self.token.as_ref()),
            "无法更新设备偏好，请刷新设备列表",
        )?;
        if result["id"] != device.id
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

// Old connection pages ignore unknown fragment parameters and could open
// a normal interactive session. Check the public page before launching.
fn supports_watch(html: &str) -> bool {
    html.split_once("</head>").is_some_and(|(head, _)| {
        head.contains(r#"<meta name="lumapier-watch" content="1">"#)
            || head.contains(r#"<meta name="lumapier-watch" content="1" />"#)
    })
}

impl Session {
    pub fn check_watch(&self) -> Result<(), String> {
        let unavailable = "无法确认站点支持观看模式，已取消连接";
        let response = self
            .api
            .client
            .get(format!("{}/webclient/", self.api.origin))
            .header("Cache-Control", "no-cache")
            .send()
            .map_err(|_| unavailable)?;
        if response.status() != StatusCode::OK {
            return Err(unavailable.into());
        }
        let mut html = String::new();
        response
            .take(64 * 1024)
            .read_to_string(&mut html)
            .map_err(|_| unavailable)?;
        if !supports_watch(&html) {
            return Err("当前站点不支持观看模式，请先升级服务端".into());
        }
        Ok(())
    }
}
