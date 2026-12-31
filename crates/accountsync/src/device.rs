//! This device and the account's data key: its key pair on disk, the key it
//! holds, the recovery code waiting to be shown once, and the two ways a
//! new device gets the key -- another device approves it, or the recovery
//! code opens it.
//!
//! The data key passes between devices only sealed to the receiving
//! device's public key (HPKE, crates/orgkeys). Unlike an organisation's
//! keyring, nothing hands it over by itself: a new device waits until the
//! person, on a device that holds the key, says yes to it ("Let Galaxy S22
//! Ultra read your apps' data?") -- S2 puts that question in Krate's home;
//! [`approve`] is what answering it does.
//!
//! On disk, under the player's account-sync folder, one folder per account
//! (named by a hash of the hub's account id): `device.json` (the device's
//! private key, sealed with the machine key Krate keeps for store.secret),
//! `held.json` (the envelope, which opens only with that key) and, until it
//! is shown, `recovery-code` (sealed the same way).

use std::path::{Path, PathBuf};

use krate_orgkeys::{KeyError, KeyPair, Keyring, RecoveryCode};
use serde_json::Value;

use crate::hub::{Hub, HubError};
use crate::keys;
pub use crate::keys::{device_names, pending_in, PendingDevice};
use crate::seal::keyring_label;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    Hub(HubError),
    Key(KeyError),
    Io(String),
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::Hub(error) => write!(f, "{error}"),
            SyncError::Key(error) => write!(f, "{error}"),
            SyncError::Io(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<HubError> for SyncError {
    fn from(error: HubError) -> Self {
        SyncError::Hub(error)
    }
}

impl From<KeyError> for SyncError {
    fn from(error: KeyError) -> Self {
        SyncError::Key(error)
    }
}

fn io(error: std::io::Error) -> SyncError {
    SyncError::Io(error.to_string())
}

const DEVICE_CONTEXT: &str = "krate account sync device key";
const CODE_CONTEXT: &str = "krate account sync recovery code";

/// This device, signed in to one account.
pub struct Account {
    /// The hub's id for the account.
    pub id: String,
    /// This device's key pair for this account.
    pub device: KeyPair,
    /// What the account's device list calls this device.
    pub name: String,
    dir: PathBuf,
    machine_key: Vec<u8>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Account({}, device {})", self.id, self.device.id())
    }
}

/// Where this device stands with the account's data key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyStatus {
    /// It holds the key: its apps' data syncs.
    Holds(Keyring),
    /// Registered, and waiting for another device to approve it (or for the
    /// recovery code).
    Waiting,
}

/// The folder one account's files live in: a hash of its id, so an id is
/// never a path.
pub use crate::toggles::slot;

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write_private(path: &Path, text: &str) -> Result<(), SyncError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, text).map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&temp, path).map_err(io)
}

fn seal_at_rest(machine_key: &[u8], context: &str, plain: &[u8]) -> Result<Value, SyncError> {
    if machine_key.is_empty() {
        return Ok(serde_json::json!({ "plain": krate_orgkeys::hex(plain) }));
    }
    Ok(serde_json::json!({ "sealed": krate_orgkeys::seal_local(machine_key, context, plain)? }))
}

fn open_at_rest(machine_key: &[u8], context: &str, kept: &Value) -> Result<Vec<u8>, SyncError> {
    if let Some(sealed) = kept["sealed"].as_str() {
        return Ok(krate_orgkeys::open_local(machine_key, context, sealed)?);
    }
    kept["plain"]
        .as_str()
        .and_then(krate_orgkeys::unhex)
        .ok_or(SyncError::Key(KeyError::Malformed("device key file")))
}

impl Account {
    fn dir(&self) -> &Path {
        &self.dir
    }

    /// This device's files for `account`, its key pair made the first time.
    pub fn load(
        device_dir: &Path,
        account: &str,
        machine_key: &[u8],
        name: &str,
    ) -> Result<Account, SyncError> {
        let dir = device_dir.join(slot(account));
        let path = dir.join("device.json");
        let device = match read_json(&path) {
            Some(kept) => {
                let secret = open_at_rest(machine_key, DEVICE_CONTEXT, &kept)?;
                KeyPair::from_secret(&secret)?
            }
            None => {
                let pair = KeyPair::generate();
                let kept = seal_at_rest(machine_key, DEVICE_CONTEXT, pair.secret())?;
                write_private(&path, &kept.to_string())?;
                pair
            }
        };
        Ok(Account {
            id: account.to_string(),
            device,
            name: name.to_string(),
            dir,
            machine_key: machine_key.to_vec(),
        })
    }

