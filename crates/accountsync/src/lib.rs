//! A signed-in person's own app data on every device they have (IC-981,
//! founder decision F-321): the same reminders on the Mac and the phone.
//!
//! Stage S1 is `store.kv`; stage S3 the app's own files ([`files`]: whole
//! files under the same rule, their bodies apart in the hub's object
//! store), and stage S4 its `store.sql` by row ([`sql`]). The parts:
//!
//! - [`vv`]: version vectors -- one counter per device -- which say whether
//!   two writes are one after the other or were made apart. Never a wall
//!   clock: a phone whose clock is an hour out must not win or lose a write
//!   for that.
//! - [`replica`]: one app's data on one device -- what the app wrote here,
//!   what came from the other devices, and the conflicts the person has not
//!   answered yet -- with the merge rule and the four resolutions (keep this
//!   device's, keep the other's, keep both, merge).
//! - [`seal`]: what leaves the device. The account's data key (a
//!   crates/orgkeys keyring, made by the first device) derives one key per
//!   app; every entry's name is an HMAC and its value is sealed, so the hub
//!   learns neither the app nor the key names nor the values.
//! - `hub` and `device` (feature `agent`): the device's side of the hub's
//!   `/account/sync` routes (cloud/worker/src/account-sync.js) and its files
//!   on disk -- its key pair, the data key it holds, the recovery code to
//!   show once -- and approving a new device or recovering with the code.
//! - `overview` (feature `agent`): what Krate's home and `krate account
//!   sync` show -- this device, the others, who waits for a yes -- kept for
//!   when the hub is out of reach.
//!
//! The hub keeps, per (account, app), every version no other version has
//! replaced (cloud/worker/src/account-sync.js, the same "a newer vector
//! replaces an older one, two made apart are both kept" rule as
//! [`vv::VersionVector::covers`]), so a conflict is never decided on the
//! hub, and nothing is lost there while a person decides.

pub mod files;
pub mod json_merge;
pub mod keys;
pub mod readable;
pub mod replica;
pub mod seal;
pub mod sql;
pub mod toggles;
pub mod vv;

#[cfg(feature = "agent")]
pub mod device;
#[cfg(feature = "agent")]
pub mod hub;
#[cfg(feature = "agent")]
pub mod overview;

pub use replica::{Conflict, Replica, Resolution, ResolveError, Version};
pub use vv::{Order, VersionVector};

/// The SHA-256 of a value, lower-case hex: how the replica remembers what
/// the store holds without keeping a second copy of it.
pub fn value_hash(value: &[u8]) -> String {
    use sha2::Digest;
    krate_orgkeys::hex(&sha2::Sha256::digest(value))
}

/// What a sync bucket is keyed by besides the account: the app's verified
/// publisher (the signing root a signature that held names); for an unsigned
/// app a Krate hub handed over, the hub's tag for the account that published
/// it (`x-krate-store`, `k` and 16 hex); or `unsigned`, for one from a file.
/// The same on every device, and the same line its store is kept by on each
/// (IC-736's storage principal, K-1172), so an app that only claims another's
/// id lands in a different bucket.
///
/// The tag is part of it since IC-1050. Until then every unsigned app was
/// `unsigned`, so an app a stranger published under an id the person already
/// used was sent what theirs kept, though its store beside it was its own.
pub fn publisher_label(verified_root: Option<&str>, hub_tag: Option<&str>) -> String {
    match (verified_root.map(str::trim), hub_tag) {
        (Some(root), _) if !root.is_empty() => root.to_ascii_lowercase(),
        // A signing root is hex, so no root can spell this.
        (_, Some(tag)) if is_hub_tag(tag) => format!("hub {tag}"),
        _ => "unsigned".to_string(),
    }
}

/// `k` and sixteen lower-case hex: what a hub calls a publishing account
/// (crates/runtime `storage_key::is_hub_owner_tag`).
fn is_hub_tag(tag: &str) -> bool {
    tag.strip_prefix('k').is_some_and(vv::valid_device_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_only_claims_an_id_is_another_publishers() {
        let (ada, bob) = ("k0123456789abcdef", "kfedcba9876543210");
        assert_eq!(publisher_label(Some(" AB12 "), None), "ab12");
        assert_eq!(publisher_label(Some("AB12"), Some(ada)), "ab12", "signed");
        assert_eq!(publisher_label(None, None), "unsigned", "from a file");
        assert_eq!(publisher_label(Some(" "), None), "unsigned");
        let ids: std::collections::BTreeSet<String> = [
            publisher_label(None, Some(ada)),
            publisher_label(None, Some(bob)),
            publisher_label(None, None),
            publisher_label(Some("ab12"), None),
        ]
        .into();
        assert_eq!(ids.len(), 4, "four publishers of one id: {ids:?}");
        // Not a hub's tag: it names nobody.
        for odd in ["", "k", "k0123456789ABCDEF", "x0123456789abcdef", "k0123"] {
            assert_eq!(publisher_label(None, Some(odd)), "unsigned", "{odd:?}");
        }
    }
}
