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
//! Physical deletion over the reference index (the issue's second leg)
//! is not part of this slice.

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use id_core::graph::attribute::TenantId;
use id_core::residency::Jurisdiction;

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
pub struct SecretTable(BTreeMap<(TenantId, Jurisdiction), ScopeSecret>);

impl SecretTable {
    /// Sets the secret for `tenant` in `jurisdiction`.
    pub fn insert(&mut self, tenant: TenantId, jurisdiction: Jurisdiction, secret: ScopeSecret) {
        self.0.insert((tenant, jurisdiction), secret);
    }
}

impl ScopeSecrets for SecretTable {
    fn secret(&self, tenant: &TenantId, jurisdiction: &Jurisdiction) -> Option<ScopeSecret> {
        self.0.get(&(tenant.clone(), jurisdiction.clone())).cloned()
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
}

impl DedupError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::LocalScopeInSharedBucket => "local_scope_in_shared_bucket",
            Self::EmptyJurisdiction => "empty_jurisdiction",
            Self::MissingScopeSecret => "missing_scope_secret",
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
        *references += 1;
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

    /// How many physical objects the index holds.
    #[must_use]
    pub fn objects(&self) -> usize {
        self.objects.len()
    }
}
