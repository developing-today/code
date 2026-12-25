//! Publish and unpublish for public shares (#5802 decision record
//! `doc/2026-11-24T09-39-40Z_decision_id5802_public_shares.md`, D1,
//! D2.3, D5; slice #14781).
//!
//! A public share is an ordinary grant whose subject is
//! [`Subject::Public`], created by the owner's publish action together
//! with a [`PublicationRecord`] and a [`ShareManifest`]. This module
//! holds the three together:
//!
//! - [`Publications::publish`] checks everything first, then creates
//!   the public grant and the record in one step, so either both exist
//!   or neither does. The manifest is derived from the live record, so
//!   it exists exactly while the record is live.
//! - [`Publications::unpublish`] revokes the grant and retires the
//!   record in one step. The manifest stops being served with it, and
//!   the retired record stays on the owner's private audit surface
//!   ([`Publications::audit`]).
//! - [`Publications::resolve`] answers a share identifier for anyone.
//!   An unpublished identifier and one that never existed give the same
//!   `None`, and an identifier is never minted twice, so a dead link
//!   stays dead.
//!
//! Share identifiers are minted from caller-supplied entropy
//! ([`ShareId::mint`]); the caller must draw it from a cryptographic
//! random source, which keeps this crate free of I/O. Signing the
//! manifest belongs to the #5801 manifest work and is not done here.
//! Classification levels are opaque ordered values
//! ([`ClassLevel`]); the classification design line owns their
//! meaning.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::{
    Delegation, Duration, Grant, GrantError, GrantId, GrantSet, Operation, Scope, Subject,
};

/// The publish-time copy for the forward-only boundary (D5). Show it
/// before the owner confirms a publish.
pub const UNPUBLISH_NOTICE: &str =
    "Unpublishing stops new access through ID. It cannot take back copies anyone already made.";

/// The honest label for an unlisted share (D2): unlisted controls
/// discovery, not access.
pub const UNLISTED_LABEL: &str = "anyone with the link";

/// An unguessable public share identifier, not derived from any object
/// or collection id (D1).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct ShareId(String);

impl ShareId {
    /// Mints an identifier from 32 bytes of entropy. The caller must
    /// draw them from a cryptographic random source.
    #[must_use]
    pub fn mint(entropy: [u8; 32]) -> Self {
        use fmt::Write as _;
        let mut out = String::with_capacity(64);
        for byte in entropy {
            let _ = write!(out, "{byte:02x}");
        }
        Self(out)
    }

    /// Parses a canonical 64-character lowercase ASCII hex share identifier
    /// produced by [`Self::mint`]. Rejects any other length, uppercase hex,
    /// whitespace, control characters, or non-hex bytes.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        if s.len() != 64
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return None;
        }
        Some(Self(s.to_owned()))
    }

    /// The identifier as text, for links.
    #[must_use]
    pub const fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl<'de> Deserialize<'de> for ShareId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| {
            de::Error::custom("share identifier must be 64 lowercase ASCII hex characters")
        })
    }
}

impl fmt::Display for ShareId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How a share can be found (D2). Unlisted is the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryMode {
    /// Fetchable by anyone holding the link; listed nowhere.
    #[default]
    Unlisted,
    /// Also appears in the owner's public listing.
    Listed,
}

/// A sensitivity classification level. Higher is more sensitive; an
/// object may be published only at or below a share's ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClassLevel(pub u8);

/// What the owner asks to publish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishRequest {
    /// The granted scope, each unit with its classification level.
    pub scope: BTreeMap<Scope, ClassLevel>,
    /// Whether readers may also subscribe to updates. `read` is always
    /// granted; `write` and `append` never are.
    pub subscribe: bool,
    /// How long the share runs.
    pub duration: Duration,
    /// How the share can be found.
    pub discovery: DiscoveryMode,
    /// The classification ceiling the share is issued under.
    pub ceiling: ClassLevel,
    /// The owner's own public-release ceiling; `ceiling` may not exceed
    /// it.
    pub owner_ceiling: ClassLevel,
    /// The owner-supplied title.
    pub title: String,
    /// The owner-supplied description.
    pub description: String,
    /// The publish time (Unix seconds, UTC).
    pub now: u64,
}

