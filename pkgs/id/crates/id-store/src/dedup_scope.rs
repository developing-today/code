//! Blob deduplication scopes (#21506, IDEA-0560, first slice).
//!
//! Deduplication answers "is this content already stored?", and in a
//! shared bucket that answer is an oracle: if tenant B's upload of a file
//! is deduplicated against tenant A's, B has learned that someone holds
//! that exact file (a confirmation-of-a-file attack), and with convergent
//! encryption B can brute-force low-entropy files offline. So the
//! physical deduplication key depends on the scope the content is stored
//! in, and the index only ever answers inside one scope:
//!
//! - [`DedupScope::Local`]: a single-user store deduplicates everything
//!   by content. A shared bucket refuses this scope.
//! - [`DedupScope::Tenant`]: in a shared bucket, content deduplicates
//!   only against the same tenant's uploads in the same jurisdiction. The
//!   key is a BLAKE3 keyed hash under a host-held secret for that
//!   `(tenant, jurisdiction)` pair, so it is unrelated across tenants and
//!   jurisdictions and cannot be computed by anyone without the secret.
//!   A pair with no secret is refused, never downgraded to a weaker key.
//! - [`DedupScope::Public`]: content its uploader explicitly marks as
//!   public deduplicates against every other public upload. Public keys
//!   live in their own namespace, so a public upload never reveals
//!   whether the same content sits in a local or tenant scope.
//!
//! [`DedupIndex`] admits content under a scope and says whether the
//! physical object is new or already present in that scope. Whether the
//! same content exists in any other scope never changes the answer.
//!
//! The second leg (slice 2) is the way back out: [`DedupIndex::release`]
//! drops one reference inside exactly one scope — a scope can never
//! release another scope's object, because the release is addressed by
//! the scope's own key — and [`deletion_eligibility`] plans whether a
//! fully released object may proceed to physical deletion. Eligibility
//! is a plan, never an action: it requires the scope's reference count
//! to be zero *and* the [`GenerationAuthority`] to report physical
//! deletion enabled (both the atomic fence and key non-reuse proven)
//! with the content's current generation still live. The authority's
//! own fence step re-checks references, intents and leases atomically
//! when a delete is actually fenced, so a lease taken after planning
//! still blocks deletion. This slice deletes nothing; an adapter that
//! performs the physical compare-and-delete against shared storage is
//! a later slice.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt;

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;

use crate::reference_generation::{CanonicalId, GenerationAuthority};

const LOCAL_CONTEXT: &str = "id/blob-dedup/local/v1";
const PUBLIC_CONTEXT: &str = "id/blob-dedup/public/v1";
const TENANT_DOMAIN: &[u8] = b"id/blob-dedup/tenant/v1\0";

/// Where content deduplicates.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DedupScope {
    /// Everything in a single-user store.
    Local,
    /// One tenant's uploads in one jurisdiction of a shared bucket.
    Tenant {
        /// The owning tenant.
        tenant: TenantId,
        /// The jurisdiction the content is stored under.
        jurisdiction: Jurisdiction,
    },
    /// Content its uploader explicitly marked public.
    Public,
}

/// What kind of store the index serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StoreKind {
    /// One user's own store.
    LocalSingleUser,
    /// A bucket shared by many tenants.
    SharedBucket,
}

/// A host-held secret for one `(tenant, jurisdiction)` pair.
///
/// Its bytes are never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct ScopeSecret([u8; 32]);

impl ScopeSecret {
    /// Wraps secret bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for ScopeSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScopeSecret(..)")
    }
}

/// Where tenant scope secrets come from.
pub trait ScopeSecrets {
    /// The secret for `tenant` in `jurisdiction`, if the host holds one.
    fn secret(&self, tenant: &TenantId, jurisdiction: &Jurisdiction) -> Option<ScopeSecret>;
}

/// An in-memory secret table, for tests and single-process hosts.
#[derive(Debug, Clone, Default)]
pub struct SecretTable(BTreeMap<TenantId, BTreeMap<Jurisdiction, ScopeSecret>>);

