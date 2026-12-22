use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

#[test]
fn normalize_https_origin_only() {
    assert_eq!(
        normalize_site("  HTTPS://ExAmPlE.org:443/  ").as_deref(),
        Ok("https://example.org")
    );
    assert_eq!(
        normalize_site("https://[::1]:8443").as_deref(),
        Ok("https://[::1]:8443")
    );
    for bad in [
        "http://example.org",
        "https://@example.org",
        "https://ex@ample.org",
        "https://example.org/.",
        "https://example.org?",
        "https://example.org#",
        "https://example.org\\foo",
        "https://ex\nample.org",
        "https://example.org:0",
        "https://example.org/%2e%2e/",
        "https://example.org//",
    ] {
        assert!(normalize_site(bad).is_err());
    }
}

#[test]
fn discover_providers_and_validate_authorization_origins() {
    let providers = json!([
        r#"common-oidc/[{"name":"SSO"},{"name":"webauth"}]"#,
        "oidc/SSO",
        "oidc/webauth",
        "oidc/",
        "other/ignored",
    ]);
    assert_eq!(
        read_providers(&providers).expect("providers"),
        ["SSO", "webauth"]
    );
    let site = "https://example.org";
    let issuer = "https://auth.example.org/authorize?state=fixture";
    assert!(browser_link(site, "SSO", issuer).is_ok());
    assert!(browser_link(site, "webauth", issuer).is_err());
    assert!(browser_link(site, "webauth", "https://example.org/_admin/#/oauth/state").is_ok());
    for bad in [
        "file:///test",
        "http://example.org",
        "https://user@example.org",
        "//example.org",
    ] {
        assert!(browser_link(site, "SSO", bad).is_err());
    }
}

pub(super) struct Request {
    start: String,
    headers: String,
    body: Value,
}

/// A loopback fixture with synthetic responses. No credentials or live site are needed.
pub(super) fn mock(responses: Vec<(u16, Value)>) -> (Api, thread::JoinHandle<Vec<Request>>) {
    let server = TcpListener::bind("127.0.0.1:0").expect("bind");
    let api = Api {
        installation: OnceLock::new(),
        origin: format!("http://{}", server.local_addr().expect("address")),
        client: Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("client"),
    };
    let worker = thread::spawn(move || {
        responses.into_iter().map(|(status,response)|{
        let (mut stream,_) = server.accept().expect("accept");
        stream.set_read_timeout(Some(Duration::from_secs(5))).expect("timeout");
        let mut input=BufReader::new(&stream);
        let mut start=String::new();
        input.read_line(&mut start).expect("request line");
        let mut headers = String::new();
        while input.read_line(&mut headers).expect("header")>0 && !headers.ends_with("\r\n\r\n") {}
        let headers=headers.to_ascii_lowercase();
        let len=headers.lines().find_map(|line|line.strip_prefix("content-length: "))
            .map(|v|v.parse().expect("length")).unwrap_or(0);
        let mut body=vec![0;len];
        input.read_exact(&mut body).expect("body");
        let body=if body.is_empty(){ Value::Null }else{serde_json::from_slice(&body).expect("json")};
        let json=response.to_string();
        write!(stream,"HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json}",json.len()).expect("respond");
        Request{start,headers,body}
    }).collect()
    });
    (api, worker)
}

fn signed_in() -> Value {
    json!({"type":"access_token","access_token":"fixture","user":{"guid":"123","name":"Alex","display_name":"昵称"}})
}

fn mfa(kind: &str) -> Value {
    json!({"type":"email_check","secret":"ticket","access_token":"","tfa_type":kind,"user":{"guid":"123","name":"Alex"}})
}