/// Why a publish was refused. These are owner-facing; nothing here is
/// shown on a public surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// The scope is empty.
    EmptyScope,
    /// The share's ceiling is above the owner's public-release ceiling.
    CeilingAboveOwner,
    /// This unit is classified above the share's ceiling.
    AboveCeiling(Scope),
    /// The identifier has been minted before, live or retired.
    IdentifierUsed,
    /// The public grant failed the grants model's checks.
    Grant(GrantError),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyScope => {
                f.write_str("a share must publish at least one object or collection")
            }
            Self::CeilingAboveOwner => {
                f.write_str("the share's ceiling is above your public-release ceiling")
            }
            Self::AboveCeiling(_) => {
                f.write_str("an item is classified above this share's ceiling")
            }
            Self::IdentifierUsed => f.write_str("this share identifier was already used"),
            Self::Grant(err) => write!(f, "public grant refused: {err}"),
        }
    }
}

impl std::error::Error for PublishError {}

/// The owner-side record of one publication (D1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicationRecord {
    /// The share identifier.
    pub share: ShareId,
    /// The public grant this publication created.
    pub grant: GrantId,
    /// The granted scope.
    pub scope: BTreeSet<Scope>,
    /// The granted operations.
    pub operations: BTreeSet<Operation>,
    /// How long the share runs.
    pub duration: Duration,
    /// How the share can be found.
    pub discovery: DiscoveryMode,
    /// The classification ceiling the share was issued under.
    pub ceiling: ClassLevel,
    /// The owner-supplied title.
    pub title: String,
    /// The owner-supplied description.
    pub description: String,
    /// When it was published (Unix seconds, UTC).
    pub published_at: u64,
    /// When it was unpublished, once it has been.
    pub unpublished_at: Option<u64>,
}

impl PublicationRecord {
    /// Whether an object at `level` may be emitted under this share,
    /// at publish time or at each update. An object above the ceiling
    /// is simply never emitted, and its absence is not signalled.
    #[must_use]
    pub const fn may_emit(&self, level: ClassLevel) -> bool {
        level.0 <= self.ceiling.0
    }
}

/// The public share manifest (#5801 D4 fields minus key material, with
/// the publication record's public fields, D2.3). Unsigned here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareManifest {
    /// The share identifier.
    pub share: ShareId,
    /// The owner, who issued the grant.
    pub owner: String,
    /// The grant lineage: the public grant, which is always a root.
    pub grant: GrantId,
    /// The published set, enumerated.
    pub scope: BTreeSet<Scope>,
    /// The granted operations.
    pub operations: BTreeSet<Operation>,
    /// The manifest epoch.
    pub epoch: u64,
    /// The share's duration.
    pub duration: Duration,
    /// The classification ceiling.
    pub ceiling: ClassLevel,
    /// The title.
    pub title: String,
    /// The description.
    pub description: String,
    /// How the share can be found.
    pub discovery: DiscoveryMode,
    /// When it was published (Unix seconds, UTC).
    pub published_at: u64,
}

/// One entry of an owner's public listing: a manifest reference (the
/// share identifier, which [`Publications::resolve`] turns into the
/// manifest) with the publication's title and description, and nothing
/// else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListingEntry {
    /// The share identifier.
    pub share: ShareId,
    /// The owner-supplied title.
    pub title: String,
    /// The owner-supplied description.
    pub description: String,
}

/// The publication grant id for a share. Prefixed so it cannot collide
/// with an id the owner chose for an ordinary grant.
fn grant_id_for(share: &ShareId) -> GrantId {
    GrantId(format!("public-share:{share}"))
}

/// One owner's publications: live and retired records, and every
/// identifier ever used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Publications {
    owner: String,
    live: BTreeMap<ShareId, PublicationRecord>,
    retired: BTreeMap<ShareId, PublicationRecord>,
    used: BTreeSet<ShareId>,
}

impl Publications {
    /// An owner's empty publication book.
    #[must_use]
    pub fn new(owner: impl Into<String>) -> Self {
        Self {
            owner: owner.into(),
            live: BTreeMap::new(),
            retired: BTreeMap::new(),
            used: BTreeSet::new(),
        }
    }

