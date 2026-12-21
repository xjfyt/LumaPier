use super::HbbHttpResponse;
use crate::hbbs_http::create_http_client_with_url;
use hbb_common::{config::LocalConfig, ResultType};
use serde_derive::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{Duration, Instant},
};
use url::Url;

lazy_static::lazy_static! {
    static ref OIDC_SESSION: Arc<RwLock<OidcSession>> = Arc::new(RwLock::new(OidcSession::new()));
}

const QUERY_INTERVAL_SECS: f32 = 1.0;
const QUERY_TIMEOUT_SECS: u64 = 60 * 3;

const REQUESTING_ACCOUNT_AUTH: &str = "Requesting account auth";
const WAITING_ACCOUNT_AUTH: &str = "Waiting account auth";
const LOGIN_ACCOUNT_AUTH: &str = "Login account auth";
const INVALID_AUTH_RESPONSE: &str = "Invalid auth response";

#[derive(Deserialize, Clone, Debug)]
pub struct OidcAuthUrl {
    code: String,
    url: Url,
}

impl OidcAuthUrl {
    fn is_valid(&self) -> bool {
        !self.code.trim().is_empty()
            && matches!(self.url.scheme(), "https" | "http")
            && self.url.has_host()
            && self.url.username().is_empty()
            && self.url.password().is_none()
    }
}

#[derive(Debug, Deserialize, Serialize, Default, Clone)]
pub struct DeviceInfo {
    /// Linux , Windows , Android ...
    #[serde(default)]
    pub os: String,

    /// `browser` or `client`
    #[serde(default)]
    pub r#type: String,

