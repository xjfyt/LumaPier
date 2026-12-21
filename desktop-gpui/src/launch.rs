//! A protocol link can select a device after login. It never opens a session.
use crate::account::normalize_site;
use url::{Url, form_urlencoded};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Web,
    Watch,
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn positive_id(value: &str) -> Option<i32> {
    let number = value.parse::<i32>().ok()?;
    (number > 0 && number.to_string() == value).then_some(number)
}

#[derive(Clone)]
pub struct Handoff {
    pub site: String,
    pub account: String,
    pub row: i32,
    pub id: String,
}

impl Handoff {
    pub fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 1024 || raw.contains('#') || !raw.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        // Check the exact route before any URL parser can normalize path segments.
        let path = raw
            .strip_prefix("lumapier-desktop://handoff-v1/desktop/")
            .or_else(|| raw.strip_prefix("lumapier://handoff-v1/desktop/"))?;
        let (id, query) = path.split_once('?')?;
        if !valid_id(id) || query.split('&').count() != 3 {
            return None;
        }

        let (mut site, mut account, mut row) = (None, None, None);
        for (key, value) in form_urlencoded::parse(query.as_bytes()) {
            match key.as_ref() {
                "site" if site.is_none() => {
                    // Only accept a serialized origin, just like window.location.origin.
                    let origin = normalize_site(&value).ok()?;
                    if origin != value {
                        return None;
                    }
                    site = Some(origin);
                }
                "account" if account.is_none() => {
                    positive_id(&value)?;
                    account = Some(value.into_owned());
                }
                "row" if row.is_none() => row = Some(positive_id(&value)?),
                _ => return None,
            }
        }
        Some(Self {
            site: site?,
            account: account?,
            row: row?,
            id: id.to_owned(),
        })
    }

    /// Compare against a freshly fetched record from the signed-in owner's directory.
    pub fn matches(&self, site: &str, account: &str, id: &str, row: Option<i32>) -> bool {
        self.account == account
            && self.id == id
            && Some(self.row) == row
            && normalize_site(site).is_ok_and(|origin| origin == self.site)
    }
}

pub fn incoming() -> Option<Handoff> {
    let mut args = std::env::args_os().skip(1);
    let argument = args.next()?;
    if args.next().is_some() {
        return None;
    }
    Handoff::parse(argument.to_str()?)
}

fn destination(site: &str, id: &str, target: Target) -> Result<Url, String> {
    if !valid_id(id) {
        return Err("请输入有效的设备 ID，仅支持字母、数字、下划线和短横线".into());
    }
    let mut url = Url::parse(&normalize_site(site)?).map_err(|_| "无效的站点地址")?;
    url.set_path("/webclient/");
    let fragment = match target {
        Target::Web => format!("/{id}"),
        Target::Watch => format!("/?id={id}&mode=watch"),
    };
    url.set_fragment(Some(&fragment));
    Ok(url)
}

pub fn launch(
    site: &str,
    _account_guid: &str,
    id: &str,
    _row_id: Option<i32>,
    target: Target,
) -> Result<(), String> {
    // This route only prefills the browser UI. No account information leaves the app.
    open::that_detached(destination(site, id, target)?.as_str())
        .map_err(|_| "无法打开默认浏览器".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SITE: &str = "https://example.test:8443";
    const URI: &str = "lumapier-desktop://handoff-v1/desktop/001234567?site=https%3A%2F%2Fexample.test%3A8443&account=42&row=9";

    #[test]
    fn web_only_prefills_the_target_in_the_fragment() {
        assert_eq!(
            destination(SITE, "Desk_A-2", Target::Web).unwrap().as_str(),
            "https://example.test:8443/webclient/#/Desk_A-2"
        );
        for site in [
            "http://example.test",
            "https://x@example.test",
            "https://example.test/?id",
        ] {
            assert!(destination(site, "Desk_A-2", Target::Web).is_err());
            assert!(destination(site, "Desk_A-2", Target::Watch).is_err());
        }
    }

    #[test]
    fn watch_mode_is_explicit_and_only_in_the_fragment() {
        let url = destination(SITE, "001Desk_A-2", Target::Watch).unwrap();
        assert_eq!(
            url.as_str(),
            "https://example.test:8443/webclient/#/?id=001Desk_A-2&mode=watch"
        );
        assert!(url.query().is_none());
    }

    #[test]
    fn console_handoff_requires_the_same_account_origin_and_record() {
        for uri in [
            URI.to_owned(),
            URI.replace("lumapier-desktop:", "lumapier:"),
        ] {
            let target = Handoff::parse(&uri).unwrap();
            assert!(target.matches(SITE, "42", "001234567", Some(9)));
            assert!(target.matches("https://EXAMPLE.test:8443/", "42", "001234567", Some(9)));
            assert!(!target.matches("https://example.test", "42", "001234567", Some(9)));
            assert!(!target.matches(SITE, "41", "001234567", Some(9)));
            assert!(!target.matches(SITE, "42", "1234567", Some(9)));
            assert!(!target.matches(SITE, "42", "001234567", None));
            assert!(!target.matches(SITE, "42", "001234567", Some(10)));
        }
    }

    #[test]
    fn rejects_invalid_targets_in_both_directions() {
        for id in [
            "",
            "a/b",
            "../desk",
            "a&b",
            "a&mode=control",
            "a@host",
            "127.0.0.1",
            "-arg",
            "a\nb",
            "a?token",
            "a%2Fb",
            &"a".repeat(65),
        ] {
            assert!(destination(SITE, id, Target::Web).is_err());
            assert!(destination(SITE, id, Target::Watch).is_err());
            assert!(Handoff::parse(&URI.replace("001234567", id)).is_none());
        }
    }

    #[test]
    fn rejects_unknown_modes_ambiguous_fields_and_invalid_origins() {
        for (needle, replacement) in [
            ("handoff-v1", "connect"),
            ("desktop/", "view/"),
            ("desktop/", "file/"),
            ("https%3A", "http%3A"),
            ("example.test", "user%40example.test"),
            ("example.test", "example.test%2Fpath"),
            ("example.test", "%0Aexample.test"),
            ("row=9", "account=9"),
            ("row=9", "row=9&row=9"),
            ("row=9", "row=9&auth=abc"),
            ("row=9", "row=9#other"),
            ("row=9", "row=2147483648"),
            ("account=42", "account=0"),
            ("account=42", "account=042"),
            ("account=42", "account=-42"),
            ("account=42", "account=42%20"),
        ] {
            assert!(Handoff::parse(&URI.replace(needle, replacement)).is_none());
        }
    }
}