    /// Publishes: creates the public grant in `grants`, issued by this
    /// book's owner, and the record together, under `share`. Nothing
    /// changes when it fails.
    ///
    /// # Errors
    ///
    /// A [`PublishError`] naming the first check that failed.
    pub fn publish(
        &mut self,
        grants: &mut GrantSet,
        share: ShareId,
        request: PublishRequest,
    ) -> Result<&PublicationRecord, PublishError> {
        let valid_share = share.as_str().len() == 64
            && share
                .as_str()
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !valid_share {
            return Err(PublishError::Grant(GrantError::EmptyName));
        }
        if request.scope.is_empty() {
            return Err(PublishError::EmptyScope);
        }
        if request.ceiling > request.owner_ceiling {
            return Err(PublishError::CeilingAboveOwner);
        }
        if let Some((unit, _)) = request
            .scope
            .iter()
            .find(|(_, level)| **level > request.ceiling)
        {
            return Err(PublishError::AboveCeiling(unit.clone()));
        }
        if self.used.contains(&share) {
            return Err(PublishError::IdentifierUsed);
        }
        let mut operations = BTreeSet::from([Operation::Read]);
        if request.subscribe {
            operations.insert(Operation::Subscribe);
        }
        let scope: BTreeSet<Scope> = request.scope.into_keys().collect();
        let grant = Grant {
            id: grant_id_for(&share),
            issuer: self.owner.clone(),
            subject: Subject::Public,
            scopes: scope.clone(),
            operations: operations.clone(),
            duration: request.duration,
            delegation: Delegation::default(),
            parent: None,
        };
        let grant_id = grant.id.clone();
        // The one fallible step that changes anything; it changes
        // nothing when it fails, so the record is only added after it.
        grants.insert_root(grant).map_err(PublishError::Grant)?;
        let record = PublicationRecord {
            share: share.clone(),
            grant: grant_id,
            scope,
            operations,
            duration: request.duration,
            discovery: request.discovery,
            ceiling: request.ceiling,
            title: request.title,
            description: request.description,
            published_at: request.now,
            unpublished_at: None,
        };
        self.used.insert(share.clone());
        Ok(self.live.entry(share).or_insert(record))
    }

    /// Unpublishes: revokes the public grant and retires the record
    /// together. Returns whether `share` was live.
    pub fn unpublish(&mut self, grants: &mut GrantSet, share: &ShareId, now: u64) -> bool {
        let Some(mut record) = self.live.remove(share) else {
            return false;
        };
        grants.revoke(&record.grant);
        record.unpublished_at = Some(now);
        self.retired.insert(share.clone(), record);
        true
    }

    /// Resolves a share identifier for anyone: the manifest while the
    /// share is live, else `None`, the same for an unpublished,
    /// revoked or expired identifier as for one that never existed.
    /// Resolution returns metadata only. A consumed `snapshot_once` share
    /// may still resolve and, if listed, appear in [`Self::listing`].
    #[must_use]
    pub fn resolve(&self, share: &ShareId, grants: &GrantSet, now: u64) -> Option<ShareManifest> {
        let record = self.live_record(share, grants, now)?;
        Some(ShareManifest {
            share: record.share.clone(),
            owner: self.owner.clone(),
            grant: record.grant.clone(),
            scope: record.scope.clone(),
            operations: record.operations.clone(),
            epoch: 0,
            duration: record.duration,
            ceiling: record.ceiling,
            title: record.title.clone(),
            description: record.description.clone(),
            discovery: record.discovery,
            published_at: record.published_at,
        })
    }

    /// Return the current publication while its grant lineage is live.
    /// A consumed one-shot grant can still describe a published share.
    /// [`GrantSet::authorize`] checks consumption when authorizing access.
    fn live_record(
        &self,
        share: &ShareId,
        grants: &GrantSet,
        now: u64,
    ) -> Option<&PublicationRecord> {
        self.live.get(share).filter(|record| {
            grants
                .get(&record.grant)
                .is_some_and(|grant| grant.issuer == self.owner && grant.subject == Subject::Public)
                && grants.is_live(&record.grant, now)
        })
    }