    /// The key this device held last time, without asking the hub.
    pub fn held(&self) -> Option<Keyring> {
        let kept = read_json(&self.dir().join("held.json"))?;
        Keyring::open(
            kept["envelope"].as_str()?,
            &self.device,
            &keyring_label(&self.id),
        )
        .ok()
    }

    fn keep_held(&self, envelope: &str) -> Result<(), SyncError> {
        write_private(
            &self.dir().join("held.json"),
            &serde_json::json!({ "envelope": envelope }).to_string(),
        )
    }

    fn keep_code(&self, code: &RecoveryCode) -> Result<(), SyncError> {
        let kept = seal_at_rest(&self.machine_key, CODE_CONTEXT, code.display().as_bytes())?;
        write_private(&self.dir().join("recovery-code"), &kept.to_string())
    }

    /// Is a recovery code waiting to be shown?
    pub fn recovery_code_waiting(&self) -> bool {
        self.dir().join("recovery-code").exists()
    }

    /// The recovery code made at first set-up, once: it is gone from this
    /// device after this answers it. Krate shows it and asks the person to
    /// write it down.
    pub fn take_recovery_code(&self) -> Option<String> {
        let code = self.recovery_code()?;
        self.forget_recovery_code();
        Some(code)
    }

    /// The recovery code waiting to be shown, left in place: Krate's home
    /// shows it until the person says they wrote it down
    /// ([`Account::forget_recovery_code`]), so a screen closed by accident
    /// does not lose it.
    pub fn recovery_code(&self) -> Option<String> {
        let kept = read_json(&self.dir().join("recovery-code"))?;
        let code = open_at_rest(&self.machine_key, CODE_CONTEXT, &kept).ok()?;
        String::from_utf8(code).ok()
    }

    /// The person has the code: it is gone from this device.
    pub fn forget_recovery_code(&self) {
        let _ = std::fs::remove_file(self.dir().join("recovery-code"));
    }

    /// Register this device if the hub does not know it, take the key if a
    /// device approved it, and make the account's first key if there is
    /// none -- this is then the first device, and a recovery code waits to
    /// be shown.
    pub fn refresh(&self, hub: &Hub) -> Result<KeyStatus, SyncError> {
        self.refresh_with_view(hub).map(|(status, _)| status)
    }

    /// [`Account::refresh`], with the hub's view it ended on: the device
    /// list, for the names "keep both" puts on a key.
    pub fn refresh_with_view(&self, hub: &Hub) -> Result<(KeyStatus, Value), SyncError> {
        let id = self.device.id();
        let mut view = hub.view(Some(&id))?;
        if view["device"].is_null() {
            hub.register(&id, &self.device.public_hex(), &self.name)?;
            view = hub.view(Some(&id))?;
        }
        if view["key"].is_null() {
            match self.first_key(hub) {
                Ok(ring) => return Ok((KeyStatus::Holds(ring), view)),
                // Another device made it a moment ago: take the answer.
                Err(SyncError::Hub(HubError::Refused { reason, .. })) if reason == "key-exists" => {
                    view = hub.view(Some(&id))?;
                }
                Err(other) => return Err(other),
            }
        }
        let Some(blob) = view["envelope"]["blob"].as_str() else {
            return Ok((KeyStatus::Waiting, view));
        };
        let ring = keys::open_checked(&self.id, &self.device, blob, &view)?;
        self.keep_held(blob)?;
        Ok((KeyStatus::Holds(ring), view))
    }

    fn first_key(&self, hub: &Hub) -> Result<Keyring, SyncError> {
        let first = keys::first_key(&self.id, &self.device)?;
        hub.init(&first.init)?;
        self.keep_held(&first.envelope)?;
        self.keep_code(&first.code)?;
        Ok(first.ring)
    }