impl SecretTable {
    /// Sets the secret for `tenant` in `jurisdiction`.
    pub fn insert(&mut self, tenant: TenantId, jurisdiction: Jurisdiction, secret: ScopeSecret) {
        self.0
            .entry(tenant)
            .or_default()
            .insert(jurisdiction, secret);
    }

    /// Number of `(tenant, jurisdiction)` scope secrets stored in the table.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.values().map(BTreeMap::len).sum()
    }

    /// Whether the table holds no scope secrets.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether a secret is stored for `tenant` in `jurisdiction`.
    #[must_use]
    pub fn contains(&self, tenant: &TenantId, jurisdiction: &Jurisdiction) -> bool {
        self.0
            .get(tenant)
            .is_some_and(|by_jurisdiction| by_jurisdiction.contains_key(jurisdiction))
    }
}

impl ScopeSecrets for SecretTable {
    fn secret(&self, tenant: &TenantId, jurisdiction: &Jurisdiction) -> Option<ScopeSecret> {
        self.0
            .get(tenant)
            .and_then(|by_jurisdiction| by_jurisdiction.get(jurisdiction))
            .cloned()
    }
}

/// The physical deduplication key of content in one scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DedupKey(pub [u8; 32]);

/// Why content could not be admitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DedupError {
    /// A shared bucket was asked to deduplicate by content alone.
    LocalScopeInSharedBucket,
    /// The tenant scope names an empty jurisdiction.
    EmptyJurisdiction,
    /// The host holds no secret for this tenant and jurisdiction.
    MissingScopeSecret,
    /// A release named content this scope does not hold. Another
    /// scope holding the same content does not change this: releases
    /// are addressed by the scope's own key.
    UnknownObject,
}

impl DedupError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::LocalScopeInSharedBucket => "local_scope_in_shared_bucket",
            Self::EmptyJurisdiction => "empty_jurisdiction",
            Self::MissingScopeSecret => "missing_scope_secret",
            Self::UnknownObject => "unknown_object",
        }
    }
}

impl fmt::Display for DedupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalScopeInSharedBucket => {
                f.write_str("a shared bucket cannot deduplicate by content alone")
            }
            Self::EmptyJurisdiction => f.write_str("a tenant scope needs a jurisdiction"),
            Self::MissingScopeSecret => {
                f.write_str("no deduplication secret is held for this tenant and jurisdiction")
            }
            Self::UnknownObject => {
                f.write_str("this scope does not hold the content being released")
            }
        }
    }
}

impl std::error::Error for DedupError {}

/// The deduplication key of content `content` (its BLAKE3 content
/// digest) in `scope`.
///
/// # Errors
///
/// [`DedupError::EmptyJurisdiction`] or [`DedupError::MissingScopeSecret`]
/// for a tenant scope that cannot be keyed.
pub fn dedup_key(
    scope: &DedupScope,
    content: &[u8; 32],
    secrets: &dyn ScopeSecrets,
) -> Result<DedupKey, DedupError> {
    match scope {
        DedupScope::Local => Ok(DedupKey(blake3::derive_key(LOCAL_CONTEXT, content))),
        DedupScope::Public => Ok(DedupKey(blake3::derive_key(PUBLIC_CONTEXT, content))),
        DedupScope::Tenant {
            tenant,
            jurisdiction,
        } => {
            if jurisdiction.0.is_empty() {
                return Err(DedupError::EmptyJurisdiction);
            }
            let secret = secrets
                .secret(tenant, jurisdiction)
                .ok_or(DedupError::MissingScopeSecret)?;
            let mut hasher = blake3::Hasher::new_keyed(&secret.0);
            hasher.update(TENANT_DOMAIN);
            for part in [tenant.as_str().as_bytes(), jurisdiction.0.as_bytes()] {
                hasher.update(&(part.len() as u64).to_be_bytes());
                hasher.update(part);
            }
            hasher.update(content);
            Ok(DedupKey(*hasher.finalize().as_bytes()))
        }
    }
}