#[test]
fn password_login_and_both_verification_methods_use_native_fields() {
    for (kind, field) in [
        ("email_check", "verificationCode"),
        ("tfa_check", "tfaCode"),
    ] {
        let (api, worker) = mock(vec![(200, mfa(kind)), (200, signed_in())]);
        let LoginStep::Verify(challenge) = login_with_api(api, "Alex", "fixture").expect("login")
        else {
            panic!("missing challenge")
        };
        assert_eq!(challenge.is_totp(), kind == "tfa_check");
        let LoginStep::SignedIn(session) = challenge.verify(" 012345 ").expect("verify") else {
            panic!("missing session")
        };
        assert_eq!(session.username, "Alex");
        let requests = worker.join().expect("requests");
        assert!(
            requests
                .iter()
                .all(|r| r.start.starts_with("POST /api/login "))
        );
        assert_eq!(requests[0].body["type"], "account");
        assert_eq!(requests[0].body["deviceInfo"]["type"], "client");
        assert_login_label(&requests[0].body);
        assert_eq!(
            requests[1].body,
            json!({"secret":"ticket",(field):"012345"})
        );
    }
}

#[test]
fn reject_mixed_challenge_and_mismatched_verification_identity() {
    let mut changed = signed_in();
    changed["user"]["guid"] = json!("456");
    let (api, worker) = mock(vec![(200, changed)]);
    let mut mixed = mfa("email_check");
    mixed["access_token"] = json!("fixture");
    assert!(login_step(&api, &mixed).is_err());
    let LoginStep::Verify(challenge) = login_step(&api, &mfa("email_check")).expect("challenge")
    else {
        panic!("missing challenge")
    };
    assert!(challenge.verify("123456").is_err());
    worker.join().expect("requests");
}

#[test]
fn browser_authorization_polls_until_a_real_login_and_times_out() {
    let (api, worker) = mock(vec![
        (
            200,
            json!({"url":"https://auth.example.org/authorize","code":"fixture.code"}),
        ),
        (200, json!({"error":"No authed oidc is found"})),
        (200, mfa("tfa_check")),
    ]);
    let mut flow = begin_sso_with_api(api, "SSO").expect("begin");
    assert!(flow.poll().expect("pending").is_none());
    assert!(matches!(flow.poll(), Ok(Some(LoginStep::Verify(_)))));
    flow.started -= Duration::from_secs(181);
    assert_eq!(flow.poll().err().as_deref(), Some(SSO_TIMEOUT));
    let requests = worker.join().expect("requests");
    assert_eq!(requests[0].body["op"], "SSO");
    assert_login_label(&requests[0].body);
    assert!(
        requests[1]
            .start
            .starts_with("GET /api/oidc/auth-query?code=fixture.code ")
    );
}

fn assert_login_label(payload: &Value) {
    assert_eq!(payload["id"], "lumapier-desktop:本机工作站");
    assert_eq!(payload["deviceInfo"]["name"], local_name());
    assert_eq!(payload["deviceInfo"]["os"], local_platform());
    let uuid = uuid::Uuid::try_parse(payload["uuid"].as_str().unwrap()).unwrap();
    assert_eq!(uuid.get_version_num(), 4);
    assert_eq!(uuid.get_variant(), uuid::Variant::RFC4122);
    assert_eq!(payload["uuid"], uuid.to_string());
}

