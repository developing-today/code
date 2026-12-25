//! Authenticated blob AEAD re-encryption, deduplication-tier promotion, and
//! residency-scope migration contracts for `id.blob/v1` (`IDEA-0654`, `IDEA-0450`).
//!
//! This module provides unconditional (`--no-default-features`-safe) cryptographic
//! and policy contracts for migrating stored [`super::blob_object::OpenedBlobObject`]
//! payloads across encryption epochs, deduplication tiers, and residency fences
//! without silent downgrade, cross-tenant COAF convergence, or unauthorized
//! residency relaxation:
//!
//! - **Closed canonical CBOR wire records** ([`BlobMigrationPlan`],
//!   [`ResidencyWaiver`], [`BlobMigrationReceipt`]) encoded via
//!   [`crate::canonical_cbor`] with zero wall-clock timestamps and disjoint
//!   NUL-terminated signing/digest domain tags.
//! - **Strict Ed25519 verification** rejecting all 8 small-order torsion keys,
//!   mixed-order keys, non-canonical scalars `s >= L`, and non-canonical or
//!   non-torsion-free `R` points, plus `#6487` sign-time validation.
//! - **Genuine AEAD re-encryption** using `XChaCha20Poly1305` + `HKDF-SHA256`
//!   with domain-separated subkeys, SIV-style deterministic synthetic 192-bit
//!   nonces, and length-framed AAD binding `(logical_id, media_type, principal,
//!   target_tier, target_encryption, target_residency_scope)`.
//! - **Strict 3x3 deduplication-tier matrix & COAF isolation** guaranteeing
//!   distinct tenants, groups, jurisdictions, and epochs never converge on
//!   identical ciphertexts, `content_id`s, or locators.
//! - **4-way residency partial-order lattice** where widening or incomparable
//!   shifts fail closed unless accompanied by an authorized signed
//!   [`ResidencyWaiver`] bound to the exact plan and blob.
//! - **Verified `id/succeeds` lineage** emitting [`super::blob_object::BlobLineageEdge`]
//!   validated through [`super::blob_object::BlobLineageGraph`].

use std::fmt;

use curve25519_dalek::edwards::CompressedEdwardsY;
use curve25519_dalek::scalar::Scalar;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::canonical_cbor::CborError;
use crate::hex::hex_encode;
use crate::signed_envelope::EnvelopeError;

use super::blob_object::{BlobEncryptionProfile, BlobObjectError};
use super::journal::JournalError;
use super::journal_batch::validate_ed25519_public_key;

mod codec;
mod crypto;
mod exec;
mod key_material;
mod policy;
mod records;

pub use crypto::{
    BlobSealContext, POLY1305_TAG_LEN, ReencryptedPayload, SEALED_BLOB_MAGIC, SEALED_BLOB_VERSION,
    SEALED_CIPHER_XCHACHA20_POLY1305, SEALED_HEADER_LEN, build_aead_aad, derive_aead_subkey,
    derive_coaf_locator, derive_synthetic_xnonce, open_blob_payload, reencrypt_blob_payload,
    seal_blob_payload,
};
pub use exec::{
    BlobMigrationArtifacts, BlobMigrationExecutor, BlobMigrationKeyPair, BlobMigrationOutcome,
    BlobMigrationPayloads, BlobMigrationPolicyContext, execute_blob_migration,
    verify_blob_migration, verify_blob_migration_with_payloads,
};
pub use key_material::{AeadSubkey, BlobKeyMaterial, TenantOpaqueLocator};
pub use policy::{
    ResidencyRelation, ResidencyWaiver, ResidencyWaiverPayload, compare_residency_scope,
    validate_transition_policy,
};
pub use records::{
    BlobMigrationPlan, BlobMigrationPlanPayload, BlobMigrationReceipt, BlobMigrationReceiptPayload,
};

/// Wire schema version for all `id.blob-migration.*` canonical CBOR records.
pub const BLOB_MIGRATION_WIRE_VERSION: u64 = 1;

