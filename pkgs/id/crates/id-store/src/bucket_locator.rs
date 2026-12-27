//! Canonical content ID vs. encrypted object locator for shared
//! buckets (slice C9136-01, issue #10155; design part C §"#9136
//! shared bucket (S2.10–S2.13, S2.18)").
//!
//! A shared bucket holds many tenants' encrypted objects in one
//! physical store. Two identifiers must never be conflated:
//!
//! - the **canonical content ID** — the global CAS identity of the
//!   plaintext content. It is tenant-independent and never changes:
//!   not when the object moves buckets, not when keys rotate, not
//!   when locators are re-derived. Nothing in this module can mint,
//!   rewrite, or version a content ID.
//! - the **object locator** — the physical name the bucket stores the
//!   ciphertext under. A locator is *tenant-opaque*: it is derived
//!   from the content ID under the owning tenant's bucket key, so the
//!   same content in two tenants' namespaces has unrelated locators,
//!   and a locator reveals nothing about the content ID to anyone who
//!   does not hold that tenant's key.
//!
//! The broker rules this module fixes:
//!
//! 1. **Resolution is tenant-scoped.** [`LocatorBook::resolve`] only
//!    answers inside the owning tenant's namespace. A co-tenant that
//!    learns or guesses another tenant's locator bytes gets
//!    [`LocatorError::ForeignLocator`], never a content ID.
//! 2. **Co-tenants see ciphertext only.** A co-tenant may fetch the
//!    stored bytes of a shared object (the bucket is shared), but
//!    what it receives is the ciphertext; without the owning tenant's
//!    key it cannot recover the plaintext, and the fetch never hands
//!    it the owner's locator mapping.
//! 3. **Rotation moves locators, never identities.** Rotating a
//!    tenant's bucket key advances its key epoch and re-derives every
//!    locator; old locators stop resolving. Content IDs are byte-for-
//!    byte what they were before the rotation.
//!
//! The keyed derivation and the encryption here are *models*: a
//! small deterministic mixing function stands in for the production
//! KDF/AEAD so the contract above is testable without a crypto
//! dependency. The production adapter substitutes the bucket's real
//! primitives behind this same interface; the broker checks, the
//! tenant scoping, and the rotation semantics are the deliverable.
//!
//! Rollback (per the issue): disable the shared-bucket adapter and
//! retain per-tenant physical buckets; global IDs are never
//! rewritten, so nothing here needs unwinding.
//!
//! The crate root does not declare this module yet (slice 9110-09
//! wires graph/store exports); `tests/bucket_locator.rs` includes it
//! by path, as with `graph_index`. It depends only on the standard
//! library.

use std::collections::BTreeMap;
use std::fmt;

/// The canonical content ID: the global CAS identity of the
/// plaintext. 32 bytes, tenant-independent, immutable.
pub type ContentId = [u8; 32];

/// A tenant's scope ID inside the shared bucket.
pub type TenantId = u64;

/// A tenant's bucket key. Held only by the owning tenant's broker
/// path; never stored next to the objects it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BucketKey([u8; 32]);

impl BucketKey {
    /// A bucket key from its 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

/// An object locator: the physical, tenant-opaque name of one stored
/// ciphertext object. Meaningful only inside its tenant's namespace
/// and key epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Locator([u8; 32]);

impl Locator {
    /// The locator's raw bytes, for storage keys and diagnostics.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// What a fetch returns. The distinction is the leakage model: an
/// owner gets its plaintext back; a co-tenant gets ciphertext only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// The requester owns the object: decrypted plaintext.
    Plaintext(Vec<u8>),
    /// The requester is a co-tenant: the stored ciphertext bytes,
    /// and nothing else — no plaintext, no locator mapping.
    CiphertextOnly(Vec<u8>),
}

/// Errors the locator broker can refuse with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocatorError {
    /// The tenant has no namespace in this bucket book.
    UnknownTenant(TenantId),
    /// The content is not stored in the tenant's namespace.
    UnknownContent(ContentId),
    /// The locator does not resolve in the tenant's namespace —
    /// including every locator that belongs to another tenant.
    ForeignLocator,
}

