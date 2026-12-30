use super::{protocol::users, Error, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use mika_core::secrets::{Secret, SecretStore};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use std::path::Path;

pub(super) const SESSION_KEY: &str = "telegram-personal-db-v1";
pub(super) const APP_KEY: &str = "telegram-personal-app-v1";

/// Only this view is sent to the owner's settings. No raw updates, login
/// links, API keys, server messages or password hints are serialized.
#[derive(Clone, serde::Serialize)]
pub struct Status {
    pub phase: &'static str,
    pub account: Option<String>,
    pub qr: Option<String>,
    pub reason: Option<&'static str>,
    pub remembered: bool,
}
impl Status {
    pub(super) fn new(phase: &'static str) -> Self {
        Self {
            phase,
            account: None,
            qr: None,
            reason: None,
            remembered: false,
        }
    }
    pub(super) fn failed(reason: &'static str) -> Self {
        Self {
            reason: Some(reason),
            ..Self::new("error")
        }
    }
}

pub(super) struct Login {
    pub status: Status,
    parameters: Option<Value>,
}
fn key_for(path: &Path, secrets: &dyn SecretStore) -> Result<Secret> {
    if !path.is_absolute() {
        return Err(Error::Storage);
    }
    std::fs::create_dir_all(path).map_err(|_| Error::Storage)?;
    let meta = path.symlink_metadata().map_err(|_| Error::Storage)?;
    if !meta.is_dir() || meta.is_symlink() {
        return Err(Error::Storage);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(Error::Storage);
        }
    }
    if let Some(key) = secrets.get(SESSION_KEY).map_err(|_| Error::Storage)? {
        if STANDARD.decode(key.expose()).is_ok_and(|v| v.len() == 32) {
            return Ok(key);
        }
        return Err(Error::Storage);
    }
    if std::fs::read_dir(path)
        .map_err(|_| Error::Storage)?
        .next()
        .is_some()
    {
        return Err(Error::Storage);
    }
    let mut random = [0u8; 32];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| Error::Storage)?;
    let key = Secret::new(STANDARD.encode(random));
    secrets.set(SESSION_KEY, &key).map_err(|_| Error::Storage)?;
    Ok(key)
}

fn qr_image(link: &str) -> Result<String> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let token = link
        .strip_prefix("tg://login?token=")
        .ok_or(Error::Protocol)?;
    if !(16..=256).contains(&token.len())
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'='))
    {
        return Err(Error::Protocol);
    }
    let qr = QrCode::encode_text(link, QrCodeEcc::Medium).map_err(|_| Error::Protocol)?;
    let width = (qr.size() + 8) * 5;
    let mut pixels = Vec::with_capacity((width * width) as usize);
    for y in 0..width {
        for x in 0..width {
            pixels.push(if qr.get_module(x / 5 - 4, y / 5 - 4) {
                0u8
            } else {
                255
            });
        }
    }
    let mut png = Vec::new();
    {
        let mut draw = png::Encoder::new(&mut png, width as u32, width as u32);
        draw.set_color(png::ColorType::Grayscale);
        draw.set_depth(png::BitDepth::Eight);
        let mut writer = draw.write_header().map_err(|_| Error::Protocol)?;
        writer
            .write_image_data(&pixels)
            .map_err(|_| Error::Protocol)?;
    }
    Ok(STANDARD.encode(png))
}