/// Maximum UTF-8 byte length for bounded migration and waiver reason labels.
pub const MAX_REASON_BYTES: usize = 256;

/// Maximum ASCII byte length for a single jurisdiction label.
pub const MAX_JURISDICTION_BYTES: usize = 64;

/// Ed25519 signing preimage prefix for [`BlobMigrationPlan`].
pub const MIGRATION_PLAN_SIGNING_DOMAIN: &[u8] = b"id.blob-migration.plan.v1\0";

/// Ed25519 signing preimage prefix for [`ResidencyWaiver`].
pub const RESIDENCY_WAIVER_SIGNING_DOMAIN: &[u8] = b"id.blob-migration.waiver.v1\0";

/// Ed25519 signing preimage prefix for [`BlobMigrationReceipt`].
pub const MIGRATION_RECEIPT_SIGNING_DOMAIN: &[u8] = b"id.blob-migration.receipt.v1\0";

/// BLAKE3 digest prefix for [`MigrationPlanId`].
pub const MIGRATION_PLAN_DIGEST_DOMAIN: &[u8] = b"id.blob-migration.plan-digest.v1\0";

/// BLAKE3 digest prefix for [`WaiverId`].
pub const RESIDENCY_WAIVER_DIGEST_DOMAIN: &[u8] = b"id.blob-migration.waiver-digest.v1\0";

/// BLAKE3 digest prefix for [`MigrationReceiptId`].
pub const MIGRATION_RECEIPT_DIGEST_DOMAIN: &[u8] = b"id.blob-migration.receipt-digest.v1\0";

/// BLAKE3 prefix for HKDF-SHA256 salt derivation in blob AEAD sealing.
pub const BLOB_AEAD_HKDF_SALT_DOMAIN: &[u8] = b"id.blob-migration.aead-salt.v1\0";

/// HKDF-SHA256 `info` domain tag for 32-byte `XChaCha20Poly1305` subkey derivation.
pub const BLOB_AEAD_HKDF_KEY_INFO_DOMAIN: &[u8] = b"id.blob-migration.aead-key-info.v1\0";

/// HKDF-SHA256 `info` domain tag for deterministic synthetic 192-bit `XNonce` derivation.
pub const BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN: &[u8] = b"id.blob-migration.aead-nonce-info.v1\0";

/// Prefix for length-framed AEAD Associated Data (AAD).
pub const BLOB_AEAD_AAD_DOMAIN: &[u8] = b"id.blob-migration.aead-aad.v1\0";

/// HKDF-SHA256 domain tag for keyed tenant/group-opaque COAF locator derivation.
pub const BLOB_COAF_LOCATOR_DOMAIN: &[u8] = b"id.blob-migration.coaf-locator.v1\0";

/// Envelope `body.context` prefix used when signing migrated target `id.blob/v1` objects.
pub const MIGRATION_TARGET_CONTEXT_PREFIX: &str = "id/blob-migration/";

/// Deterministic 32-byte digest identifying a signed [`BlobMigrationPlan`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MigrationPlanId([u8; 32]);

impl MigrationPlanId {
    /// Construct a [`MigrationPlanId`] from raw 32-byte digest bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hexadecimal encoding of the 32-byte digest (64 ASCII bytes).
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for MigrationPlanId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MigrationPlanId({})", self.to_hex())
    }
}

impl fmt::Display for MigrationPlanId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Deterministic 32-byte digest identifying a signed [`ResidencyWaiver`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct WaiverId([u8; 32]);

impl WaiverId {
    /// Construct a [`WaiverId`] from raw 32-byte digest bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hexadecimal encoding of the 32-byte digest (64 ASCII bytes).
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for WaiverId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WaiverId({})", self.to_hex())
    }
}

