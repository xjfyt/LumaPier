//! Validated both by build.rs (before embedding the raw string) and the client.
use hbb_common::base64::{engine::general_purpose::STANDARD, Engine as _};

#[derive(serde_derive::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub host: String,
    pub relay: String,
    pub api: String,
    pub key: String,
}

// The native protocol takes an authority, not a URL, for ID and relay servers.
fn authority(value: &str, require_port: bool) -> bool {
    if value.bytes().any(|b| !matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b':' | b'[' | b']')) {
        return false;
    }
    let (host, port) = match value.rsplit_once(':') {
        Some((host, port)) if !value.ends_with(']') => (host, Some(port)),
        _ => (value, None),
    };
    if let Some(port) = port {
        if !matches!(port.parse::<u16>(), Ok(1..)) {
            return false;
        }
    } else if require_port {
        return false;
    }
    match url::Host::parse(host) {
        Ok(url::Host::Domain(name)) => {
            name.len() <= 253
                && name.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                })
        }
        Ok(_) => true,
        Err(_) => false,
    }
}

pub fn parse(raw: &str) -> Option<Profile> {
    let mut profile: Profile = hbb_common::serde_json::from_str(raw).ok()?;
    if profile.api.ends_with('/') {
        profile.api.pop();
    }
    if authority(&profile.host, true)
        && authority(&profile.relay, true)
        && authority(profile.api.strip_prefix("https://")?, false)
        && STANDARD.decode(&profile.key).ok()?.len() == 32
    {
        Some(profile)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"{"host":"id.example.org:21116","relay":"[::1]:21117","api":"https://app.example.org:443/","key":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="}"#;

    #[test]
    fn complete_public_profile() {
        let profile = parse(VALID).unwrap();
        assert_eq!(profile.api, "https://app.example.org:443");
        assert_eq!(profile.relay, "[::1]:21117");
        assert!(parse(&VALID.replace(":443/", "")).is_some());
    }

    #[test]
    fn incomplete_or_private_profile() {
        for invalid in [
            String::new(),
            VALID.replace("21116", "0"),
            VALID.replace(":21116", ""),
            VALID.replace("21117", "65536"),
            VALID.replace("id.example.org", "id..example.org"),
            VALID.replace("[::1]", "https://relay.example.org"),
            VALID.replace("https:", "http:"),
            VALID.replace("app.example.org", "user@app.example.org"),
            VALID.replace(":443/", "/?token=test"),
            VALID.replace("AAAA", "A"),
            VALID.replace("relay", "password"),
            VALID.replace("{", r#"{"token":"test","#),
            VALID.replace("{", r#"{"key":"test","#),
        ] {
            assert!(parse(&invalid).is_none());
        }
    }
}