/// What admitting content did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admitted {
    /// The scope had no copy; a new physical object is stored under the key.
    Stored(DedupKey),
    /// The scope already had a copy; only a reference was added.
    Deduplicated(DedupKey),
}

impl Admitted {
    /// The physical key, whichever way it went.
    #[must_use]
    pub const fn key(&self) -> DedupKey {
        match self {
            Self::Stored(key) | Self::Deduplicated(key) => *key,
        }
    }

    /// Whether admitting the content created a new physical object.
    #[must_use]
    pub const fn is_stored(&self) -> bool {
        matches!(self, Self::Stored(_))
    }

    /// Whether admitting the content deduplicated against an existing object.
    #[must_use]
    pub const fn is_deduplicated(&self) -> bool {
        matches!(self, Self::Deduplicated(_))
    }
}

/// Physical objects by deduplication key, with a reference count each.
#[derive(Debug, Clone)]
pub struct DedupIndex {
    kind: StoreKind,
    objects: HashMap<DedupKey, u64>,
}

impl DedupIndex {
    /// An empty index for a store of `kind`.
    #[must_use]
    pub fn new(kind: StoreKind) -> Self {
        Self {
            kind,
            objects: HashMap::new(),
        }
    }

    /// Admits `content` under `scope`, adding one reference.
    ///
    /// # Errors
    ///
    /// [`DedupError::LocalScopeInSharedBucket`] for [`DedupScope::Local`]
    /// in a shared bucket, and the errors of [`dedup_key`].
    pub fn admit(
        &mut self,
        scope: &DedupScope,
        content: &[u8; 32],
        secrets: &dyn ScopeSecrets,
    ) -> Result<Admitted, DedupError> {
        if self.kind == StoreKind::SharedBucket && *scope == DedupScope::Local {
            return Err(DedupError::LocalScopeInSharedBucket);
        }
        let key = dedup_key(scope, content, secrets)?;
        let references = self.objects.entry(key).or_insert(0);
        *references = references.saturating_add(1);
        Ok(if *references == 1 {
            Admitted::Stored(key)
        } else {
            Admitted::Deduplicated(key)
        })
    }

    /// References held on the object under `key` (zero when absent).
    #[must_use]
    pub fn references(&self, key: &DedupKey) -> u64 {
        self.objects.get(key).copied().unwrap_or(0)
    }

    /// Which store kind this index serves.
    #[must_use]
    pub const fn kind(&self) -> StoreKind {
        self.kind
    }

    /// How many physical objects the index holds.
    #[must_use]
    pub fn objects(&self) -> usize {
        self.objects.len()
    }

    /// Whether the index holds no physical objects.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Whether the index currently holds a physical object under `key`.
    #[must_use]
    pub fn contains(&self, key: &DedupKey) -> bool {
        self.objects.contains_key(key)
    }

    /// Sum of reference counts across all physical objects in the index
    /// (saturating at `u64::MAX`).
    #[must_use]
    pub fn total_references(&self) -> u64 {
        self.objects
            .values()
            .copied()
            .fold(0u64, u64::saturating_add)
    }

    /// Release one reference to `content` held under `scope`.
    ///
    /// The release is addressed by the scope's own deduplication key,
    /// so it can only ever drop a reference this scope holds: releasing
    /// content that only another scope holds is
    /// [`DedupError::UnknownObject`], never a release of the other
    /// scope's copy. When the last reference goes, the physical object
    /// leaves the index and the caller learns its key, which is the
    /// input [`deletion_eligibility`] plans against.
    ///
    /// # Errors
    ///
    /// [`DedupError::LocalScopeInSharedBucket`] for [`DedupScope::Local`]
    /// in a shared bucket, the errors of [`dedup_key`], and
    /// [`DedupError::UnknownObject`] when this scope holds no reference
    /// to the content.
    pub fn release(
        &mut self,
        scope: &DedupScope,
        content: &[u8; 32],
        secrets: &dyn ScopeSecrets,
    ) -> Result<Released, DedupError> {
        if self.kind == StoreKind::SharedBucket && *scope == DedupScope::Local {
            return Err(DedupError::LocalScopeInSharedBucket);
        }
        let key = dedup_key(scope, content, secrets)?;
        match self.objects.entry(key) {
            Entry::Vacant(_) => Err(DedupError::UnknownObject),
            Entry::Occupied(mut entry) => {
                let references = entry.get_mut();
                *references = references.saturating_sub(1);
                if *references > 0 {
                    Ok(Released::StillReferenced {
                        remaining: *references,
                    })
                } else {
                    entry.remove();
                    Ok(Released::LastReference { key })
                }
            }
        }
    }
}

