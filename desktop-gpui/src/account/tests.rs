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

struct Request {
    start: String,
    headers: String,
    body: Value,
}

/// A loopback fixture with synthetic responses. No credentials or live site are needed.
fn mock(responses: Vec<(u16, Value)>) -> (Api, thread::JoinHandle<Vec<Request>>) {
    let server = TcpListener::bind("127.0.0.1:0").expect("bind");
    let api = Api {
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
    assert!(
        requests[1]
            .start
            .starts_with("GET /api/oidc/auth-query?code=fixture.code ")
    );
}

fn peer() -> Value {
    json!({
        "id":"10000001","status":1,"user_name":"Alex","owned":true,"online":false,
        "row_id":7,"owner_guid":"123","info":{"os":"Windows","device_name":"Desktop"},
        "preference":{"id":"10000001","version":5,"alias":"个人电脑","favorite":true}
    })
}

#[test]
fn owned_directory_paginates_and_saves_versioned_preferences_then_logs_out() {
    let mut other = peer();
    other["id"] = json!("10000002");
    other["row_id"] = json!(8);
    other["online"] = json!(true);
    let (api, worker) = mock(vec![
        (
            200,
            json!({"scope":"owned","current":1,"data":[peer()],"total":2}),
        ),
        (
            200,
            json!({"scope":"owned","current":2,"data":[other],"total":2}),
        ),
        (200, json!({"id":"10000001","version":6,"favorite":false})),
        (409, json!({"error":"conflict"})),
        (200, Value::Null),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).expect("session") else {
        panic!("missing session")
    };
    let devices = session.directory().expect("directory");
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].row_id, Some(7));
    assert_eq!(devices[0].name, "个人电脑");
    assert_eq!(devices[0].online, Some(false));
    assert_eq!(devices[0].favorite, Some(true));
    assert_eq!(devices[1].online, Some(true));
    assert_eq!(devices[1].favorite, None);
    assert_eq!(devices[1].name, "Desktop");
    session.set_favorite(&devices[0], false).expect("favorite");
    assert!(session.set_favorite(&devices[0], false).is_err());
    session.logout().expect("logout");
    let requests = worker.join().expect("requests");
    assert!(
        requests
            .iter()
            .all(|r| r.headers.contains("authorization: bearer fixture"))
    );
    assert!(
        requests[0]
            .start
            .contains("/api/peers?scope=owned&status=1&current=1&pageSize=100")
    );
    assert!(requests[1].start.contains("current=2"));
    assert!(
        requests[2]
            .start
            .starts_with("POST /api/device-preferences ")
    );
    assert_eq!(
        requests[2].body,
        json!({"id":"10000001","expected_version":5,"favorite":false})
    );
    assert!(requests[4].start.starts_with("POST /api/logout "));
}

#[test]
fn legacy_directory_only_displays_exact_owner_without_inferred_online_status() {
    let session = fixture_session();
    let mut legacy = json!({"id":"10000001","status":1,"user_name":"Alex","row_id":9});
    let dev = session
        .owned_device(&legacy, false)
        .expect("parse")
        .expect("own");
    assert_eq!(dev.online, None);
    assert_eq!(dev.row_id, None);
    assert_eq!(dev.favorite, None);
    for user in ["alex", "Alex ", "", "Other"] {
        legacy["user_name"] = json!(user);
        assert!(
            session
                .owned_device(&legacy, false)
                .expect("parse")
                .is_none()
        );
    }
    for key in ["owner_guid", "row_id", "owned"] {
        let mut invalid = peer();
        invalid[key] = Value::Null;
        assert!(session.owned_device(&invalid, true).is_err());
    }
}

#[test]
fn directory_rejects_partial_results_and_errors_never_echo_the_response() {
    let (api, worker) = mock(vec![
        (
            200,
            json!({"scope":"owned","total":2,"data":[peer(),peer()]}),
        ),
        (200, json!({"scope":"owned","total":1,"data":[]})),
        (
            200,
            json!({"scope":"owned","current":2,"total":1,"data":[peer()]}),
        ),
        (200, json!({"code":101,"message":"private data"})),
        (401, json!({"error":"private data"})),
        (401, json!({"error":"private data"})),
    ]);
    let LoginStep::SignedIn(session) = login_step(&api, &signed_in()).expect("session") else {
        panic!("missing session")
    };
    for _ in 0..4 {
        let reason = session.directory().err().expect("reject");
        assert!(!reason.contains("private data"));
    }
    assert_eq!(session.directory().err().as_deref(), Some(EXPIRED));
    session.logout().expect("already expired");
    worker.join().expect("requests");
}