    /// The devices waiting for the key, for Krate to ask about.
    pub fn pending(&self, hub: &Hub) -> Result<Vec<PendingDevice>, SyncError> {
        let view = hub.view(Some(&self.device.id()))?;
        Ok(pending_in(&view, &self.device.id()))
    }

    /// Yes to a waiting device: seal the key to its public key. The public
    /// key is checked against its id, so the hub cannot list one device and
    /// hand over another's key under its name.
    pub fn approve(&self, hub: &Hub, ring: &Keyring, device: &str) -> Result<(), SyncError> {
        let view = hub.view(Some(&self.device.id()))?;
        keys::check_public(ring, &view)?;
        let public =
            keys::listed_public(&view, device).ok_or(SyncError::Hub(HubError::Refused {
                status: 404,
                reason: "device-unknown".into(),
                message: "that device is not one of this account's".into(),
            }))??;
        let blob = ring.seal_to(&public)?;
        hub.grant(device, ring.current().0, &blob, &self.device.id())?;
        Ok(())
    }

    /// No other device at hand: the recovery code opens the key for this
    /// one.
    pub fn recover(&self, hub: &Hub, code: &str) -> Result<Keyring, SyncError> {
        if RecoveryCode::parse(code).is_none() {
            return Err(SyncError::Key(KeyError::Malformed(
                "recovery code: 26 letters and digits",
            )));
        }
        let id = self.device.id();
        if hub.view(Some(&id))?["device"].is_null() {
            hub.register(&id, &self.device.public_hex(), &self.name)?;
        }
        let stored = hub.recovery()?;
        let (ring, envelope) = keys::recovered(&self.id, &self.device, code, &stored)?;
        hub.grant(&id, ring.current().0, &envelope, "recovery")?;
        self.keep_held(&envelope)?;
        Ok(ring)
    }
}

/// Which account a sign-in is: the hub's id for it.
pub fn account_of(hub: &Hub) -> Result<String, SyncError> {
    let view = hub.view(None)?;
    view["account"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .ok_or_else(|| SyncError::Hub(HubError::Hub("the hub named no account".into())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_key_is_kept_sealed_and_comes_back_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let key = vec![7u8; 32];
        let first = Account::load(dir.path(), "u1", &key, "Mac").unwrap();
        let again = Account::load(dir.path(), "u1", &key, "Mac").unwrap();
        assert_eq!(first.device, again.device);
        let text =
            std::fs::read_to_string(dir.path().join(slot("u1")).join("device.json")).unwrap();
        assert!(!text.contains(&krate_orgkeys::hex(first.device.secret())));
        assert!(
            Account::load(dir.path(), "u1", &[9u8; 32], "Mac").is_err(),
            "another machine key"
        );
        let other = Account::load(dir.path(), "u2", &key, "Mac").unwrap();
        assert_ne!(other.device, first.device, "one key pair per account");
    }

    #[test]
    fn the_recovery_code_is_shown_once() {
        let dir = tempfile::tempdir().unwrap();
        let account = Account::load(dir.path(), "u1", &[7u8; 32], "Mac").unwrap();
        let code = RecoveryCode::generate().unwrap();
        account.keep_code(&code).unwrap();
        assert!(account.recovery_code_waiting());
        assert_eq!(account.recovery_code(), Some(code.display()), "a look");
        assert_eq!(account.recovery_code(), Some(code.display()), "keeps it");
        assert_eq!(account.take_recovery_code(), Some(code.display()));
        assert_eq!(account.take_recovery_code(), None);
        assert!(!account.recovery_code_waiting());
    }

    #[test]
    fn pending_lists_only_devices_without_the_current_key() {
        let view = serde_json::json!({
            "key": { "version": 1 },
            "devices": [
                { "device_id": "aaaaaaaaaaaaaaaa", "name": "Mac", "holds": 1 },
                { "device_id": "bbbbbbbbbbbbbbbb", "name": "Galaxy S22", "holds": null, "added_at": 5 },
                { "device_id": "cccccccccccccccc", "name": "iPhone", "holds": null },
            ]
        });
        let pending = pending_in(&view, "cccccccccccccccc");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].name, "Galaxy S22");
        assert_eq!(device_names(&view)["aaaaaaaaaaaaaaaa"], "Mac");
    }
}