impl fmt::Display for WaiverId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Deterministic 32-byte digest identifying a signed [`BlobMigrationReceipt`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MigrationReceiptId([u8; 32]);

impl MigrationReceiptId {
    /// Construct a [`MigrationReceiptId`] from raw 32-byte digest bytes.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hexadecimal encoding of the 32-byte digest (64 ASCII bytes).
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for MigrationReceiptId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MigrationReceiptId({})", self.to_hex())
    }
}

impl fmt::Display for MigrationReceiptId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Typed fail-closed errors returned across blob migration operations.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BlobMigrationError {
    /// Canonical CBOR encoding or strict decoding failed.
    #[error("canonical CBOR error: {0}")]
    Cbor(#[from] CborError),

    /// Underlying `id.blob/v1` contract validation failed.
    #[error("blob object error: {0}")]
    Blob(#[from] BlobObjectError),

    /// Signed envelope validation or signing failed.
    #[error("signed envelope error: {0}")]
    Envelope(#[from] EnvelopeError),

    /// Wire record schema version is unsupported.
    #[error(
        "unsupported blob migration wire version {found} (expected {BLOB_MIGRATION_WIRE_VERSION})"
    )]
    UnsupportedVersion {
        /// Encoded wire version.
        found: u64,
    },

    /// A required field was missing from a canonical CBOR record.
    #[error("missing required field `{field}`")]
    MissingField {
        /// Name of the missing field.
        field: &'static str,
    },

    /// A wire record contained an unknown field (all fields are closed/critical).
    #[error("unknown critical field `{field}`")]
    UnknownField {
        /// Name of the unrecognized key.
        field: String,
    },

    /// A field failed structural, type, or bounds validation.
    #[error("invalid field `{field}`: {detail}")]
    InvalidField {
        /// Field name.
        field: &'static str,
        /// Human-readable reason.
        detail: String,
    },

    /// Public key is a weak (small-order or torsion-contaminated) Ed25519 point.
    #[error("weak or torsion Ed25519 public key in field `{field}`")]
    WeakKey {
        /// Field name carrying the weak key.
        field: &'static str,
    },

    /// Public key failed canonical Ed25519 curve decompression.
    #[error("invalid Ed25519 public key in field `{field}`")]
    InvalidPublicKey {
        /// Field name carrying the invalid key.
        field: &'static str,
    },

    /// Signing key did not match the public key committed in the payload.
    #[error("signing key does not match payload key `{field}`")]
    KeyMismatch {
        /// Payload public key field name.
        field: &'static str,
    },

    /// Strict Ed25519 signature verification failed.
    #[error("Ed25519 signature verification failed")]
    InvalidSignature,

    /// All-zero symmetric AEAD key material is forbidden.
    #[error("AEAD key material cannot be all-zero")]
    ZeroKeyMaterial,

    /// Key material did not match the declared encryption profile or dedup tier.
    #[error("key material mismatch: {detail}")]
    KeyMaterialMismatch {
        /// Reason the supplied key material is incompatible.
        detail: String,
    },

    /// All-zero plan or waiver nonce is forbidden.
    #[error("nonce field `{field}` cannot be all-zero")]
    ZeroNonce {
        /// Name of the nonce field.
        field: &'static str,
    },

    /// AEAD encryption failed.
    #[error("blob AEAD encryption failed")]
    AeadEncryptionFailed,

    /// AEAD authentication or decryption failed.
    #[error("blob AEAD decryption or authentication failed")]
    AeadDecryptionFailed,

    /// Sealed ciphertext payload failed `IDBM` v1 header framing validation.
    #[error("invalid sealed blob format: {detail}")]
    InvalidSealedFormat {
        /// Framing failure detail.
        detail: String,
    },

    /// Resulting payload byte length exceeded [`super::blob_object::MAX_BLOB_BYTE_LEN`].
    #[error("blob payload byte length {byte_len} exceeds protocol ceiling")]
    PayloadTooLarge {
        /// Oversized byte length.
        byte_len: u64,
    },

    /// Migration plan changed neither encryption, dedup tier, nor residency scope.
    #[error("no-op migration plan changes no encryption, tier, or residency property")]
    NoOpMigration,

    /// Migration attempted to downgrade confidentiality (e.g., encrypted -> plaintext
    /// or `GroupE2ee` -> `KeyedTenantAead`).
    #[error("confidentiality downgrade refused: {from:?} -> {to:?}")]
    ConfidentialityDowngrade {
        /// Source encryption profile.
        from: BlobEncryptionProfile,
        /// Disallowed target encryption profile.
        to: BlobEncryptionProfile,
    },

    /// Target encryption epoch regressed below the source epoch.
    #[error("encryption epoch regression refused: {source_epoch} -> {target_epoch}")]
    EpochRegression {
        /// Source key/group epoch.
        source_epoch: u64,
        /// Lower target key/group epoch.
        target_epoch: u64,
    },

    /// Pure key-epoch rotation failed to strictly increase the epoch (`target <= source`).
    #[error("key rotation requires strictly greater epoch: {source_epoch} -> {target_epoch}")]
    EpochNotMonotonic {
        /// Source key/group epoch.
        source_epoch: u64,
        /// Non-increasing target key/group epoch.
        target_epoch: u64,
    },

    /// Target encrypted profile declared a zero epoch (`0` is reserved/disallowed).
    #[error("target encrypted migration profile requires epoch >= 1")]
    ZeroEncryptionEpoch,

    /// Deduplication tier rule violated for source or target blob properties.
    #[error("deduplication tier violation: {detail}")]
    DeduplicationTierViolation {
        /// Specific tier invariant violated.
        detail: String,
    },

    /// Residency widening or incomparable shift requires a valid signed [`ResidencyWaiver`].
    #[error("residency shift ({relation:?}) requires a valid authorized residency waiver")]
    ResidencyWideningRequiresWaiver {
        /// Computed partial-order relation between source and target residency scopes.
        relation: ResidencyRelation,
    },

    /// Waiver issuer public key is not in the caller's authorized policy-issuer set.
    #[error("residency waiver issuer is not authorized")]
    UnauthorizedWaiverIssuer,

    /// Waiver policy epoch is older than the required minimum policy epoch.
    #[error("stale residency waiver policy epoch {waiver_epoch} < minimum {min_policy_epoch}")]
    StalePolicyEpoch {
        /// Policy epoch encoded in the waiver.
        waiver_epoch: u64,
        /// Minimum accepted policy epoch.
        min_policy_epoch: u64,
    },

    /// Waiver binding did not match the migration plan or source blob.
    #[error("residency waiver binding mismatch on `{field}`")]
    WaiverBindingMismatch {
        /// Name of the mismatched field.
        field: &'static str,
    },

    /// Supplied source [`super::blob_object::OpenedBlobObject`] did not match the plan.
    #[error("source blob object mismatch: {detail}")]
    SourceObjectMismatch {
        /// Specific field mismatch detail.
        detail: String,
    },

    /// Decrypted target plaintext digest did not match the original source plaintext digest.
    #[error("decrypted target plaintext digest does not match source plaintext")]
    PlaintextHashMismatch,

    /// Encrypted migration produced an unchanged ciphertext digest.
    #[error("encrypted migration must produce a distinct target ciphertext digest")]
    CiphertextUnchanged,

    /// `id/succeeds` lineage edge validation failed inside `BlobLineageGraph`.
    #[error("lineage verification failed: {detail}")]
    LineageVerificationFailed {
        /// Failure detail.
        detail: String,
    },

    /// Migration receipt did not match the verified plan, target object, or lineage edge.
    #[error("migration receipt mismatch on `{field}`")]
    ReceiptMismatch {
        /// Name of the mismatched receipt field.
        field: &'static str,
    },
}

impl BlobMigrationError {
    /// Stable machine-readable error class for diagnostics and audit logs.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_)
            | Self::UnsupportedVersion { .. }
            | Self::MissingField { .. }
            | Self::UnknownField { .. }
            | Self::InvalidField { .. }
            | Self::InvalidSealedFormat { .. }
            | Self::ZeroNonce { .. } => "malformed",
            Self::Blob(_) | Self::Envelope(_) => "contract",
            Self::WeakKey { .. }
            | Self::InvalidPublicKey { .. }
            | Self::KeyMismatch { .. }
            | Self::InvalidSignature => "signature",
            Self::ZeroKeyMaterial
            | Self::KeyMaterialMismatch { .. }
            | Self::AeadEncryptionFailed
            | Self::AeadDecryptionFailed => "crypto",
            Self::PayloadTooLarge { .. } => "resource_limit",
            Self::NoOpMigration
            | Self::ConfidentialityDowngrade { .. }
            | Self::EpochRegression { .. }
            | Self::EpochNotMonotonic { .. }
            | Self::ZeroEncryptionEpoch
            | Self::DeduplicationTierViolation { .. } => "policy",
            Self::ResidencyWideningRequiresWaiver { .. }
            | Self::UnauthorizedWaiverIssuer
            | Self::StalePolicyEpoch { .. }
            | Self::WaiverBindingMismatch { .. } => "residency_waiver",
            Self::SourceObjectMismatch { .. }
            | Self::PlaintextHashMismatch
            | Self::CiphertextUnchanged
            | Self::LineageVerificationFailed { .. }
            | Self::ReceiptMismatch { .. } => "integrity",
        }
    }
}

