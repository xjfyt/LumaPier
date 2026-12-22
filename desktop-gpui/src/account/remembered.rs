//! A login may outlive the process, never the authenticated server session.
//! The only file outside the OS vault is a random, non-secret opt-in marker.
//! Removing it disables restoration even if the keychain is currently locked.
use super::{
    Api, BAD_RESPONSE, EXPIRED, Session, StatusCode, identity, normalize_site, read_response,
    request, required, send,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use uuid::Uuid;

pub const CAN_REMEMBER: bool = cfg!(any(windows, target_os = "macos"));
const STORE_ERROR: &str = "无法访问系统凭据库，请检查本机权限后重试";
const REMOVE_ERROR: &str = "无法清理本机登录信息，请检查系统凭据库和配置目录";
const DEVICE_CHANGED: &str = "本机标识已变化，请重新登录";
static STORE: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub(super) struct Persistence {
    forgotten: AtomicBool,
    generation: OnceLock<Uuid>,
}

// Never derive Debug. The server supplies the current display name on resume.
#[derive(Serialize, Deserialize)]
struct Saved {
    origin: String,
    installation: String,
    generation: String,
    guid: String,
    token: String,
}

struct Slot {
    key: String,
    marker: PathBuf,
}

impl Slot {
    fn new(origin: &str) -> Result<Self, String> {
        let dir = crate::settings::config_dir().ok_or(STORE_ERROR)?;
        Ok(Self::at(dir, origin))
    }

    fn at(dir: PathBuf, origin: &str) -> Self {
        let key = format!(
            "LumaPier.Session.v1.{:x}",
            Sha256::digest(origin.as_bytes())
        );
        let marker = dir.join(format!("{key}.enabled"));
        Self { key, marker }
    }

    fn generation(&self) -> Result<Option<Uuid>, String> {
        let file = match fs::File::open(&self.marker) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(STORE_ERROR.into()),
        };
        let mut data = Vec::new();
        file.take(37)
            .read_to_end(&mut data)
            .map_err(|_| STORE_ERROR)?;
        Ok(Uuid::try_parse_ascii(&data).ok())
    }

    fn disable(&self) -> Result<(), String> {
        match fs::remove_file(&self.marker) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err(REMOVE_ERROR.into()),
        }
    }

    fn clear(&self) -> Result<(), String> {
        let disabled = self.disable();
        vault::delete(&self.key).map_err(|_| REMOVE_ERROR)?;
        disabled
    }

    fn save(&self, session: &Session) -> Result<(), String> {
        let _guard = STORE.lock().map_err(|_| STORE_ERROR)?;
        let state = &session.persistence;
        if state.forgotten.load(Ordering::Acquire) {
            return Ok(());
        }
        if let Some(generation) = state.generation.get()
            && let Some(current) = self.generation()?
        {
            // A restored session must not recreate credentials after logout
            // or overwrite a different account saved by another instance.
            if current == *generation {
                return Ok(());
            }
            return Err("本机登录信息已更改，请重新登录".into());
        }
        self.disable()?;
        let origin = &session.api.origin;
        let installation = identity::login_id(origin)?;
        if session.api.installation.get() != Some(&installation) {
            return Err(DEVICE_CHANGED.into());
        }
        let generation = state.generation.get_or_init(Uuid::new_v4);
        let saved = Saved {
            origin: origin.clone(),
            installation,
            generation: generation.to_string(),
            token: session.token.to_string(),
            guid: session.guid.clone(),
        };
        let bytes = serde_json::to_vec(&saved).map_err(|_| STORE_ERROR)?;
        vault::put(&self.key, &bytes).map_err(|_| STORE_ERROR)?;
        if fs::File::create_new(&self.marker)
            .and_then(|mut file| file.write_all(generation.to_string().as_bytes()))
            .is_err()
        {
            self.clear()?;
            return Err(STORE_ERROR.into());
        }
        Ok(())
    }

    fn forget_if(&self, generation: Uuid) -> Result<(), String> {
        let _guard = STORE.lock().map_err(|_| REMOVE_ERROR)?;
        if self.generation()? == Some(generation) {
            self.clear()?;
        }
        Ok(())
    }

    fn restore(&self, api: Api) -> Result<Option<Session>, String> {
        let (generation, saved) = {
            let _guard = STORE.lock().map_err(|_| STORE_ERROR)?;
            let Some(generation) = self.generation()? else {
                return Ok(None);
            };
            let Some(bytes) = vault::get(&self.key).map_err(|_| STORE_ERROR)? else {
                self.disable()?;
                return Ok(None);
            };
            let Ok(saved) = serde_json::from_slice::<Saved>(&bytes) else {
                self.clear()?;
                return Err(EXPIRED.into());
            };
            (generation, saved)
        };
        let installation = identity::login_id(&api.origin)?;
        if saved.origin != api.origin
            || saved.installation != installation
            || saved.generation != generation.to_string()
            || saved.guid.trim().is_empty()
            || saved.token.is_empty()
            || saved.token.chars().any(char::is_control)
        {
            self.forget_if(generation)?;
            return Err(EXPIRED.into());
        }

        // Do not hold the store lock across a network round trip. No desktop
        // can reconnect before server-side expiry and revocation checks pass.
        let user = match request(
            api.get("user/info").bearer_auth(&saved.token),
            "站点无法验证已保存的登录，请稍后重试",
        ) {
            Ok(user) => user,
            Err(e) if e == EXPIRED => {
                self.forget_if(generation)?;
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        if required(&user, "guid")? != saved.guid {
            self.forget_if(generation)?;
            return Err(EXPIRED.into());
        }
        let username = required(&user, "name")?.to_owned();
        let _guard = STORE.lock().map_err(|_| STORE_ERROR)?;
        if self.generation()? != Some(generation) {
            return Ok(None);
        }
        api.installation
            .set(installation)
            .map_err(|_| BAD_RESPONSE)?;
        Ok(Some(Session {
            site: api.origin.clone(),
            api,
            username,
            guid: saved.guid,
            token: saved.token.into(),
            persistence: Arc::new(Persistence {
                generation: OnceLock::from(generation),
                forgotten: AtomicBool::new(false),
            }),
            local_id: Arc::default(),
        }))
    }
}

pub fn restore(site: &str) -> Result<Option<Session>, String> {
    if !CAN_REMEMBER || site.trim().is_empty() {
        return Ok(None);
    }
    let api = Api::new(site)?;
    Slot::new(&api.origin)?.restore(api)
}

pub fn forget_site(site: &str) -> Result<(), String> {
    if !CAN_REMEMBER || site.trim().is_empty() {
        return Ok(());
    }
    let slot = Slot::new(&normalize_site(site)?)?;
    let _guard = STORE.lock().map_err(|_| REMOVE_ERROR)?;
    slot.clear()
}

impl Session {
    /// Exchange a completed native login before registration or local storage.
    /// The server may already have revoked the original token if the response
    /// is lost. Only explicit unsupported/ineligible responses permit fallback.
    pub fn persistent(mut self) -> Result<Self, String> {
        if self.persistence.generation.get().is_some()
            || self.persistence.forgotten.load(Ordering::Acquire)
            || self.local_id.get().is_some()
        {
            return Err("请重新登录后开启长期登录".into());
        }
        let response = send(
            self.api
                .post("desktop/remember", &serde_json::json!({}))
                .bearer_auth(self.token.as_ref()),
        )?;
        if matches!(
            response.status(),
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED | StatusCode::FORBIDDEN
        ) {
            return Ok(self);
        }
        let result = read_response(response, "无法开启长期登录，请重新登录")?;
        let token = required(&result, "access_token")?;
        if result["code"].as_i64() != Some(0)
            || token == self.token.as_ref()
            || !token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(BAD_RESPONSE.into());
        }
        self.token = token.into();
        Ok(self)
    }

    pub fn remember(&self) -> Result<(), String> {
        if !CAN_REMEMBER {
            return Ok(());
        }
        Slot::new(&self.api.origin)?.save(self)
    }

    pub fn forget(&self) -> Result<(), String> {
        self.persistence.forgotten.store(true, Ordering::Release);
        if !CAN_REMEMBER {
            return Ok(());
        }
        let _guard = STORE.lock().map_err(|_| REMOVE_ERROR)?;
        let Some(generation) = self.persistence.generation.get() else {
            return Ok(());
        };
        let slot = Slot::new(&self.api.origin)?;
        if slot.generation()? == Some(*generation) {
            slot.clear()?;
        }
        Ok(())
    }
}