/// What releasing one reference did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Released {
    /// References remain; the physical object stays.
    StillReferenced {
        /// References left on the object.
        remaining: u64,
    },
    /// The last reference went; the physical object under `key` has
    /// left the index and is a candidate for deletion planning.
    LastReference {
        /// The physical key that was released.
        key: DedupKey,
    },
}

impl Released {
    /// Whether this release dropped the final reference to the object.
    #[must_use]
    pub const fn is_last_reference(&self) -> bool {
        matches!(self, Self::LastReference { .. })
    }

    /// Number of references remaining after this release (`0` when the
    /// last reference was dropped).
    #[must_use]
    pub const fn remaining(&self) -> u64 {
        match self {
            Self::StillReferenced { remaining } => *remaining,
            Self::LastReference { .. } => 0,
        }
    }
}

/// Why a fully released object may not proceed to physical deletion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletionBlock {
    /// The scope still holds references to the object.
    StillReferenced,
    /// The generation authority has not proven the atomic fence and
    /// key non-reuse, so physical deletion is disabled.
    DeletionDisabled,
    /// The content is unknown to the generation authority, or its
    /// current generation is no longer live (already fenced or
    /// deleted), so there is no live key for a delete to address.
    NotLive,
}

impl DeletionBlock {
    /// A stable block class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::StillReferenced => "still_referenced",
            Self::DeletionDisabled => "deletion_disabled",
            Self::NotLive => "not_live",
        }
    }
}

/// Whether a deduplicated object may proceed to physical deletion:
/// the plan [`deletion_eligibility`] produces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletionEligibility {
    /// No block: the delete may be fenced against the authority.
    Eligible,
    /// Deletion is blocked, for the stated reason.
    Blocked(DeletionBlock),
}

impl DeletionEligibility {
    /// Whether the plan found no block.
    #[must_use]
    pub const fn is_eligible(&self) -> bool {
        matches!(self, Self::Eligible)
    }

    /// Whether the plan is blocked from physical deletion.
    #[must_use]
    pub const fn is_blocked(&self) -> bool {
        matches!(self, Self::Blocked(_))
    }

    /// The blocking reason, if deletion is blocked.
    #[must_use]
    pub const fn block(&self) -> Option<DeletionBlock> {
        match self {
            Self::Eligible => None,
            Self::Blocked(reason) => Some(*reason),
        }
    }
}