impl fmt::Display for LocatorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTenant(tenant) => write!(f, "unknown tenant {tenant}"),
            Self::UnknownContent(content) => {
                write!(f, "unknown content {}", hex_id(content))
            }
            Self::ForeignLocator => {
                write!(f, "locator does not resolve in this tenant's namespace")
            }
        }
    }
}

impl std::error::Error for LocatorError {}

/// Lowercase hex of a content ID, for error messages.
fn hex_id(id: &ContentId) -> String {
    let mut out = String::with_capacity(64);
    for byte in id {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// SplitMix64-style mixing step (model KDF material).
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Read eight bytes of a 32-byte ID as a little-endian word.
fn word(id: &[u8; 32], index: usize) -> u64 {
    let mut bytes = [0_u8; 8];
    bytes.copy_from_slice(&id[index * 8..index * 8 + 8]);
    u64::from_le_bytes(bytes)
}

/// Derive the locator for `content` under `key` at `epoch`: four
/// mixed words over (key, content, epoch). Deterministic for the
/// owner; unrelated across tenants, keys, and epochs.
fn derive_locator(key: &BucketKey, epoch: u64, content: &ContentId) -> Locator {
    let mut out = [0_u8; 32];
    for i in 0..4 {
        let mixed = mix(word(&key.0, i) ^ word(content, i) ^ mix(epoch ^ (i as u64)));
        out[i * 8..i * 8 + 8].copy_from_slice(&mixed.to_le_bytes());
    }
    Locator(out)
}

/// The model cipher: XOR the plaintext with a keystream derived from
/// (key, content). Symmetric; stands in for the production AEAD.
fn apply_keystream(key: &BucketKey, content: &ContentId, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (block_index, chunk) in data.chunks(32).enumerate() {
        let mut stream = [0_u8; 32];
        for i in 0..4 {
            let mixed = mix(
                word(&key.0, i) ^ word(content, i) ^ mix(block_index as u64 ^ (i as u64)),
            );
            stream[i * 8..i * 8 + 8].copy_from_slice(&mixed.to_le_bytes());
        }
        for (j, byte) in chunk.iter().enumerate() {
            out.push(byte ^ stream[j]);
        }
    }
    out
}

/// One tenant's namespace: its current key and epoch, and its stored
/// objects by content ID.
#[derive(Debug, Clone)]
struct TenantBucket {
    /// The tenant's current bucket key.
    key: BucketKey,
    /// Key epoch; advances on every rotation.
    epoch: u64,
    /// Stored ciphertext by canonical content ID.
    objects: BTreeMap<ContentId, Vec<u8>>,
}

/// The locator book: every tenant namespace sharing one bucket, and
/// the broker checks over them.
#[derive(Debug, Clone, Default)]
pub struct LocatorBook {
    /// Tenant namespaces by tenant ID.
    tenants: BTreeMap<TenantId, TenantBucket>,
}

impl LocatorBook {
    /// An empty book.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a tenant namespace with its bucket key. Replaces any
    /// prior namespace for the tenant (fresh bucket, epoch zero).
    pub fn register_tenant(&mut self, tenant: TenantId, key: BucketKey) {
        self.tenants.insert(
            tenant,
            TenantBucket {
                key,
                epoch: 0,
                objects: BTreeMap::new(),
            },
        );
    }

    /// The tenant's current key epoch, if it is registered.
    pub fn key_epoch(&self, tenant: TenantId) -> Option<u64> {
        self.tenants.get(&tenant).map(|bucket| bucket.epoch)
    }

    /// Store `plaintext` for `content` in the tenant's namespace:
    /// encrypt under the tenant key and name the ciphertext by its
    /// derived locator. Returns the locator. The content ID is the
    /// caller's canonical ID and is stored unchanged.
    ///
    /// # Errors
    ///
    /// [`LocatorError::UnknownTenant`] if the tenant is not
    /// registered.
    pub fn put(
        &mut self,
        tenant: TenantId,
        content: ContentId,
        plaintext: &[u8],
    ) -> Result<Locator, LocatorError> {
        let Some(bucket) = self.tenants.get_mut(&tenant) else {
            return Err(LocatorError::UnknownTenant(tenant));
        };
        let ciphertext = apply_keystream(&bucket.key, &content, plaintext);
        let locator = derive_locator(&bucket.key, bucket.epoch, &content);
        bucket.objects.insert(content, ciphertext);
        Ok(locator)
    }

    /// The locator `content` is stored under in the tenant's
    /// namespace at the current epoch.
    ///
    /// # Errors
    ///
    /// [`LocatorError::UnknownTenant`] or
    /// [`LocatorError::UnknownContent`].
    pub fn locator_for(
        &self,
        tenant: TenantId,
        content: &ContentId,
    ) -> Result<Locator, LocatorError> {
        let bucket = self
            .tenants
            .get(&tenant)
            .ok_or(LocatorError::UnknownTenant(tenant))?;
        if !bucket.objects.contains_key(content) {
            return Err(LocatorError::UnknownContent(*content));
        }
        Ok(derive_locator(&bucket.key, bucket.epoch, content))
    }

    /// Broker resolution: map a locator back to its canonical
    /// content ID, **only** inside the owning tenant's namespace. A
    /// locator from any other tenant — or from a past epoch of this
    /// tenant — is [`LocatorError::ForeignLocator`].
    ///
    /// # Errors
    ///
    /// [`LocatorError::UnknownTenant`] or
    /// [`LocatorError::ForeignLocator`].
    pub fn resolve(
        &self,
        tenant: TenantId,
        locator: &Locator,
    ) -> Result<ContentId, LocatorError> {
        let bucket = self
            .tenants
            .get(&tenant)
            .ok_or(LocatorError::UnknownTenant(tenant))?;
        for content in bucket.objects.keys() {
            if derive_locator(&bucket.key, bucket.epoch, content) == *locator {
                return Ok(*content);
            }
        }
        Err(LocatorError::ForeignLocator)
    }

    /// Fetch an object by content ID. The owner receives its
    /// plaintext; a co-tenant receives the stored ciphertext only.
    /// The owner's locator is never disclosed either way — this API
    /// names content, not locators.
    ///
    /// # Errors
    ///
    /// [`LocatorError::UnknownTenant`] if either tenant is
    /// unregistered, or [`LocatorError::UnknownContent`] if the
    /// owner holds no such content.
    pub fn fetch(
        &self,
        requester: TenantId,
        owner: TenantId,
        content: &ContentId,
    ) -> Result<Fetched, LocatorError> {
        if !self.tenants.contains_key(&requester) {
            return Err(LocatorError::UnknownTenant(requester));
        }
        let bucket = self
            .tenants
            .get(&owner)
            .ok_or(LocatorError::UnknownTenant(owner))?;
        let Some(ciphertext) = bucket.objects.get(content) else {
            return Err(LocatorError::UnknownContent(*content));
        };
        if requester == owner {
            Ok(Fetched::Plaintext(apply_keystream(
                &bucket.key,
                content,
                ciphertext,
            )))
        } else {
            Ok(Fetched::CiphertextOnly(ciphertext.clone()))
        }
    }

    /// Rotate a tenant's bucket key: the epoch advances and every
    /// locator is re-derived under the new key; stored ciphertext is
    /// re-encrypted so owner fetches keep working. Canonical content
    /// IDs do not change — they are the map keys before and after.
    /// Returns the new epoch.
    ///
    /// # Errors
    ///
    /// [`LocatorError::UnknownTenant`] if the tenant is not
    /// registered.
    pub fn rotate_key(
        &mut self,
        tenant: TenantId,
        new_key: BucketKey,
    ) -> Result<u64, LocatorError> {
        let Some(bucket) = self.tenants.get_mut(&tenant) else {
            return Err(LocatorError::UnknownTenant(tenant));
        };
        let old_key = bucket.key;
        let contents: Vec<ContentId> = bucket.objects.keys().copied().collect();
        for content in contents {
            if let Some(ciphertext) = bucket.objects.get(&content).cloned() {
                let plaintext = apply_keystream(&old_key, &content, &ciphertext);
                let reciphered = apply_keystream(&new_key, &content, &plaintext);
                bucket.objects.insert(content, reciphered);
            }
        }
        bucket.key = new_key;
        bucket.epoch += 1;
        Ok(bucket.epoch)
    }
}