impl Login {
    pub fn new(path: &Path, secrets: &dyn SecretStore, api_id: i32, hash: Secret) -> Result<Self> {
        let api_hash = hash.expose();
        if api_id <= 0 || api_hash.len() != 32 || !api_hash.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err(Error::Credentials);
        }
        let key = key_for(path, secrets)?;
        let directory = path.to_str().ok_or(Error::Storage)?;
        let parameters = json!({"@type":"setTdlibParameters","@extra":"auth.start",
            "database_directory":directory,"files_directory":directory,
            "database_encryption_key":key.expose(),
            "use_file_database":false,"use_chat_info_database":false,"use_message_database":false,
            "use_secret_chats":false,"use_test_dc":false,"api_id":api_id,"api_hash":api_hash,
            "system_language_code":"ru","device_model":"Mika Desktop","system_version":"Windows",
            "application_version":env!("CARGO_PKG_VERSION")
        });
        Ok(Self {
            status: Status::new("starting"),
            parameters: Some(parameters),
        })
    }
    pub fn password(&mut self, value: &str) -> Result<Value> {
        if self.status.phase != "password" || value.is_empty() || value.len() > 1024 {
            return Err(Error::Login);
        }
        self.status = Status::new("checking");
        Ok(json!({"@type":"checkAuthenticationPassword","password":value,"@extra":"auth.password"}))
    }
    pub fn ready(&self) -> bool {
        self.status.phase == "ready"
    }
    pub fn event(&mut self, v: &Value) -> Result<Option<Value>> {
        let tag = v["@extra"].as_str().unwrap_or_default();
        if v["@type"] == "error" && tag.starts_with("auth.") {
            if tag == "auth.password" && self.status.phase == "checking" {
                self.status = Status::new("password");
                self.status.reason = Some("password");
                return Ok(None);
            }
            return Err(Error::Login);
        }
        if v["@type"] == "user" && tag == "auth.me" && self.status.phase == "identifying" {
            let account = users(v).into_iter().next().map(|u| format!("@{u}"));
            self.status = Status {
                account,
                ..Status::new("ready")
            };
            return Ok(None);
        }
        if v["@type"] != "updateAuthorizationState" {
            return Ok(None);
        }
        let state = &v["authorization_state"];
        let request = match state["@type"].as_str() {
            Some("authorizationStateWaitTdlibParameters") => self.parameters.take(),
            Some("authorizationStateWaitPhoneNumber") => {
                self.status = Status::new("starting");
                Some(
                    json!({"@type":"requestQrCodeAuthentication","@extra":"auth.qr","other_user_ids":[]}),
                )
            }
            Some("authorizationStateWaitOtherDeviceConfirmation") => {
                let image = qr_image(state["link"].as_str().ok_or(Error::Protocol)?)?;
                self.status = Status {
                    qr: Some(image),
                    ..Status::new("qr")
                };
                None
            }
            Some("authorizationStateWaitPassword") => {
                self.status = Status::new("password");
                None
            }
            Some("authorizationStateReady") => {
                self.status = Status::new("identifying");
                Some(json!({"@type":"getMe","@extra":"auth.me"}))
            }
            Some("authorizationStateClosing" | "authorizationStateLoggingOut") => {
                self.status = Status::new("closing");
                None
            }
            Some("authorizationStateClosed") => {
                self.status = Status::new("idle");
                return Err(Error::Closed);
            }
            _ => return Err(Error::Login),
        };
        Ok(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mika_core::secrets::MemorySecretStore;
    fn update(kind: &str) -> Value {
        json!({"@type":"updateAuthorizationState","authorization_state":{"@type":kind}})
    }
    const HASH: &str = "abcdef1234567890abcdef1234567890";
    #[test]
    fn login_requires_own_keys_hides_secrets_and_never_uses_a_phone_or_bot() {
        let secrets = MemorySecretStore::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("native");
        for (id, secret) in [(0, HASH), (42, "wrong"), (-1, HASH), (42, "../../files")] {
            assert!(Login::new(&path, &secrets, id, Secret::new(secret)).is_err());
        }
        let mut login = Login::new(&path, &secrets, 42, Secret::new(HASH)).unwrap();
        let req = login
            .event(&update("authorizationStateWaitTdlibParameters"))
            .unwrap()
            .unwrap();
        assert_eq!(req["@type"], "setTdlibParameters");
        assert_eq!(req["api_id"], 42);
        assert_eq!(req["api_hash"], HASH);
        assert_eq!(
            STANDARD
                .decode(req["database_encryption_key"].as_str().unwrap())
                .unwrap()
                .len(),
            32
        );
        for field in [
            "use_message_database",
            "use_chat_info_database",
            "use_secret_chats",
            "use_file_database",
        ] {
            assert_eq!(req[field], false);
        }
        let view = serde_json::to_string(&login.status).unwrap();
        assert!(!view.contains(HASH) && !view.contains("password"));
        assert_eq!(
            login
                .event(&update("authorizationStateWaitPhoneNumber"))
                .unwrap()
                .unwrap()["@type"],
            "requestQrCodeAuthentication"
        );
        let mut qr = update("authorizationStateWaitOtherDeviceConfirmation");
        qr["authorization_state"]["link"] = json!("https://other.invalid/?token=abcd");
        assert!(login.event(&qr).is_err());
        let link = "tg://login?token=0123456789ABCDEFGHIJabcdefgh_ijklmnop";
        qr["authorization_state"]["link"] = json!(link);
        assert!(login.event(&qr).unwrap().is_none());
        let view = serde_json::to_string(&login.status).unwrap();
        assert!(!view.contains(link) && !view.contains("tg://") && !view.contains(HASH));
        assert!(login.status.qr.as_ref().unwrap().starts_with("iVBOR"));
        assert!(login.password("before").is_err());
        login
            .event(&update("authorizationStateWaitPassword"))
            .unwrap();
        assert!(login.status.qr.is_none());
        let pass = login.password("example 2fa").unwrap();
        assert_eq!(pass["@type"], "checkAuthenticationPassword");
        assert!(!serde_json::to_string(&login.status)
            .unwrap()
            .contains("example 2fa"));
        let who = login
            .event(&update("authorizationStateReady"))
            .unwrap()
            .unwrap();
        assert_eq!(who["@type"], "getMe");
        assert!(!login.ready());
        let me = json!({"@type":"user","@extra":who["@extra"],"type":{"@type":"userTypeRegular"},"id":11,"usernames":{"active_usernames":["TheOwner"]}});
        login.event(&me).unwrap();
        assert!(login.ready());
        assert_eq!(login.status.account.as_deref(), Some("@theowner"));
        login
            .event(&update("authorizationStateLoggingOut"))
            .unwrap();
        assert!(!login.ready());
    }
    #[test]
    fn session_key_survives_restart_but_never_changes_silently() {
        let secrets = MemorySecretStore::default();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("native");
        let read = || {
            let mut login = Login::new(&path, &secrets, 42, Secret::new(HASH))?;
            Ok::<_, Error>(
                login
                    .event(&update("authorizationStateWaitTdlibParameters"))?
                    .unwrap()["database_encryption_key"]
                    .clone(),
            )
        };
        let key = read().unwrap();
        std::fs::write(path.join("td.binlog"), b"private").unwrap();
        assert_eq!(read().unwrap(), key);
        secrets.delete(SESSION_KEY).unwrap();
        assert!(read().is_err());
    }
}