    /// device name from rustdesk client,
    /// browser info(name + version) from browser
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WhitelistItem {
    data: String, // ip / device uuid
    info: DeviceInfo,
    exp: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserInfo {
    #[serde(default, flatten)]
    pub settings: UserSettings,
    #[serde(default)]
    pub login_device_whitelist: Vec<WhitelistItem>,
    #[serde(default)]
    pub other: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserSettings {
    #[serde(default)]
    pub email_verification: bool,
    #[serde(default)]
    pub email_alarm_notification: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize_repr, Deserialize_repr)]
#[repr(i64)]
pub enum UserStatus {
    Disabled = 0,
    Normal = 1,
    Unverified = -1,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserPayload {
    pub name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub status: UserStatus,
    #[serde(default)]
    pub info: UserInfo,
    #[serde(default)]
    pub is_admin: Option<bool>,
    #[serde(default)]
    pub third_auth_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthBody {
    #[serde(default)]
    pub access_token: String,
    pub r#type: String,
    #[serde(default)]
    pub tfa_type: String,
    #[serde(default)]
    pub secret: String,
    pub user: UserPayload,
}

pub struct OidcSession {
    warmed_api_server: Option<String>,
    state_msg: &'static str,
    failed_msg: String,
    code_url: Option<OidcAuthUrl>,
    auth_body: Option<AuthBody>,
    auth_attempt: u64,
    query_timeout: Duration,
}

#[derive(Serialize)]
pub struct AuthResult {
    pub state_msg: String,
    pub failed_msg: String,
    pub url: Option<String>,
    pub auth_body: Option<AuthBody>,
}

impl Default for UserStatus {
    fn default() -> Self {
        UserStatus::Normal
    }
}

impl OidcSession {
    fn new() -> Self {
        Self {
            warmed_api_server: None,
            state_msg: REQUESTING_ACCOUNT_AUTH,
            failed_msg: "".to_owned(),
            code_url: None,
            auth_body: None,
            auth_attempt: 0,
            query_timeout: Duration::from_secs(QUERY_TIMEOUT_SECS),
        }
    }

    fn ensure_client(api_server: &str) {
        if OIDC_SESSION.read().unwrap().warmed_api_server.as_deref() == Some(api_server) {
            return;
        }
        // This URL is used to detect the appropriate TLS implementation for the server.
        let login_option_url = format!("{}/api/login-options", api_server);
        let _ = create_http_client_with_url(&login_option_url);
        OIDC_SESSION.write().unwrap().warmed_api_server = Some(api_server.to_owned());
    }

    fn auth(
        api_server: &str,
        op: &str,
        id: &str,
        uuid: &str,
    ) -> ResultType<HbbHttpResponse<OidcAuthUrl>> {
        Self::ensure_client(api_server);
        let body = serde_json::json!({
            "op": op,
            "id": id,
            "uuid": uuid,
            "deviceInfo": crate::ui_interface::get_login_device_info(),
            "apiDomain": api_server,
        })
        .to_string();
        let resp = crate::post_request_sync(format!("{}/api/oidc/auth", api_server), body, "")?;
        Ok(HbbHttpResponse::parse(&resp).unwrap_or(HbbHttpResponse::DataTypeFormat))
    }

    fn query(
        api_server: &str,
        code: &str,
        id: &str,
        uuid: &str,
    ) -> ResultType<HbbHttpResponse<AuthBody>> {
        let url = Url::parse_with_params(
            &format!("{}/api/oidc/auth-query", api_server),
            &[("code", code), ("id", id), ("uuid", uuid)],
        )?;
        Self::ensure_client(api_server);
        #[derive(Deserialize)]
        struct HttpResponseBody {
            body: String,
            status_code: u16,
        }

        let resp =
            crate::http_request_sync(url.to_string(), "GET".to_owned(), None, "{}".to_owned())?;
        let resp = serde_json::from_str::<HttpResponseBody>(&resp)?;
        if matches!(resp.status_code, 408 | 429 | 500..=599) {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted).into());
        }
        let parsed = Self::parse_query_response(&resp.body);
        if !(200..300).contains(&resp.status_code) && matches!(parsed, HbbHttpResponse::Data(_)) {
            return Ok(HbbHttpResponse::DataTypeFormat);
        }
        Ok(parsed)
    }

    fn parse_query_response(body: &str) -> HbbHttpResponse<AuthBody> {
        match HbbHttpResponse::<AuthBody>::parse(body) {
            Ok(HbbHttpResponse::Data(auth)) => match auth.r#type.as_str() {
                "access_token" if !auth.access_token.trim().is_empty() => {
                    HbbHttpResponse::Data(auth)
                }
                "email_check"
                    if auth.access_token.is_empty()
                        && !auth.secret.trim().is_empty()
                        && matches!(auth.tfa_type.as_str(), "" | "email_check" | "tfa_check") =>
                {
                    HbbHttpResponse::Data(auth)
                }
                _ => HbbHttpResponse::DataTypeFormat,
            },
            Ok(HbbHttpResponse::Error(message)) if !message.is_empty() => {
                HbbHttpResponse::Error(message)
            }
            _ => {
                // Older self-hosted servers also use the console error envelope.
                #[derive(Deserialize)]
                struct ErrorResponse {
                    code: i32,
                    message: String,
                }
                if let Ok(error) = serde_json::from_str::<ErrorResponse>(body) {
                    if error.code != 0 && !error.message.is_empty() {
                        return HbbHttpResponse::Error(error.message);
                    }
                }
                HbbHttpResponse::DataTypeFormat
            }
        }
    }

    fn reset(&mut self) {
        self.state_msg = REQUESTING_ACCOUNT_AUTH;
        self.failed_msg = "".to_owned();
        self.code_url = None;
        self.auth_body = None;
    }

    fn start_auth_attempt(&mut self) -> u64 {
        self.reset();
        self.auth_attempt = self.auth_attempt.wrapping_add(1);
        self.auth_attempt
    }

    fn cancel_auth_attempt(&mut self) {
        self.reset();
        self.auth_attempt = self.auth_attempt.wrapping_add(1);
    }

    fn is_current_auth_attempt(&self, auth_attempt: u64) -> bool {
        self.auth_attempt == auth_attempt
    }

    fn auth_attempt_is_current(auth_attempt: u64) -> bool {
        OIDC_SESSION
            .read()
            .unwrap()
            .is_current_auth_attempt(auth_attempt)
    }

    fn set_state_if_current(auth_attempt: u64, state_msg: &'static str, failed_msg: String) {
        let mut session = OIDC_SESSION.write().unwrap();
        if session.is_current_auth_attempt(auth_attempt) {
            session.set_state(state_msg, failed_msg);
        }
    }

    fn sleep(secs: f32) {
        std::thread::sleep(std::time::Duration::from_secs_f32(secs));
    }

    fn auth_task(
        api_server: String,
        op: String,
        id: String,
        uuid: String,
        remember_me: bool,
        auth_attempt: u64,
    ) {
        let auth_request_res = Self::auth(&api_server, &op, &id, &uuid);
        if !Self::auth_attempt_is_current(auth_attempt) {
            return;
        }
        let code_url = match auth_request_res {
            Ok(HbbHttpResponse::<_>::Data(code_url)) if code_url.is_valid() => code_url,
            Ok(HbbHttpResponse::<_>::Error(err)) if !err.is_empty() => {
                Self::set_state_if_current(auth_attempt, REQUESTING_ACCOUNT_AUTH, err);
                return;
            }
            Ok(_) => {
                Self::set_state_if_current(
                    auth_attempt,
                    REQUESTING_ACCOUNT_AUTH,
                    INVALID_AUTH_RESPONSE.to_owned(),
                );
                return;
            }
            Err(_) => {
                Self::set_state_if_current(
                    auth_attempt,
                    REQUESTING_ACCOUNT_AUTH,
                    "Network error".to_owned(),
                );
                return;
            }
        };

        {
            let mut session = OIDC_SESSION.write().unwrap();
            if !session.is_current_auth_attempt(auth_attempt) {
                return;
            }
            session.set_state(WAITING_ACCOUNT_AUTH, "".to_owned());
            session.code_url = Some(code_url.clone());
        }

        let begin = Instant::now();
        let query_timeout = OIDC_SESSION.read().unwrap().query_timeout;
        while Self::auth_attempt_is_current(auth_attempt) && begin.elapsed() < query_timeout {
            let query_result = Self::query(&api_server, &code_url.code, &id, &uuid);
            if !Self::auth_attempt_is_current(auth_attempt) {
                return;
            }
            match query_result {
                Ok(HbbHttpResponse::<_>::Data(auth_body)) => {
                    let mut session = OIDC_SESSION.write().unwrap();
                    if !session.is_current_auth_attempt(auth_attempt) {
                        return;
                    }
                    if auth_body.r#type == "access_token" && remember_me {
                        LocalConfig::set_option(
                            "access_token".to_owned(),
                            auth_body.access_token.clone(),
                        );
                        LocalConfig::set_option(
                            "user_info".to_owned(),
                            serde_json::json!({
                                "name": auth_body.user.name,
                                "display_name": auth_body.user.display_name,
                                "avatar": auth_body.user.avatar,
                                "status": auth_body.user.status
                            })
                            .to_string(),
                        );
                    }
                    session.set_state(LOGIN_ACCOUNT_AUTH, "".to_owned());
                    session.code_url = None;
                    session.auth_body = Some(auth_body);
                    return;
                }
                Ok(HbbHttpResponse::<_>::Error(err)) => {
                    if err.contains("No authed oidc is found") {
                        // ignore, keep querying
                    } else {
                        Self::set_state_if_current(auth_attempt, WAITING_ACCOUNT_AUTH, err);
                        return;
                    }
                }
                Ok(_) => {
                    // Redemption is single use. Polling again hides a bad response
                    // behind an expired code and cannot recover the token.
                    Self::set_state_if_current(
                        auth_attempt,
                        WAITING_ACCOUNT_AUTH,
                        INVALID_AUTH_RESPONSE.to_owned(),
                    );
                    return;
                }
                // Retry transient transport errors. The URL contains a private poll code.
                Err(_) => {}
            }
            Self::sleep(QUERY_INTERVAL_SECS);
        }

        if begin.elapsed() >= query_timeout && Self::auth_attempt_is_current(auth_attempt) {
            Self::set_state_if_current(auth_attempt, WAITING_ACCOUNT_AUTH, "timeout".to_owned());
        }
    }

