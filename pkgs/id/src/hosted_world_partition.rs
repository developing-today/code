//! Partition-scoped world routing guard core (issue #3898, Phase 2 slice 1).
//!
//! Pure decision functions for partition-scoped world lookup
//! `(jurisdiction, name)` with no cross-partition existence oracle.
//! Fail-closed: a wrong-partition lookup resolves exactly like a
//! nonexistent name, a foreign account is refused while the
//! guest-grant seam is disabled, and a shard naming a different
//! jurisdiction than the world is rejected.
//!
//! ## What is here
//!
//! - [`WorldPartitionKey`]: a validated `(jurisdiction, name)` lookup
//!   key. The jurisdiction rule mirrors [`valid_jurisdiction`] in
//!   `hosted_migration` (`[a-z0-9-]`, at most 63 bytes); the name rule
//!   mirrors [`validate_world_name`] in `id-worlds`
//!   (`crates/id-worlds/src/world_hub.rs`).
//! - [`resolve_world`]: partition lookup over a `jurisdiction/name ->
//!   jurisdiction` catalog. Wrong partition and absent name both yield
//!   [`WorldRefusal::NotFound`], so a same-name world in another
//!   partition is indistinguishable from nonexistent (criterion 1).
//! - [`GuestPolicy::Disabled`] with [`check_guest`]: the explicit
//!   guest-grant seam, shipped disabled until the #3397
//!   guest-membership policy is settled. While disabled every grant
//!   state (absent, expired, revoked) is refused, including for
//!   participant-list and membership-metadata reads (criteria 2, 4).
//! - [`check_shard_partition`]: shard/coordinator creation naming a
//!   different jurisdiction than the world's stored jurisdiction is
//!   rejected (criterion 3).
//!
//! ## What is not here
//!
//! Persisting the world's jurisdiction at creation (`host.rs`
//! `WorldRecord` schema change), wiring these checks into the live
//! admission path (`world_hub.rs`, `actor.rs`), and the
//! TypeScript-to-Rust path supplying the caller's authoritative home
//! jurisdiction from the #3399 directory. Those consume this module;
//! this module decides.
//!
//! [`valid_jurisdiction`]: crate::hosted_migration::MAX_JURISDICTION_LEN
//! [`validate_world_name`]: https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-worlds/src/world_hub.rs

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use thiserror::Error;

/// Longest accepted jurisdiction label; labels are `[a-z0-9-]` and the
/// design's labels (`us`, `eu`, `fedramp`) are far shorter. Mirrors
/// `hosted_migration::MAX_JURISDICTION_LEN`.
pub const MAX_JURISDICTION_LEN: usize = 63;

/// Longest accepted world name in bytes. Mirrors
/// `id-worlds::MAX_WORLD_NAME_BYTES`.
pub const MAX_PARTITION_WORLD_NAME_BYTES: usize = 64;

/// A validated partition-scoped world lookup key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorldPartitionKey {
    jurisdiction: String,
    name: String,
}

impl WorldPartitionKey {
    /// Build a key, rejecting malformed labels. Malformed input is the
    /// caller's own string, so a construction error reveals nothing
    /// about stored state.
    pub fn parse(jurisdiction: &str, name: &str) -> Result<Self, PartitionError> {
        if !valid_partition_jurisdiction(jurisdiction) {
            return Err(PartitionError::InvalidJurisdiction(
                jurisdiction.to_string(),
            ));
        }
        if !valid_partition_world_name(name) {
            return Err(PartitionError::InvalidName(name.to_string()));
        }
        Ok(Self {
            jurisdiction: jurisdiction.to_string(),
            name: name.to_string(),
        })
    }

    /// The partition this key addresses.
    #[must_use]
    pub fn jurisdiction(&self) -> &str {
        &self.jurisdiction
    }

    /// The world name this key addresses.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The logical catalog key. Both components exclude `/`, so the
    /// delimiter cannot alias two different `(jurisdiction, name)` pairs.
    #[must_use]
    pub fn catalog_key(&self) -> String {
        format!("{}/{}", self.jurisdiction, self.name)
    }