#[cfg(all(not(test), windows))]
mod vault {
    use windows::{
        Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*},
        core::{PCWSTR, PWSTR},
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(Some(0)).collect()
    }
    pub(super) fn get(name: &str) -> Result<Option<Vec<u8>>, ()> {
        let key = wide(name);
        let mut ptr = std::ptr::null_mut();
        // SAFETY: Target is NUL-terminated. On success CredReadW returns a
        // single allocation. Copy only its bounded blob and free it once.
        unsafe {
            if let Err(error) = CredReadW(PCWSTR(key.as_ptr()), CRED_TYPE_GENERIC, None, &mut ptr) {
                return if error.code() == ERROR_NOT_FOUND.to_hresult() {
                    Ok(None)
                } else {
                    Err(())
                };
            }
            let credential = ptr.as_ref().ok_or(())?;
            let len = credential.CredentialBlobSize;
            let result = if len == 0
                || len > CRED_MAX_CREDENTIAL_BLOB_SIZE
                || credential.CredentialBlob.is_null()
            {
                Err(())
            } else {
                Ok(Some(
                    std::slice::from_raw_parts(credential.CredentialBlob, len as usize).to_vec(),
                ))
            };
            CredFree(ptr.cast());
            result
        }
    }
    pub(super) fn put(name: &str, bytes: &[u8]) -> Result<(), ()> {
        if bytes.is_empty() || bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(());
        }
        let mut key = wide(name);
        let mut label = wide("LumaPier");
        let item = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(key.as_mut_ptr()),
            UserName: PWSTR(label.as_mut_ptr()),
            CredentialBlobSize: bytes.len() as u32,
            CredentialBlob: bytes.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: all buffers are alive for this synchronous, input-only call.
        unsafe { CredWriteW(&item, 0) }.map_err(|_| ())
    }
    pub(super) fn delete(name: &str) -> Result<(), ()> {
        let key = wide(name);
        // SAFETY: key stays alive for the whole call and is NUL-terminated.
        match unsafe { CredDeleteW(PCWSTR(key.as_ptr()), CRED_TYPE_GENERIC, None) } {
            Ok(()) => Ok(()),
            Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
            Err(_) => Err(()),
        }
    }
}