    fn set_state(&mut self, state_msg: &'static str, failed_msg: String) {
        if !failed_msg.is_empty() {
            self.code_url = None;
        }
        self.state_msg = state_msg;
        self.failed_msg = failed_msg;
    }

    pub fn account_auth(
        api_server: String,
        op: String,
        id: String,
        uuid: String,
        remember_me: bool,
    ) {
        // Every write is guarded by the attempt id, so a retry need not wait
        // for the previous HTTP request to time out.
        let auth_attempt = OIDC_SESSION.write().unwrap().start_auth_attempt();
        let api_server = api_server.trim_end_matches('/').to_owned();
        std::thread::spawn(move || {
            Self::auth_task(api_server, op, id, uuid, remember_me, auth_attempt);
        });
    }

    fn get_result_(&self) -> AuthResult {
        AuthResult {
            state_msg: self.state_msg.to_string(),
            failed_msg: self.failed_msg.clone(),
            url: self.code_url.as_ref().map(|x| x.url.to_string()),
            auth_body: self.auth_body.clone(),
        }
    }

    pub fn auth_cancel() {
        OIDC_SESSION.write().unwrap().cancel_auth_attempt();
    }

    pub fn get_result() -> AuthResult {
        OIDC_SESSION.read().unwrap().get_result_()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_nullable_admin_flag_and_minimal_legacy_user() {
        for user in [
            serde_json::json!({"name":"demo", "status":1, "is_admin":null,
                "info":{"email_verification":false,"login_device_whitelist":[]}}),
            serde_json::json!({"name":"demo"}),
        ] {
            let body = serde_json::json!({
                "type":"access_token", "access_token":"sample", "user":user
            });
            let HbbHttpResponse::Data(auth) = OidcSession::parse_query_response(&body.to_string())
            else {
                panic!("valid native login was discarded");
            };
            assert_eq!(auth.user.name, "demo");
            assert!(!auth.user.is_admin.unwrap_or_default());
        }
    }

    #[test]
    fn supports_pending_and_console_errors_without_accepting_missing_credentials() {
        for (body, expected) in [
            (
                r#"{"error":"No authed oidc is found"}"#,
                "No authed oidc is found",
            ),
            (
                r#"{"code":101,"message":"OauthBindingRequired","data":null}"#,
                "OauthBindingRequired",
            ),
            (r#"{"error":"LoginFailed"}"#, "LoginFailed"),
        ] {
            assert!(matches!(OidcSession::parse_query_response(body),
                HbbHttpResponse::Error(message) if message == expected));
        }
        for body in [
            r#"{"type":"access_token","access_token":"","user":{"name":"demo"}}"#,
            r#"{"type":"email_check","user":{"name":"demo"}}"#,
            r#"{"unexpected":true}"#,
        ] {
            assert!(matches!(
                OidcSession::parse_query_response(body),
                HbbHttpResponse::DataTypeFormat
            ));
        }
        assert!(matches!(
            OidcSession::parse_query_response(
                r#"{"type":"email_check","secret":"challenge","user":{"name":"demo"}}"#
            ),
            HbbHttpResponse::Data(_)
        ));
    }

    #[test]
    fn distinguishes_verification_challenges_from_sessions() {
        for kind in ["email_check", "tfa_check"] {
            let body = serde_json::json!({
                "type":"email_check", "access_token":"", "secret":"sample",
                "tfa_type":kind, "user":{"name":"demo","email":"demo@example.com"}
            });
            let HbbHttpResponse::Data(auth) = OidcSession::parse_query_response(&body.to_string())
            else {
                panic!("challenge was discarded");
            };
            assert_eq!(auth.tfa_type, kind);
            assert_eq!(auth.r#type, "email_check");
            assert!(auth.access_token.is_empty());
        }
        for body in [
            r#"{"type":"email_check","secret":"sample","access_token":"mixed","user":{"name":"demo"}}"#,
            r#"{"type":"email_check","secret":"sample","tfa_type":"unknown","user":{"name":"demo"}}"#,
        ] {
            assert!(matches!(
                OidcSession::parse_query_response(body),
                HbbHttpResponse::DataTypeFormat
            ));
        }
    }

    #[test]
    fn accepts_only_browser_links_and_clears_cancelled_attempts() {
        let mut session = OidcSession::new();
        let attempt = session.start_auth_attempt();
        let mut auth = OidcAuthUrl {
            code: "sample".into(),
            url: Url::parse("https://example.com/login").unwrap(),
        };
        assert!(auth.is_valid());
        session.code_url = Some(auth.clone());
        session.cancel_auth_attempt();
        assert!(!session.is_current_auth_attempt(attempt));
        assert!(session.get_result_().url.is_none());
        for url in [
            "file:///login",
            "custom:login",
            "https://a:b@example.com/login",
        ] {
            auth.url = Url::parse(url).unwrap();
            assert!(!auth.is_valid());
        }
    }
}