/// Plan whether the object under `key` may proceed to physical
/// deletion, against the [`GenerationAuthority`] record for
/// `canonical`.
///
/// The plan is fail-closed and checks, in order: the scope must hold
/// no references to the object; the authority must report physical
/// deletion enabled (both the atomic fence and key non-reuse proven
/// by the storage wiring); and the content's current generation must
/// still be live, so a delete has a live key to address. Eligibility
/// deletes nothing and fences nothing — the authority's
/// `fence_tombstone` step re-checks references, open intents and
/// valid leases (waiting-pool and upload-intent leases included)
/// atomically when a delete is actually fenced, so a lease taken
/// after this plan still blocks the delete.
#[must_use]
pub fn deletion_eligibility(
    index: &DedupIndex,
    key: &DedupKey,
    authority: &GenerationAuthority,
    canonical: &CanonicalId,
) -> DeletionEligibility {
    if index.references(key) > 0 {
        return DeletionEligibility::Blocked(DeletionBlock::StillReferenced);
    }
    if !authority.deletion_enabled() {
        return DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled);
    }
    if !authority.is_retrievable(canonical) {
        return DeletionEligibility::Blocked(DeletionBlock::NotLive);
    }
    DeletionEligibility::Eligible
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn tenant(c: char) -> TenantId {
        TenantId::parse(&c.to_string().repeat(32)).unwrap()
    }

    fn eu() -> Jurisdiction {
        Jurisdiction("eu".into())
    }

    fn scoped(t: char) -> DedupScope {
        DedupScope::Tenant {
            tenant: tenant(t),
            jurisdiction: eu(),
        }
    }

    fn secrets() -> SecretTable {
        let mut table = SecretTable::default();
        table.insert(tenant('a'), eu(), ScopeSecret::new([7; 32]));
        table.insert(tenant('b'), eu(), ScopeSecret::new([9; 32]));
        table
    }

    fn content(text: &str) -> [u8; 32] {
        *blake3::hash(text.as_bytes()).as_bytes()
    }

    fn canonical(digest: [u8; 32]) -> CanonicalId {
        CanonicalId {
            content_id: digest,
            payload_id: [3; 32],
        }
    }

    fn proven_authority(digest: [u8; 32]) -> GenerationAuthority {
        let mut authority = GenerationAuthority::new();
        authority.register(canonical(digest)).unwrap();
        authority.attest_fence_proven();
        authority.attest_non_reuse_proven();
        authority
    }

    #[test]
    fn release_counts_down_and_the_last_reference_frees_the_key() {
        let keys = secrets();
        let file = content("release me");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index.admit(&scoped('a'), &file, &keys).unwrap();
        index.admit(&scoped('a'), &file, &keys).unwrap();
        assert_eq!(
            index.release(&scoped('a'), &file, &keys).unwrap(),
            Released::StillReferenced { remaining: 1 }
        );
        assert_eq!(
            index.release(&scoped('a'), &file, &keys).unwrap(),
            Released::LastReference {
                key: admitted.key()
            }
        );
        assert_eq!(index.objects(), 0);
        assert_eq!(index.references(&admitted.key()), 0);
        // A further release has nothing to release.
        assert_eq!(
            index
                .release(&scoped('a'), &file, &keys)
                .unwrap_err()
                .class(),
            "unknown_object"
        );
    }

    #[test]
    fn a_scope_cannot_release_another_scopes_object() {
        let keys = secrets();
        let file = content("tenant a only");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index.admit(&scoped('a'), &file, &keys).unwrap();
        // Tenant b and the public scope hold no copy: their releases
        // refuse and tenant a's reference is untouched.
        for scope in [scoped('b'), DedupScope::Public] {
            assert_eq!(
                index.release(&scope, &file, &keys).unwrap_err().class(),
                "unknown_object"
            );
        }
        assert_eq!(index.references(&admitted.key()), 1);
    }

    #[test]
    fn eligibility_is_blocked_while_referenced() {
        let keys = secrets();
        let file = content("still held");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index.admit(&scoped('a'), &file, &keys).unwrap();
        let authority = proven_authority(file);
        assert_eq!(
            deletion_eligibility(&index, &admitted.key(), &authority, &canonical(file)),
            DeletionEligibility::Blocked(DeletionBlock::StillReferenced)
        );
    }

    #[test]
    fn eligibility_requires_proven_deletion_and_a_live_generation() {
        let keys = secrets();
        let file = content("free and clear");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index.admit(&scoped('a'), &file, &keys).unwrap();
        index.release(&scoped('a'), &file, &keys).unwrap();

        // Nothing proven: deletion disabled.
        let mut unproven = GenerationAuthority::new();
        unproven.register(canonical(file)).unwrap();
        assert_eq!(
            deletion_eligibility(&index, &admitted.key(), &unproven, &canonical(file)),
            DeletionEligibility::Blocked(DeletionBlock::DeletionDisabled)
        );

        // Proven, but the content is unknown to the authority.
        let empty = proven_authority(content("someone else"));
        assert_eq!(
            deletion_eligibility(&index, &admitted.key(), &empty, &canonical(file)),
            DeletionEligibility::Blocked(DeletionBlock::NotLive)
        );

        // Proven and live: eligible.
        let authority = proven_authority(file);
        assert_eq!(
            deletion_eligibility(&index, &admitted.key(), &authority, &canonical(file)),
            DeletionEligibility::Eligible
        );
    }

    #[test]
    fn a_lease_taken_after_planning_still_blocks_the_fence() {
        let keys = secrets();
        let file = content("leased at fence time");
        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        let admitted = index.admit(&scoped('a'), &file, &keys).unwrap();
        index.release(&scoped('a'), &file, &keys).unwrap();
        let mut authority = proven_authority(file);
        assert!(
            deletion_eligibility(&index, &admitted.key(), &authority, &canonical(file))
                .is_eligible()
        );
        // The plan is not the gate: an upload-intent lease acquired
        // afterwards makes the authority's own fence step refuse.
        authority
            .acquire_lease(&canonical(file), [5; 32], 100)
            .unwrap();
        assert!(authority.fence_tombstone(&canonical(file), 50).is_err());
        // Once the lease expires, the fence succeeds.
        assert!(authority.fence_tombstone(&canonical(file), 100).is_ok());
    }

    #[test]
    fn secret_table_handles_multiple_jurisdictions_and_missing_entries() {
        let mut table = SecretTable::default();
        let us = Jurisdiction("us".into());
        table.insert(tenant('a'), eu(), ScopeSecret::new([1; 32]));
        table.insert(tenant('a'), us.clone(), ScopeSecret::new([2; 32]));
        assert_eq!(
            table.secret(&tenant('a'), &eu()),
            Some(ScopeSecret::new([1; 32]))
        );
        assert_eq!(
            table.secret(&tenant('a'), &us),
            Some(ScopeSecret::new([2; 32]))
        );
        assert_eq!(table.secret(&tenant('b'), &eu()), None);
        assert_eq!(table.secret(&tenant('a'), &Jurisdiction("jp".into())), None);
    }

    #[test]
    fn observability_helpers_track_secret_table_index_and_outcomes() {
        let mut table = SecretTable::default();
        assert!(table.is_empty());
        assert_eq!(table.len(), 0);
        assert!(!table.contains(&tenant('a'), &eu()));

        table.insert(tenant('a'), eu(), ScopeSecret::new([1; 32]));
        table.insert(tenant('b'), eu(), ScopeSecret::new([2; 32]));
        assert!(!table.is_empty());
        assert_eq!(table.len(), 2);
        assert!(table.contains(&tenant('a'), &eu()));

        let mut index = DedupIndex::new(StoreKind::SharedBucket);
        assert_eq!(index.kind(), StoreKind::SharedBucket);
        assert!(index.is_empty());
        assert_eq!(index.total_references(), 0);

        let file = content("observability-blob");
        let first = index.admit(&scoped('a'), &file, &table).unwrap();
        assert!(first.is_stored());
        assert!(!first.is_deduplicated());
        assert!(!index.is_empty());
        assert!(index.contains(&first.key()));
        assert_eq!(index.total_references(), 1);

        let second = index.admit(&scoped('a'), &file, &table).unwrap();
        assert!(!second.is_stored());
        assert!(second.is_deduplicated());
        assert_eq!(index.total_references(), 2);

        let authority = proven_authority(file);
        let blocked = deletion_eligibility(&index, &first.key(), &authority, &canonical(file));
        assert!(blocked.is_blocked());
        assert_eq!(blocked.block(), Some(DeletionBlock::StillReferenced));

        let still = index.release(&scoped('a'), &file, &table).unwrap();
        assert!(!still.is_last_reference());
        assert_eq!(still.remaining(), 1);
        assert_eq!(index.total_references(), 1);

        let last = index.release(&scoped('a'), &file, &table).unwrap();
        assert!(last.is_last_reference());
        assert_eq!(last.remaining(), 0);
        assert!(index.is_empty());
        assert!(!index.contains(&first.key()));
        assert_eq!(index.total_references(), 0);

        let eligible = deletion_eligibility(&index, &first.key(), &authority, &canonical(file));
        assert!(eligible.is_eligible());
        assert!(!eligible.is_blocked());
        assert_eq!(eligible.block(), None);
    }
}