/// Strictly validate a 32-byte Ed25519 public key, rejecting invalid/non-canonical
/// encodings, all 8 small-order torsion points, and mixed-order keys.
pub fn verify_migration_public_key(
    bytes: &[u8; 32],
    field: &'static str,
) -> Result<VerifyingKey, BlobMigrationError> {
    validate_ed25519_public_key(bytes, field).map_err(|err| match err {
        JournalError::WeakKey { field } => BlobMigrationError::WeakKey { field },
        _ => BlobMigrationError::InvalidPublicKey { field },
    })
}

/// Strictly verify an Ed25519 signature over `preimage`, enforcing:
/// 1. Prime-order, torsion-free, canonical public key ([`verify_migration_public_key`]);
/// 2. Canonical `s < L` scalar encoding;
/// 3. Canonical, non-small-order, torsion-free `R` curve point;
/// 4. Strict verification via [`VerifyingKey::verify_strict`].
pub fn verify_migration_ed25519_strict(
    public_key: &[u8; 32],
    key_field: &'static str,
    preimage: &[u8],
    signature: &[u8; 64],
) -> Result<(), BlobMigrationError> {
    let vk = verify_migration_public_key(public_key, key_field)?;

    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&signature[..32]);
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&signature[32..]);

    if Option::<Scalar>::from(Scalar::from_canonical_bytes(s_bytes)).is_none() {
        return Err(BlobMigrationError::InvalidSignature);
    }
    let Some(r_point) = CompressedEdwardsY(r_bytes).decompress() else {
        return Err(BlobMigrationError::InvalidSignature);
    };
    if r_point.compress().to_bytes() != r_bytes
        || r_point.is_small_order()
        || !r_point.is_torsion_free()
    {
        return Err(BlobMigrationError::InvalidSignature);
    }

    vk.verify_strict(preimage, &Signature::from_bytes(signature))
        .map_err(|_err| BlobMigrationError::InvalidSignature)
}

/// Concatenate a NUL-terminated domain tag with canonical payload bytes for signing.
pub(crate) fn signing_preimage(domain: &[u8], payload_cbor: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(domain.len() + payload_cbor.len());
    preimage.extend_from_slice(domain);
    preimage.extend_from_slice(payload_cbor);
    preimage
}

/// Compute a domain-separated 32-byte BLAKE3 digest.
pub(crate) fn domain_digest(domain: &[u8], bytes: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(bytes);
    *hasher.finalize().as_bytes()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
