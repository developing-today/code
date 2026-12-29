//! Zeroized key material, derived subkey wrapper, and tenant/group-opaque COAF
//! locator types for `id-core::graph::blob_migration` (`IDEA-0654`).

use std::fmt;

use zeroize::Zeroizing;

use crate::hex::hex_encode;

use super::BlobMigrationError;

/// Zeroized 32-byte derived `XChaCha20Poly1305` subkey with redacted [`fmt::Debug`].
#[derive(Clone, PartialEq, Eq)]
pub struct AeadSubkey(pub(crate) Zeroizing<[u8; 32]>);

impl AeadSubkey {
    /// Borrow the 32-byte derived subkey material.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for AeadSubkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AeadSubkey(<redacted>)")
    }
}

/// Keyed, tenant/group-opaque COAF locator preventing cross-tenant convergence
/// oracles on identical plaintexts (`IDEA-0654`, Track B §4.2).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TenantOpaqueLocator(pub(crate) [u8; 32]);

impl TenantOpaqueLocator {
    /// Borrow the 32-byte opaque locator digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hexadecimal encoding of the 32-byte locator.
    #[must_use]
    pub fn to_hex(&self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for TenantOpaqueLocator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TenantOpaqueLocator({})", self.to_hex())
    }
}

impl fmt::Display for TenantOpaqueLocator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

#[derive(Clone)]
pub(crate) enum KeyMaterialInner {
    Plaintext,
    KeyedTenantAead {
        tenant_id: u64,
        key_epoch: u64,
        key_bytes: Zeroizing<[u8; 32]>,
    },
    GroupE2ee {
        group_id: [u8; 32],
        group_epoch: u64,
        key_bytes: Zeroizing<[u8; 32]>,
    },
}

/// Symmetric key material bound to a [`super::super::blob_object::BlobEncryptionProfile`]
/// with automatic zeroization on drop and redacted [`fmt::Debug`] formatting.
#[derive(Clone)]
pub struct BlobKeyMaterial {
    pub(crate) inner: KeyMaterialInner,
}

impl BlobKeyMaterial {
    /// Construct plaintext key material (carries no secret bytes).
    #[must_use]
    pub const fn plaintext() -> Self {
        Self {
            inner: KeyMaterialInner::Plaintext,
        }
    }

    /// Construct per-tenant AEAD key material for `(tenant_id, key_epoch)`,
    /// rejecting all-zero keys fail-closed.
    pub fn keyed_tenant_aead(
        tenant_id: u64,
        key_epoch: u64,
        key_bytes: [u8; 32],
    ) -> Result<Self, BlobMigrationError> {
        if key_bytes == [0u8; 32] {
            return Err(BlobMigrationError::ZeroKeyMaterial);
        }
        Ok(Self {
            inner: KeyMaterialInner::KeyedTenantAead {
                tenant_id,
                key_epoch,
                key_bytes: Zeroizing::new(key_bytes),
            },
        })
    }

    /// Construct group E2EE key material for `(group_id, group_epoch)`,
    /// rejecting all-zero keys fail-closed.
    pub fn group_e2ee(
        group_id: [u8; 32],
        group_epoch: u64,
        key_bytes: [u8; 32],
    ) -> Result<Self, BlobMigrationError> {
        if key_bytes == [0u8; 32] {
            return Err(BlobMigrationError::ZeroKeyMaterial);
        }
        Ok(Self {
            inner: KeyMaterialInner::GroupE2ee {
                group_id,
                group_epoch,
                key_bytes: Zeroizing::new(key_bytes),
            },
        })
    }

    /// Returns `true` iff this key material represents plaintext.
    #[must_use]
    pub const fn is_plaintext(&self) -> bool {
        matches!(self.inner, KeyMaterialInner::Plaintext)
    }
}

impl fmt::Debug for BlobKeyMaterial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.inner {
            KeyMaterialInner::Plaintext => f.write_str("BlobKeyMaterial::Plaintext"),
            KeyMaterialInner::KeyedTenantAead {
                tenant_id,
                key_epoch,
                ..
            } => f
                .debug_struct("BlobKeyMaterial::KeyedTenantAead")
                .field("tenant_id", tenant_id)
                .field("key_epoch", key_epoch)
                .field("key_bytes", &"<redacted>")
                .finish(),
            KeyMaterialInner::GroupE2ee {
                group_id,
                group_epoch,
                ..
            } => f
                .debug_struct("BlobKeyMaterial::GroupE2ee")
                .field("group_id", &hex_encode(group_id))
                .field("group_epoch", group_epoch)
                .field("key_bytes", &"<redacted>")
                .finish(),
        }
    }
}