    /// Parse a logical `<jurisdiction>/<name>` catalog key produced by
    /// [`Self::catalog_key`], rejecting missing or extra `/` separators and
    /// any invalid label.
    #[must_use]
    pub fn parse_catalog_key(raw: &str) -> Option<Self> {
        let (jurisdiction, name) = raw.split_once('/')?;
        Self::parse(jurisdiction, name).ok()
    }

    /// Whether this key belongs to `jurisdiction`.
    #[must_use]
    pub fn belongs_to(&self, jurisdiction: &str) -> bool {
        self.jurisdiction == jurisdiction
    }

    /// Durable directory for this world under a partition-aware host root.
    ///
    /// The namespace keeps same-name worlds in different jurisdictions
    /// physically separate. Callers must construct this key from a trusted
    /// jurisdiction and the catalog's world identity; a request hint is not
    /// an authority source.
    #[must_use]
    pub fn storage_dir(&self, root: &Path) -> PathBuf {
        root.join("partitions")
            .join(self.jurisdiction())
            .join("worlds")
            .join(self.name())
    }
}

fn valid_partition_jurisdiction(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_JURISDICTION_LEN
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_partition_world_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_PARTITION_WORLD_NAME_BYTES
        && name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Construction-time key errors. These describe the caller's own input,
/// never stored state.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PartitionError {
    /// Jurisdiction label failed `[a-z0-9-]` / length validation.
    #[error("invalid jurisdiction label: {0:?}")]
    InvalidJurisdiction(String),
    /// World name failed `[a-z0-9-_]` / length / dot-segment validation.
    #[error("invalid world name: {0:?}")]
    InvalidName(String),
}

/// Resolution-time refusal. `NotFound` covers both absent names and
/// wrong-partition lookups: the caller cannot tell them apart.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorldRefusal {
    /// Absent world, wrong partition, or disallowed guest lookup.
    #[error("world not found")]
    NotFound,
    /// Shard creation named a jurisdiction invalid or different from the world's.
    #[error("shard jurisdiction does not match the world's jurisdiction")]
    PartitionMismatch,
}

/// Resolve `key` against the stored `jurisdiction/name -> jurisdiction`
/// catalog for a caller whose home jurisdiction is `caller_home`.
///
/// - Absent name → [`WorldRefusal::NotFound`].
/// - Present name in a different partition than `key` → `NotFound`
///   (no existence signal leaks across partitions).
/// - Present name in `key`'s partition but `caller_home` elsewhere →
///   `NotFound` (foreign callers learn nothing).
/// - Otherwise → `Ok(())`.
pub fn resolve_world(
    key: &WorldPartitionKey,
    stored: &BTreeMap<String, String>,
    caller_home: &str,
) -> Result<(), WorldRefusal> {
    match stored.get(&key.catalog_key()) {
        Some(stored_jurisdiction) if stored_jurisdiction == key.jurisdiction() => {}
        _ => return Err(WorldRefusal::NotFound),
    }
    if caller_home == key.jurisdiction() {
        Ok(())
    } else {
        Err(WorldRefusal::NotFound)
    }
}

/// The guest-grant policy. Only `Disabled` exists until the #3397
/// guest-membership policy (open question 1) is settled; enabling the
/// seam is a separate, reversible decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GuestPolicy {
    /// No guest grant is honored. Every grant state is refused.
    #[default]
    Disabled,
}

/// A presented guest grant. Liveness (expiry/revocation) is evaluated
/// by the directory layer and passed in as plain facts, so this core
/// stays clock-free.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestGrant {
    /// Whether the grant is past its expiry.
    pub expired: bool,
    /// Whether the grant was revoked.
    pub revoked: bool,
}

impl GuestGrant {
    /// Whether this grant is neither expired nor revoked.
    ///
    /// Note: while [`GuestPolicy::Disabled`] is in force, [`check_guest`] still
    /// refuses active grants fail-closed.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !self.expired && !self.revoked
    }
}

