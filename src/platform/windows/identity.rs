//! Product defaults and installation lookup, without accessing the live registry.

pub(crate) const DEFAULT_NAME: &str = "LumaPier";
pub(crate) const HKLM_PREFIX: &str = "HKEY_LOCAL_MACHINE\\";
const UPSTREAM_NAME: &str = "RustDesk";
const UPSTREAM_INNO_KEY: &str = "{54E86BC2-6C85-41F3-A9EB-1A94AC9B1F93}_is1";

pub(crate) fn apply_default_name(name: &mut String) {
    // Flutter can initialize the library again after a signed custom profile loaded.
    if name == UPSTREAM_NAME {
        *name = DEFAULT_NAME.to_owned();
    }
}

pub(crate) fn get_subkey(name: &str, wow: bool) -> String {
    let view = if wow { "Wow6432Node\\" } else { "" };
    format!("{HKLM_PREFIX}Software\\{view}Microsoft\\Windows\\CurrentVersion\\Uninstall\\{name}")
}

pub(crate) fn install_subkey(app_name: &str, has_location: impl Fn(&str) -> bool) -> String {
    let state = format!("{HKLM_PREFIX}Software\\{app_name}\\InstallState\\{app_name}");
    if has_location(&state) {
        return state;
    }
    // The upstream Inno Setup GUID belongs exclusively to RustDesk.
    if app_name.eq_ignore_ascii_case(UPSTREAM_NAME) {
        for wow in [false, true] {
            let key = get_subkey(UPSTREAM_INNO_KEY, wow);
            if has_location(&key) {
                return key;
            }
        }
    }
    let key = get_subkey(app_name, true);
    if has_location(&key) {
        return key;
    }
    get_subkey(app_name, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_idempotent_and_preserves_custom_profiles() {
        let mut name = String::from("RustDesk");
        apply_default_name(&mut name);
        apply_default_name(&mut name);
        assert_eq!(name, "LumaPier");
        name = String::from("Custom");
        apply_default_name(&mut name);
        assert_eq!(name, "Custom");
    }

    #[test]
    fn msi_install_state_takes_precedence() {
        let key = install_subkey(DEFAULT_NAME, |_| true);
        assert_eq!(
            key,
            r"HKEY_LOCAL_MACHINE\Software\LumaPier\InstallState\LumaPier"
        );
    }

    #[test]
    fn separate_from_upstream_installations_in_both_views() {
        for wow in [false, true] {
            let old = get_subkey(UPSTREAM_INNO_KEY, wow);
            let current = get_subkey(DEFAULT_NAME, wow);
            assert_eq!(install_subkey(UPSTREAM_NAME, |key| key == old), old);
            assert_eq!(
                install_subkey(DEFAULT_NAME, |key| key == old || key == current),
                current
            );
            assert_eq!(
                install_subkey(DEFAULT_NAME, |key| key == old),
                get_subkey(DEFAULT_NAME, false)
            );
        }
    }
}
