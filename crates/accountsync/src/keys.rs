//! What a device does with the account's key, as plain steps: no disk, no
//! network, no clock. A computer and a phone ([`crate::device`]) and a
//! browser tab (crates/validator-wasm) run the same ones, so what a tab may
//! open and hand on is decided by one piece of code.

use std::collections::BTreeMap;

use krate_orgkeys::{
    device_id, recovery_keypair, KeyError, KeyPair, Keyring, RecoveryCode, RecoveryParams,
};
use serde_json::Value;

use crate::seal::{keyring_label, new_account_key};

/// A device of the account that does not hold the key yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingDevice {
    pub device_id: String,
    pub name: String,
    pub added_at: u64,
}

/// The account's first key, made on its first device.
pub struct FirstKey {
    pub ring: Keyring,
    /// Shown to the person once.
    pub code: RecoveryCode,
    /// The key sealed to this device.
    pub envelope: String,
    /// What the hub is sent (`POST /account/sync/init`): public keys and
    /// sealed copies only.
    pub init: Value,
}

pub fn first_key(account: &str, device: &KeyPair) -> Result<FirstKey, KeyError> {
    let ring = new_account_key(account);
    let code = RecoveryCode::generate()?;
    let params = RecoveryParams::generate()?;
    let recovery = recovery_keypair(&code, &params)?;
    let envelope = ring.seal_to(&device.public())?;
    let init = serde_json::json!({
        "device_id": device.id(),
        "version": ring.current().0,
        "public_key": ring.current().1.public_hex(),
        "envelope": envelope,
        "recovery": {
            "public_key": recovery.public_hex(),
            "params": params.to_json(),
            "blob": ring.seal_to(&recovery.public())?,
        },
    });
    Ok(FirstKey {
        ring,
        code,
        envelope,
        init,
    })
}

/// The key in `envelope`, which must open for this device and be the one the
/// hub's `view` names.
pub fn open_checked(
    account: &str,
    device: &KeyPair,
    envelope: &str,
    view: &Value,
) -> Result<Keyring, KeyError> {
    let ring = Keyring::open(envelope, device, &keyring_label(account))?;
    check_public(&ring, view)?;
    Ok(ring)
}

/// The hub's public key for the current version is the one this device
/// holds: a hub cannot slip in a key of its own.
pub fn check_public(ring: &Keyring, view: &Value) -> Result<(), KeyError> {
    let version = view["key"]["version"].as_u64().unwrap_or(0) as u32;
    let public = view["key"]["public_key"].as_str().unwrap_or("");
    match ring.version(version) {
        Some(mine) if mine.public_hex() == public => Ok(()),
        _ => Err(KeyError::Malformed(
            "account key: the hub's differs from the one this device holds",
        )),
    }
}

/// The public key `view` lists for `device`, or `None` when it lists no such
/// device. It is checked against the id, so the hub cannot list one device
/// and hand over another's key under its name.
pub fn listed_public(view: &Value, device: &str) -> Option<Result<[u8; 32], KeyError>> {
    let listed = view["devices"]
        .as_array()?
        .iter()
        .find(|d| d["device_id"].as_str() == Some(device))?;
    let public = krate_orgkeys::unhex(listed["public_key"].as_str().unwrap_or(""))
        .and_then(|b| <[u8; 32]>::try_from(b.as_slice()).ok());
    Some(match public {
        Some(public) if device_id(&public) == device => Ok(public),
        Some(_) => Err(KeyError::Malformed(
            "the hub listed a public key that is not that device's",
        )),
        None => Err(KeyError::Malformed("device public key")),
    })
}

/// The key opened with the recovery code, and sealed to this device.
/// `stored` is the hub's `GET /account/sync/recovery`.
pub fn recovered(
    account: &str,
    device: &KeyPair,
    code: &str,
    stored: &Value,
) -> Result<(Keyring, String), KeyError> {
    let code = RecoveryCode::parse(code)
        .ok_or(KeyError::Malformed("recovery code: 26 letters and digits"))?;
    let params = RecoveryParams::from_json(&stored["params"])?;
    let recovery = recovery_keypair(&code, &params)?;
    if Some(recovery.public_hex().as_str()) != stored["public_key"].as_str() {
        return Err(KeyError::Open);
    }
    let ring = Keyring::open(
        stored["blob"].as_str().unwrap_or(""),
        &recovery,
        &keyring_label(account),
    )?;
    let envelope = ring.seal_to(&device.public())?;
    Ok((ring, envelope))
}

/// The devices in `view` that do not hold the current key, except `me`.
pub fn pending_in(view: &Value, me: &str) -> Vec<PendingDevice> {
    let current = view["key"]["version"].as_u64();
    view["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["device_id"].as_str() != Some(me))
        .filter(|d| current.is_some() && d["holds"].as_u64() != current)
        .filter_map(|d| {
            Some(PendingDevice {
                device_id: d["device_id"].as_str()?.to_string(),
                name: d["name"].as_str().unwrap_or("").to_string(),
                added_at: d["added_at"].as_u64().unwrap_or(0),
            })
        })
        .collect()
}

/// The account's device names by id, for "keep both".
pub fn device_names(view: &Value) -> BTreeMap<String, String> {
    view["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            Some((
                d["device_id"].as_str()?.to_string(),
                d["name"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect()
}