#[cfg(all(not(test), target_os = "macos"))]
mod vault {
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    const SERVICE: &str = "LumaPier Desktop";
    const NOT_FOUND: i32 = -25300; // errSecItemNotFound
    pub(super) fn get(name: &str) -> Result<Option<Vec<u8>>, ()> {
        match get_generic_password(SERVICE, name) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(_) => Err(()),
        }
    }
    pub(super) fn put(name: &str, bytes: &[u8]) -> Result<(), ()> {
        set_generic_password(SERVICE, name, bytes).map_err(|_| ())
    }
    pub(super) fn delete(name: &str) -> Result<(), ()> {
        match delete_generic_password(SERVICE, name) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            Err(_) => Err(()),
        }
    }
}

#[cfg(not(any(test, windows, target_os = "macos")))]
mod vault {
    pub(super) fn get(_: &str) -> Result<Option<Vec<u8>>, ()> {
        Ok(None)
    }
    pub(super) fn put(_: &str, _: &[u8]) -> Result<(), ()> {
        Err(())
    }
    pub(super) fn delete(_: &str) -> Result<(), ()> {
        Ok(())
    }
}

#[cfg(test)]
mod vault {
    use std::{cell::RefCell, collections::HashMap};
    thread_local! {static TEST:RefCell<HashMap<String,Vec<u8>>>=RefCell::default();}
    pub(super) fn get(name: &str) -> Result<Option<Vec<u8>>, ()> {
        Ok(TEST.with_borrow(|m| m.get(name).cloned()))
    }
    pub(super) fn put(name: &str, b: &[u8]) -> Result<(), ()> {
        TEST.with_borrow_mut(|m| m.insert(name.into(), b.to_vec()));
        Ok(())
    }
    pub(super) fn delete(name: &str) -> Result<(), ()> {
        TEST.with_borrow_mut(|m| m.remove(name));
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{self, LoginStep, tests::mock};
    use serde_json::{Value, json};

    fn fixture(api: &Api) -> (Slot, Session) {
        // Only the test vault is compiled under cfg(test). Nothing reaches
        // the OS store or the user's real configuration directory.
        let slot = Slot::at(std::env::temp_dir(), &api.origin);
        let session = account::fixture_session();
        let session = Session {
            site: api.origin.clone(),
            api: api.clone(),
            ..session
        };
        session
            .api
            .installation
            .set(identity::login_id(&api.origin).unwrap())
            .unwrap();
        (slot, session)
    }

    #[test]
    fn logout_cancels_pending_writes_even_on_a_session_clone() {
        let (api, _) = mock(vec![]);
        let (slot, session) = fixture(&api);
        let pending = session.clone();
        session.forget().unwrap();
        slot.save(&pending).unwrap();
        assert!(slot.generation().unwrap().is_none());
        assert!(vault::get(&slot.key).unwrap().is_none());
        assert!(account::restore("").unwrap().is_none());
        assert!(account::forget_site("").is_ok());
    }

    #[test]
    fn exchange_does_not_write_to_the_vault_or_renew_an_existing_grant() {
        let (api, worker) = mock(vec![
            (200, json!({"code":0,"access_token":"new-desktop"})),
            (200, json!({"guid":"123","name":"Owner"})),
        ]);
        let (slot, session) = fixture(&api);
        let session = session.persistent().unwrap();
        assert!(session.persistence.generation.get().is_none());
        assert!(vault::get(&slot.key).unwrap().is_none());
        slot.save(&session).unwrap();
        let restored = slot.restore(api).unwrap().unwrap();
        assert!(restored.token.as_ref() == "new-desktop");
        assert!(restored.persistent().is_err());
        assert_eq!(worker.join().unwrap().len(), 2);
        slot.clear().unwrap();
    }

    #[test]
    fn resume_rechecks_the_server_after_a_completed_password_or_sso_login() {
        let ok = json!({"type":"access_token","access_token":"fixture","user":{"guid":"123","name":"Owner"}});
        for via_sso in [false, true] {
            let mut responses = vec![];
            if via_sso {
                responses.push((
                    200,
                    json!({"url":"https://sso.example.test/","code":"login-code"}),
                ));
            }
            responses.push((200, ok.clone()));
            responses.push((200, json!({"guid":"123","name":"Owner2"})));
            let (api, worker) = mock(responses);
            let slot = Slot::at(std::env::temp_dir(), &api.origin);
            let step = if via_sso {
                let sso = account::begin_sso_with_api(api.clone(), "sso").unwrap();
                sso.poll().unwrap().unwrap()
            } else {
                account::login_with_api(api.clone(), "Owner", "test-password").unwrap()
            };
            let LoginStep::SignedIn(session) = step else {
                panic!("incomplete login")
            };
            slot.save(&session).unwrap();
            let file = fs::read_to_string(&slot.marker).unwrap();
            assert!(Uuid::parse_str(&file).is_ok());
            let saved: Value =
                serde_json::from_slice(&vault::get(&slot.key).unwrap().unwrap()).unwrap();
            assert!(saved.get("password").is_none() && saved.get("code").is_none());
            drop(session);
            let restored = slot.restore(api).unwrap().unwrap();
            assert_eq!(restored.username, "Owner2");
            assert_eq!(restored.guid, "123");
            assert!(restored.local_id.get().is_none());
            slot.clear().unwrap();
            worker.join().unwrap();
        }
    }

    #[test]
    fn outage_preserves_login_but_revocation_removes_it() {
        let (api, worker) = mock(vec![(503, json!({})), (401, json!({}))]);
        let (slot, session) = fixture(&api);
        slot.save(&session).unwrap();
        assert!(slot.restore(api.clone()).is_err());
        assert!(slot.generation().unwrap().is_some());
        assert_eq!(slot.restore(api).err().as_deref(), Some(EXPIRED));
        assert!(slot.generation().unwrap().is_none());
        assert!(vault::get(&slot.key).unwrap().is_none());
        worker.join().unwrap();
    }

    #[test]
    fn invalid_site_installation_generation_or_account_never_resumes() {
        let (api, worker) = mock(vec![(200, json!({"guid":"other","name":"Owner"}))]);
        let (slot, session) = fixture(&api);
        for field in ["origin", "installation", "generation", "guid"] {
            slot.save(&session).unwrap();
            let mut saved: Value =
                serde_json::from_slice(&vault::get(&slot.key).unwrap().unwrap()).unwrap();
            saved[field] = json!("changed");
            vault::put(&slot.key, &serde_json::to_vec(&saved).unwrap()).unwrap();
            assert_eq!(slot.restore(api.clone()).err().as_deref(), Some(EXPIRED));
            assert!(slot.generation().unwrap().is_none());
        }
        assert_eq!(worker.join().unwrap().len(), 1);
    }

    #[test]
    fn stale_logouts_do_not_erase_a_newer_login_and_disabled_marker_blocks_stale_secrets() {
        let (api, _) = mock(vec![]);
        let (slot, old) = fixture(&api);
        let (_, new) = fixture(&api);
        slot.save(&old).unwrap();
        let old_generation = slot.generation().unwrap().unwrap();
        slot.save(&new).unwrap();
        slot.forget_if(old_generation).unwrap();
        assert_ne!(slot.generation().unwrap().unwrap(), old_generation);
        slot.disable().unwrap();
        assert!(vault::get(&slot.key).unwrap().is_some());
        assert!(slot.restore(api).unwrap().is_none());
        slot.clear().unwrap();
    }
}