/// Check a (possibly absent) guest grant against the policy. While
/// [`GuestPolicy::Disabled`] every input — absent, expired, revoked,
/// or valid — is refused with [`WorldRefusal::NotFound`], so the
/// refusal carries no grant-state signal either.
pub fn check_guest(_policy: GuestPolicy, _grant: Option<&GuestGrant>) -> Result<(), WorldRefusal> {
    Err(WorldRefusal::NotFound)
}

/// Reject shard/coordinator creation naming a different jurisdiction
/// than the world's stored jurisdiction. Creation-time input comes
/// from the creator, so a distinct [`WorldRefusal::PartitionMismatch`]
/// is safe here: it rejects the request, it does not answer a lookup.
pub fn check_shard_partition(
    world_jurisdiction: &str,
    shard_jurisdiction: &str,
) -> Result<(), WorldRefusal> {
    if valid_partition_jurisdiction(world_jurisdiction)
        && valid_partition_jurisdiction(shard_jurisdiction)
        && world_jurisdiction == shard_jurisdiction
    {
        Ok(())
    } else {
        Err(WorldRefusal::PartitionMismatch)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn stored_pair(world_jurisdiction: &str) -> BTreeMap<String, String> {
        let key = WorldPartitionKey::parse(world_jurisdiction, "arena").unwrap();
        BTreeMap::from([(key.catalog_key(), world_jurisdiction.to_string())])
    }

    #[test]
    fn same_name_other_partition_is_indistinguishable_from_nonexistent() {
        let stored = stored_pair("eu");
        // "arena" exists, but in "eu" — asking from "us" must look
        // exactly like asking for a name that exists nowhere.
        let wrong_partition = WorldPartitionKey::parse("us", "arena").unwrap();
        let absent = WorldPartitionKey::parse("us", "nowhere").unwrap();
        assert_eq!(
            resolve_world(&wrong_partition, &stored, "us"),
            resolve_world(&absent, &stored, "us"),
        );
        assert_eq!(
            resolve_world(&wrong_partition, &stored, "us"),
            Err(WorldRefusal::NotFound),
        );
    }

    #[test]
    fn home_partition_caller_resolves() {
        let stored = stored_pair("us");
        let key = WorldPartitionKey::parse("us", "arena").unwrap();
        assert_eq!(resolve_world(&key, &stored, "us"), Ok(()));
    }

    #[test]
    fn same_name_worlds_resolve_independently_across_partitions() {
        let us = WorldPartitionKey::parse("us", "arena").unwrap();
        let eu = WorldPartitionKey::parse("eu", "arena").unwrap();
        let stored = BTreeMap::from([
            (us.catalog_key(), "us".to_owned()),
            (eu.catalog_key(), "eu".to_owned()),
        ]);

        // The catalog holds both same-name worlds under their full partition
        // keys, and each home partition resolves only its own world.
        assert_eq!(resolve_world(&us, &stored, "us"), Ok(()));
        assert_eq!(resolve_world(&eu, &stored, "eu"), Ok(()));

        // A name present only in another partition is observationally the
        // same as a name absent from the catalog.
        let other_partition = BTreeMap::from([(eu.catalog_key(), "eu".to_owned())]);
        let missing = WorldPartitionKey::parse("us", "missing").unwrap();
        assert_eq!(
            resolve_world(&us, &other_partition, "us"),
            resolve_world(&missing, &other_partition, "us"),
        );
    }

    #[test]
    fn same_name_world_storage_paths_are_partition_local() {
        let us = WorldPartitionKey::parse("us", "arena").unwrap();
        let eu = WorldPartitionKey::parse("eu", "arena").unwrap();
        let root = Path::new("/srv/id-worlds");

        assert_eq!(
            us.storage_dir(root),
            root.join("partitions/us/worlds/arena"),
        );
        assert_eq!(
            eu.storage_dir(root),
            root.join("partitions/eu/worlds/arena"),
        );
        assert_ne!(us.storage_dir(root), eu.storage_dir(root));
    }

    #[test]
    fn foreign_caller_learns_nothing() {
        let stored = stored_pair("us");
        let key = WorldPartitionKey::parse("us", "arena").unwrap();
        assert_eq!(
            resolve_world(&key, &stored, "eu"),
            Err(WorldRefusal::NotFound),
        );
    }

    #[test]
    fn disabled_guest_policy_refuses_every_grant_state() {
        let expired = GuestGrant {
            expired: true,
            revoked: false,
        };
        let revoked = GuestGrant {
            expired: false,
            revoked: true,
        };
        let valid = GuestGrant {
            expired: false,
            revoked: false,
        };
        for grant in [None, Some(&expired), Some(&revoked), Some(&valid)] {
            assert_eq!(
                check_guest(GuestPolicy::Disabled, grant),
                Err(WorldRefusal::NotFound),
                "disabled policy must refuse grant state {grant:?}",
            );
        }
    }

    #[test]
    fn shard_jurisdiction_mismatch_is_rejected() {
        assert_eq!(
            check_shard_partition("us", "eu"),
            Err(WorldRefusal::PartitionMismatch),
        );
        assert_eq!(check_shard_partition("us", "us"), Ok(()));
    }

    #[test]
    fn shard_partition_rejects_malformed_matching_jurisdictions() {
        let overlong = "a".repeat(MAX_JURISDICTION_LEN + 1);
        for invalid in ["", "US", "../escape", "us/eu", overlong.as_str()] {
            assert_eq!(
                check_shard_partition(invalid, invalid),
                Err(WorldRefusal::PartitionMismatch),
                "malformed jurisdiction {invalid:?} must fail closed even when equal",
            );
        }
    }

    #[test]
    fn malformed_labels_are_rejected_at_parse() {
        assert!(WorldPartitionKey::parse("", "arena").is_err());
        assert!(WorldPartitionKey::parse("US", "arena").is_err());
        assert!(WorldPartitionKey::parse("us", "").is_err());
        assert!(WorldPartitionKey::parse("us", "../escape").is_err());
    }

    /// Oracle: the no-existence-signal invariant — for any two distinct
    /// valid jurisdictions W (stored) and H (caller home), resolving a
    /// stored name from the wrong partition must equal resolving an
    /// absent name, and both must be `NotFound`.
    fn valid_label() -> impl Strategy<Value = String> {
        "[a-z0-9-]{1,12}".prop_map(|s: String| {
            if s.bytes().all(|b| b == b'-') {
                format!("a{s}")
            } else {
                s
            }
        })
    }

    proptest! {
        #[test]
        fn wrong_partition_equals_absent(
            stored_j in valid_label(),
            home_j in valid_label(),
        ) {
            prop_assume!(stored_j != home_j);
            let stored = stored_pair(&stored_j);
            let wrong = WorldPartitionKey::parse(&home_j, "arena").unwrap();
            let absent = WorldPartitionKey::parse(&home_j, "ghost").unwrap();
            prop_assert_eq!(
                resolve_world(&wrong, &stored, &home_j),
                resolve_world(&absent, &stored, &home_j),
            );
            prop_assert_eq!(
                resolve_world(&wrong, &stored, &home_j),
                Err(WorldRefusal::NotFound),
            );
        }
    }

    #[test]
    fn catalog_key_roundtrips_and_rejects_malformed_shapes() {
        let key = WorldPartitionKey::parse("eu", "arena_1").unwrap();
        assert!(key.belongs_to("eu"));
        assert!(!key.belongs_to("us"));
        assert_eq!(
            WorldPartitionKey::parse_catalog_key(&key.catalog_key()),
            Some(key)
        );

        for invalid in [
            "",
            "eu",
            "/arena",
            "eu/",
            "eu/arena/extra",
            "EU/arena",
            "eu/../escape",
        ] {
            assert_eq!(
                WorldPartitionKey::parse_catalog_key(invalid),
                None,
                "invalid catalog key {invalid:?} must not parse"
            );
        }
    }

    #[test]
    fn guest_grant_is_active_reflects_expiry_and_revocation() {
        assert!(
            GuestGrant {
                expired: false,
                revoked: false,
            }
            .is_active()
        );
        assert!(
            !GuestGrant {
                expired: true,
                revoked: false,
            }
            .is_active()
        );
        assert!(
            !GuestGrant {
                expired: false,
                revoked: true,
            }
            .is_active()
        );
    }
}