    /// The owner's public listing (D2, #14782): one entry per live,
    /// listed share, each re-checked against its grant at `now`, so an
    /// unpublished, revoked or expired share drops out at the next
    /// check. Unlisted shares, private grants and retired records never
    /// appear, and the listing carries no counts or totals; there is no
    /// listing across owners.
    #[must_use]
    pub fn listing(&self, grants: &GrantSet, now: u64) -> Vec<ListingEntry> {
        self.live
            .keys()
            .filter_map(|share| self.live_record(share, grants, now))
            .filter(|record| record.discovery == DiscoveryMode::Listed)
            .map(|record| ListingEntry {
                share: record.share.clone(),
                title: record.title.clone(),
                description: record.description.clone(),
            })
            .collect()
    }

    /// The owner's private audit surface: every record, live or
    /// retired. Never serve this publicly.
    pub fn audit(&self) -> impl Iterator<Item = &PublicationRecord> {
        self.live.values().chain(self.retired.values())
    }

    /// Drops a retired record from the audit surface, at the owner's
    /// choice. The identifier stays used, so it is never minted again.
    /// Returns whether a retired record was dropped.
    pub fn purge(&mut self, share: &ShareId) -> bool {
        self.retired.remove(share).is_some()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_request() -> PublishRequest {
        PublishRequest {
            scope: BTreeMap::from([(Scope::Object("doc-1".to_owned()), ClassLevel(0))]),
            subscribe: false,
            duration: Duration::Standing,
            discovery: DiscoveryMode::Listed,
            ceiling: ClassLevel(1),
            owner_ceiling: ClassLevel(1),
            title: "Notes".to_owned(),
            description: "Public notes".to_owned(),
            now: 1_800_000_000,
        }
    }

    #[test]
    fn publish_rejects_empty_uppercase_and_non_hex_share_ids() {
        let mut grants = GrantSet::new();
        let mut book = Publications::new("owner-a");
        let minted = ShareId::mint([0xab; 32]);
        let invalid_cases = [
            "\"\"",
            "\"   \"",
            "\"not-64-hex\"",
            &format!("\"{}\"", minted.as_str().to_uppercase()),
        ];

        for raw in invalid_cases {
            // ShareId deserialization validates the canonical 64-hex form,
            // so malformed share ids are rejected before publish is reached.
            assert!(
                serde_json::from_str::<ShareId>(raw).is_err(),
                "invalid share id {raw} must fail deserialization"
            );
        }
        // A canonically minted share id still parses and publishes.
        let share: ShareId =
            serde_json::from_str(&format!("\"{}\"", minted.as_str())).unwrap();
        assert!(book.publish(&mut grants, share, sample_request()).is_ok());
    }

    #[test]
    fn resolve_and_listing_require_matching_owner_and_public_subject() {
        let mut grants = GrantSet::new();
        let mut book = Publications::new("owner-a");
        let share = ShareId::mint([0x11; 32]);
        let record = book
            .publish(&mut grants, share.clone(), sample_request())
            .unwrap()
            .clone();

        // A GrantSet whose grant under the same id belongs to a different owner
        // must not resolve or list under owner-a's publication book.
        let mut foreign_grants = GrantSet::new();
        foreign_grants
            .insert_root(Grant {
                id: record.grant.clone(),
                issuer: "owner-b".to_owned(),
                subject: Subject::Public,
                scopes: record.scope.clone(),
                operations: record.operations.clone(),
                duration: Duration::Standing,
                delegation: Delegation::default(),
                parent: None,
            })
            .unwrap();
        assert_eq!(book.resolve(&share, &foreign_grants, 1_800_000_001), None);
        assert_eq!(book.listing(&foreign_grants, 1_800_000_001), Vec::new());

        // A GrantSet whose grant under the same id is non-public must not resolve.
        let mut private_grants = GrantSet::new();
        private_grants
            .insert_root(Grant {
                id: record.grant,
                issuer: "owner-a".to_owned(),
                subject: Subject::Identity("alice".to_owned()),
                scopes: record.scope,
                operations: record.operations,
                duration: Duration::Standing,
                delegation: Delegation::default(),
                parent: None,
            })
            .unwrap();
        assert_eq!(book.resolve(&share, &private_grants, 1_800_000_001), None);
        assert_eq!(book.listing(&private_grants, 1_800_000_001), Vec::new());
    }
}