#[test]
fn renaming_uses_expected_version_and_changes_no_other_fields() {
    let (api, worker) = mock(vec![
        (
            200,
            json!({"code":0,"id":"1000000001","alias":"客厅","version":6}),
        ),
        (
            200,
            json!({"code":0,"id":"1000000001","alias":"","version":7}),
        ),
        (409, json!({"error":"preference_conflict"})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
        panic!()
    };
    let mut d = session.owned_device(&device(1)).unwrap();
    assert_eq!(d.alias, "个人电脑");
    assert!(session.set_alias(&d, "bad\ntext").is_err());
    assert!(session.set_alias(&d, &"字".repeat(129)).is_err());
    assert!(session.set_alias(&d, "隐藏\u{202e}文字").is_err());
    session.set_alias(&d, " 客厅 ").unwrap();
    d.preference_version = Some(6);
    session.set_alias(&d, "").unwrap();
    assert!(session.set_alias(&d, "new").is_err());
    let requests = worker.join().unwrap();
    assert_eq!(
        requests[0].body,
        json!({"id":"1000000001","alias":"客厅","expected_version":5})
    );
    assert_eq!(
        requests[1].body,
        json!({"id":"1000000001","alias":"","expected_version":6})
    );
}

fn login_row(id: i32, current: bool) -> Value {
    json!({"session_id":id,"name":"同名工作站","platform":"Windows","current":current,
        "created_at":1_750_000_000,"expires_at":1_750_003_600})
}

#[test]
fn account_login_rows_are_distinct_even_with_same_name_and_cannot_revoke_current() {
    let mut prior = login_row(1, false);
    prior["platform"] = json!("");
    let (api, worker) = mock(vec![
        (
            200,
            json!({"data":[login_row(2,true),prior],"truncated":false}),
        ),
        (200, json!({"revoked":true})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
        panic!()
    };
    let devices: Vec<LoginDevice> = session.login_devices().unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].name, devices[1].name);
    assert_eq!(devices[0].platform, "Windows");
    assert_eq!(devices[1].platform, "未知系统");
    assert!(devices[0].expires_at > devices[0].created_at);
    assert!(session.revoke_login(&devices[0]).is_err());
    let stale = fixture_session().fixture_login(1, "旧站点", "Windows", false);
    assert!(session.revoke_login(&stale).is_err());
    session.clone().revoke_login(&devices[1]).unwrap();
    let requests = worker.join().unwrap();
    assert!(
        requests
            .iter()
            .all(|r| r.headers.contains("authorization: bearer fixture"))
    );
    assert!(requests[0].start.starts_with("GET /api/login-devices "));
    assert!(
        requests[1]
            .start
            .starts_with("POST /api/login-devices/1/revoke ")
    );
}

#[test]
fn reject_conflicting_session_list_and_unconfirmed_revocation() {
    let (api, worker) = mock(vec![
        (200, json!({"data":[login_row(2,true),login_row(2,false)]})),
        (200, json!({"data":[login_row(2,true),login_row(1,true)]})),
        (200, json!({"data":[login_row(2,false)]})),
        (200, json!({"revoked":false})),
        (404, json!({"error":"old"})),
        (401, json!({"error":"expired"})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
        panic!()
    };
    for _ in 0..3 {
        assert!(session.login_devices().is_err());
    }
    assert!(
        session
            .revoke_login(&session.fixture_login(2, "Desk", "Windows", false))
            .is_err()
    );
    assert_ne!(session.login_devices().err().as_deref(), Some(EXPIRED));
    assert_eq!(session.login_devices().err().as_deref(), Some(EXPIRED));
    worker.join().unwrap();
}

fn device(n: i32) -> Value {
    let id = format!("100000000{n}");
    json!({
        "id":id,"status":1,"owned":true,"online":n!=1,
        "row_id":n,"owner_guid":"123","info":{"os":"Windows","device_name":"Desktop"},
        "preference":{"id":id,"version":5,"alias":"个人电脑","favorite":true}
    })
}

#[test]
fn register_then_list_two_windows_and_one_mac_even_with_identical_names() {
    let mut mac = device(3);
    mac["info"]["os"] = json!("macOS");
    mac["preference"]["alias"] = json!("");
    let (api, worker) = mock(vec![
        (200, json!({"code":0,"id":"1000000002"})),
        (
            200,
            json!({"code":0, "local_id":"1000000002", "data":[device(1),device(2),mac]}),
        ),
        (
            200,
            json!({"code":0,"id":"1000000001","version":6,"favorite":false}),
        ),
        (409, json!({"error":"conflict"})),
        (200, Value::Null),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).expect("session") else {
        panic!("missing session")
    };
    let worker_session = session.clone();
    assert_eq!(worker_session.register().unwrap(), "1000000002");
    let (local, devices) = session.directory().expect("directory");
    assert_eq!(local.id, "1000000002");
    assert_eq!(local.platform, "Windows");
    assert_eq!(local.name, devices[0].name);
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].row_id, Some(1));
    assert_eq!(devices[0].name, "个人电脑");
    assert_eq!(devices[0].online, Some(false));
    assert_eq!(devices[0].favorite, Some(true));
    assert_eq!(devices[1].online, Some(true));
    assert_eq!(devices[1].name, "Desktop");
    assert_eq!(devices[1].platform, "macOS");
    session.set_favorite(&devices[0], false).expect("favorite");
    assert!(session.set_favorite(&devices[0], false).is_err());
    session.logout().expect("logout");
    let requests = worker.join().expect("requests");
    assert!(
        requests
            .iter()
            .all(|r| r.headers.contains("authorization: bearer fixture"))
    );
    assert!(requests[0].start.starts_with("POST /api/desktop/register "));
    assert_eq!(requests[0].body, json!({}));
    assert!(requests[1].start.starts_with("GET /api/desktop/devices "));
    assert!(
        requests[2]
            .start
            .starts_with("POST /api/desktop/preference ")
    );
    assert_eq!(
        requests[2].body,
        json!({"id":"1000000001","expected_version":5,"favorite":false})
    );
    assert!(requests[4].start.starts_with("POST /api/logout "));
}

#[test]
fn reject_invalid_identity_or_preferences() {
    let session = fixture_session();
    for key in [
        "owner_guid",
        "row_id",
        "owned",
        "status",
        "online",
        "preference",
    ] {
        let mut invalid = device(1);
        invalid[key] = Value::Null;
        assert!(session.owned_device(&invalid).is_err());
    }
    let mut other = device(2);
    other["preference"]["id"] = json!("1000000001");
    assert!(session.owned_device(&other).is_err());
    let mut foreign = device(3);
    foreign["owner_guid"] = json!("other");
    assert!(session.owned_device(&foreign).is_err());
    for id in [
        "100000001",
        "10000000001",
        "0000000001",
        "123456789a",
        "１２３４５６７８９０",
        "1000000001 ",
    ] {
        assert!(device_id(&json!({"id":id}), "id").is_err());
    }
}

#[test]
fn no_legacy_directory_or_local_fallback_on_old_server() {
    let (api, worker) = mock(vec![
        (404, json!({"error":"old"})),
        (200, json!({"scope":"owned","total":1,"data":[device(1)]})),
        (200, json!({"code":0,"id":"123"})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
        panic!()
    };
    assert_eq!(session.register().err().as_deref(), Some(UPGRADE));
    assert_eq!(session.directory().err().as_deref(), Some(UPGRADE));
    assert!(session.register().is_err());
    let requests = worker.join().unwrap();
    assert!(
        requests
            .iter()
            .all(|req| req.start.contains("/api/desktop/"))
    );
}

#[test]
fn directory_rejects_partial_results_and_errors_never_echo_the_response() {
    let mut duplicate = device(2);
    duplicate["row_id"] = json!(1);
    let (api, worker) = mock(vec![
        (200, json!({"code":0,"id":"1000000001"})),
        (
            200,
            json!({"code":0,"local_id":"1000000001","data":[device(1),device(1)]}),
        ),
        (
            200,
            json!({"code":0,"local_id":"1000000001","data":[device(1),duplicate]}),
        ),
        (
            200,
            json!({"code":0,"local_id":"1000000001","data":[device(2)]}),
        ),
        (
            200,
            json!({"code":0,"local_id":"1000000002","data":[device(1),device(2)]}),
        ),
        (
            200,
            json!({"code":0,"total":3,"local_id":"1000000001","data":[device(1)]}),
        ),
        (200, json!({"code":101,"message":"private data"})),
        (401, json!({"error":"private data"})),
        (401, json!({"error":"private data"})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).expect("session") else {
        panic!("missing session")
    };
    session.clone().register().unwrap();
    for _ in 0..6 {
        let reason = session.directory().err().expect("reject");
        assert!(!reason.contains("private data"));
    }
    assert_eq!(session.directory().err().as_deref(), Some(EXPIRED));
    session.logout().expect("already expired");
    worker.join().expect("requests");
}

#[test]
fn fresh_logins_exchange_only_after_authentication_and_register_with_new_token() {
    for source in ["password", "sso", "totp"] {
        let mut responses = Vec::new();
        match source {
            "sso" => responses.push((
                200,
                json!({"url":"https://auth.example.org/authorize","code":"fixture.code"}),
            )),
            "totp" => responses.push((200, mfa("tfa_check"))),
            _ => {}
        }
        responses.extend([
            (200, signed_in()),
            (200, json!({"code":0,"access_token":"rotated-desktop"})),
            (200, json!({"code":0,"id":"1000000001"})),
        ]);
        let (api, worker) = mock(responses);
        let login = match source {
            "sso" => begin_sso_with_api(api, "SSO")
                .unwrap()
                .poll()
                .unwrap()
                .unwrap(),
            "totp" => {
                let LoginStep::Verify(c) = login_with_api(api, "Alex", "password").unwrap() else {
                    panic!()
                };
                c.verify("012345").unwrap()
            }
            _ => login_with_api(api, "Alex", "password").unwrap(),
        };
        let LoginStep::SignedIn(session) = login else {
            panic!()
        };
        let installation = session.api.installation.get().unwrap().clone();
        let session = session.persistent().unwrap();
        assert_eq!(session.guid, "123");
        assert_eq!(session.api.installation.get(), Some(&installation));
        assert_eq!(session.register().unwrap(), "1000000001");
        let requests = worker.join().unwrap();
        let remember = &requests[requests.len() - 2];
        assert!(remember.start.starts_with("POST /api/desktop/remember "));
        assert_eq!(remember.body, json!({}));
        assert!(
            remember
                .headers
                .contains("authorization: bearer fixture\r\n")
        );
        let register = requests.last().unwrap();
        assert!(
            register
                .headers
                .contains("authorization: bearer rotated-desktop\r\n")
        );
    }
}

#[test]
fn only_explicit_legacy_or_ineligible_statuses_allow_the_initial_login() {
    for status in [403, 404, 405] {
        let (api, worker) = mock(vec![(
            status,
            json!({"code":0,"access_token":"unexpected"}),
        )]);
        let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
            panic!()
        };
        let initial = session.token.clone();
        let retained = session.persistent().unwrap();
        assert!(Arc::ptr_eq(&initial, &retained.token));
        worker.join().unwrap();
    }
}

#[test]
fn ambiguous_or_rejected_exchanges_never_return_a_stale_session() {
    for (status, payload) in [
        (401, json!({})),
        (503, json!({"error":"sensitive"})),
        (200, json!({"code":0})),
        (200, json!({"code":1,"access_token":"sensitive"})),
        (200, json!({"access_token":"sensitive"})),
        (200, json!({"code":0,"access_token":"fixture"})),
        (200, json!({"code":0,"access_token":"invalid token"})),
    ] {
        let (api, worker) = mock(vec![(status, payload)]);
        let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
            panic!()
        };
        let error = session.persistent().err().expect("must reject");
        assert!(!error.contains("sensitive"));
        assert_eq!(error == EXPIRED, status == 401);
        worker.join().unwrap();
    }
    let (api, worker) = mock(vec![]);
    worker.join().unwrap(); // the listener is now closed
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).unwrap() else {
        panic!()
    };
    assert!(session.persistent().is_err());
}
