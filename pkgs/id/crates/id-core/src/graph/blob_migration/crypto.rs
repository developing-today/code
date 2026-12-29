//! Genuine AEAD payload sealing, opening, re-encryption, and COAF locator
//! derivation using `XChaCha20Poly1305` + `HKDF-SHA256` + `BLAKE3` (`IDEA-0654`).
//!
//! ## Sealed Wire Format (`IDBM` v1)
//!
//! Encrypted payloads stored in `BlobObjectStore` carry an explicit 40-byte
//! authenticated header followed by `ciphertext || 16-byte Poly1305 tag`:
//!
//! - `0..4`: magic `b"IDBM"`
//! - `4..5`: wire version `1u8`
//! - `5..6`: cipher suite `1u8` (`XChaCha20Poly1305` + `HKDF-SHA256`)
//! - `6..7`: encryption profile tag (`1u8 = KeyedTenantAead`, `2u8 = GroupE2ee`)
//! - `7..8`: reserved `0u8` (must be `0`)
//! - `8..16`: encryption epoch (`u64` big-endian)
//! - `16..40`: 192-bit deterministic synthetic `XNonce`
//! - `40..N`: `XChaCha20Poly1305` ciphertext + 16-byte Poly1305 authentication tag
//!
//! All metadata (`header`, `logical_id`, `media_type`, principal identity,
//! `tier`, `residency_scope`) is bound into length-framed AEAD Associated Data
//! (AAD), and HKDF subkeys incorporate `(logical_id, profile, epoch, principal,
//! tier, residency_scope)` so distinct tenants, groups, jurisdictions, or
//! epochs never converge on identical subkeys, nonces, or ciphertexts.

use chacha20poly1305::aead::{Aead as _, Payload};
use chacha20poly1305::{Key, KeyInit as _, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::canonical_cbor::encode_canonical;
use crate::content_id::raw_content_id;
use crate::id_shape::{ContentId, HashProfile};

use super::super::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
    MAX_BLOB_BYTE_LEN,
};
use super::codec::{residency_to_cbor, tier_to_cbor};
use super::key_material::{AeadSubkey, BlobKeyMaterial, KeyMaterialInner, TenantOpaqueLocator};
use super::policy::validate_tier_combination;
use super::{
    BLOB_AEAD_AAD_DOMAIN, BLOB_AEAD_HKDF_KEY_INFO_DOMAIN, BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN,
    BLOB_AEAD_HKDF_SALT_DOMAIN, BLOB_COAF_LOCATOR_DOMAIN, BlobMigrationError,
};

/// 4-byte magic prefix for sealed `id.blob-migration` AEAD payloads.
pub const SEALED_BLOB_MAGIC: [u8; 4] = *b"IDBM";

/// Sealed payload header format version.
pub const SEALED_BLOB_VERSION: u8 = 1;

/// Cipher suite discriminant for `XChaCha20Poly1305` + `HKDF-SHA256`.
pub const SEALED_CIPHER_XCHACHA20_POLY1305: u8 = 1;

/// Exact byte length of the authenticated `IDBM` v1 header.
pub const SEALED_HEADER_LEN: usize = 40;

/// Exact Poly1305 authentication tag length appended to ciphertext.
pub const POLY1305_TAG_LEN: usize = 16;

const PROFILE_TAG_TENANT_AEAD: u8 = 1;
const PROFILE_TAG_GROUP_E2EE: u8 = 2;

const PRINCIPAL_TAG_TENANT: u8 = 1;
const PRINCIPAL_TAG_GROUP: u8 = 2;

/// Complete domain context authenticated during blob sealing and opening.
#[derive(Clone, Debug)]
pub struct BlobSealContext<'a> {
    /// Logical blob identifier.
    pub logical_id: LogicalBlobId,
    /// RFC 6838 MIME type (`type/subtype`).
    pub media_type: &'a str,
    /// Encryption profile (`Plaintext`, `KeyedTenantAead`, or `GroupE2ee`).
    pub encryption: BlobEncryptionProfile,
    /// Deduplication tier governing isolation and jurisdiction partition.
    pub tier: &'a BlobDeduplicationTier,
    /// Residency scope governing permitted jurisdictions.
    pub residency_scope: &'a BlobResidencyScope,
}

/// Output of [`reencrypt_blob_payload`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReencryptedPayload {
    /// Target payload bytes (plaintext for `Plaintext`, or `IDBM` v1 sealed ciphertext).
    pub target_payload: Vec<u8>,
    /// `raw-blake3-256` content ID of `target_payload`.
    pub target_content_id: ContentId,
    /// `raw-blake3-256` content ID of the underlying decrypted plaintext.
    pub plaintext_content_id: ContentId,
    /// Exact byte length of the underlying decrypted plaintext.
    pub plaintext_byte_len: u64,
}

struct EncryptedBinding<'a> {
    profile_tag: u8,
    epoch: u64,
    principal_tag: u8,
    principal_bytes: Vec<u8>,
    key_bytes: &'a [u8; 32],
    tier_cbor: Vec<u8>,
    residency_cbor: Vec<u8>,
}

fn validate_encrypted_binding<'a>(
    key: &'a BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
) -> Result<EncryptedBinding<'a>, BlobMigrationError> {
    validate_tier_combination(ctx.tier, ctx.encryption, ctx.residency_scope, "seal")?;

    let (profile_tag, epoch, principal_tag, principal_bytes, key_bytes) =
        match (&key.inner, ctx.encryption, ctx.tier) {
            (
                KeyMaterialInner::KeyedTenantAead {
                    tenant_id,
                    key_epoch,
                    key_bytes,
                },
                BlobEncryptionProfile::KeyedTenantAead {
                    key_epoch: ctx_epoch,
                },
                BlobDeduplicationTier::MultiTenantPartitionedAead {
                    tenant_id: tier_tenant,
                    ..
                },
            ) => {
                if *key_epoch != ctx_epoch {
                    return Err(BlobMigrationError::KeyMaterialMismatch {
                        detail: format!(
                            "tenant key epoch {key_epoch} does not match profile epoch {ctx_epoch}"
                        ),
                    });
                }
                if *tenant_id != *tier_tenant {
                    return Err(BlobMigrationError::KeyMaterialMismatch {
                        detail: format!(
                            "key tenant_id {tenant_id} does not match tier tenant_id {tier_tenant}"
                        ),
                    });
                }
                (
                    PROFILE_TAG_TENANT_AEAD,
                    ctx_epoch,
                    PRINCIPAL_TAG_TENANT,
                    tenant_id.to_be_bytes().to_vec(),
                    &**key_bytes,
                )
            }
            (
                KeyMaterialInner::GroupE2ee {
                    group_id,
                    group_epoch,
                    key_bytes,
                },
                BlobEncryptionProfile::GroupE2ee {
                    group_epoch: ctx_epoch,
                },
                BlobDeduplicationTier::MultiTenantPartitionedAead { .. },
            ) => {
                if *group_epoch != ctx_epoch {
                    return Err(BlobMigrationError::KeyMaterialMismatch {
                        detail: format!(
                            "group key epoch {group_epoch} does not match profile epoch {ctx_epoch}"
                        ),
                    });
                }
                (
                    PROFILE_TAG_GROUP_E2EE,
                    ctx_epoch,
                    PRINCIPAL_TAG_GROUP,
                    group_id.to_vec(),
                    &**key_bytes,
                )
            }
            _ => {
                return Err(BlobMigrationError::KeyMaterialMismatch {
                    detail:
                        "key material variant does not match encryption profile or partitioned tier"
                            .to_owned(),
                });
            }
        };

    if *key_bytes == [0u8; 32] {
        return Err(BlobMigrationError::ZeroKeyMaterial);
    }

    let tier_cbor = encode_canonical(&tier_to_cbor(ctx.tier)).map_err(BlobMigrationError::Cbor)?;
    let residency_cbor = encode_canonical(&residency_to_cbor(ctx.residency_scope))
        .map_err(BlobMigrationError::Cbor)?;

    Ok(EncryptedBinding {
        profile_tag,
        epoch,
        principal_tag,
        principal_bytes,
        key_bytes,
        tier_cbor,
        residency_cbor,
    })
}

fn push_len_prefixed(buf: &mut Vec<u8>, bytes: &[u8]) -> Result<(), BlobMigrationError> {
    let len = u32::try_from(bytes.len()).map_err(|_err| BlobMigrationError::InvalidField {
        field: "aad_component",
        detail: "component exceeds u32::MAX bytes".to_owned(),
    })?;
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(bytes);
    Ok(())
}

// hkdf-audit: info=blob-migration HKDF-SHA256 construction: blake3 salt over BLOB_AEAD_HKDF_SALT_DOMAIN and the binding fields, IKM is the binding key bytes
fn build_hkdf(
    binding: &EncryptedBinding<'_>,
    logical_id: LogicalBlobId,
) -> Result<Hkdf<Sha256>, BlobMigrationError> {
    let mut salt_input = Vec::with_capacity(
        BLOB_AEAD_HKDF_SALT_DOMAIN.len()
            + 32
            + 1
            + 8
            + 1
            + binding.principal_bytes.len()
            + 8
            + binding.tier_cbor.len()
            + binding.residency_cbor.len(),
    );
    salt_input.extend_from_slice(BLOB_AEAD_HKDF_SALT_DOMAIN);
    salt_input.extend_from_slice(logical_id.as_bytes());
    salt_input.push(binding.profile_tag);
    salt_input.extend_from_slice(&binding.epoch.to_be_bytes());
    salt_input.push(binding.principal_tag);
    push_len_prefixed(&mut salt_input, &binding.principal_bytes)?;
    push_len_prefixed(&mut salt_input, &binding.tier_cbor)?;
    push_len_prefixed(&mut salt_input, &binding.residency_cbor)?;

    let salt = blake3::hash(&salt_input);
    // hkdf-audit: info=blob-migration HKDF-SHA256 construction (extract with the blake3 binding salt over the binding key bytes)
    Ok(Hkdf::<Sha256>::new(
        Some(salt.as_bytes()),
        binding.key_bytes,
    ))
}

fn expand_subkey(
    hk: &Hkdf<Sha256>,
    err: BlobMigrationError,
) -> Result<Zeroizing<[u8; 32]>, BlobMigrationError> {
    let mut subkey = Zeroizing::new([0u8; 32]);
    // hkdf-audit: info=BLOB_AEAD_HKDF_KEY_INFO_DOMAIN (blob AEAD subkey expansion)
    hk.expand(BLOB_AEAD_HKDF_KEY_INFO_DOMAIN, &mut subkey[..])
        .map_err(|_err| err)?;
    Ok(subkey)
}

fn expand_nonce(
    hk: &Hkdf<Sha256>,
    plaintext: &[u8],
    plan_nonce: &[u8; 16],
) -> Result<[u8; 24], BlobMigrationError> {
    let plaintext_len = (plaintext.len() as u64).to_be_bytes();
    let plaintext_cid = raw_content_id(plaintext);
    let mut nonce = [0u8; 24];
    hk.expand_multi_info(
        &[
            BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN,
            &plaintext_len,
            plaintext_cid.digest(),
            plan_nonce,
        ],
        &mut nonce,
    )
    .map_err(|_err| BlobMigrationError::AeadEncryptionFailed)?;
    Ok(nonce)
}

/// Derive the domain-separated 32-byte `XChaCha20Poly1305` subkey via
/// `HKDF-SHA256` bound to `(logical_id, profile, epoch, principal, tier, residency)`.
pub fn derive_aead_subkey(
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
) -> Result<AeadSubkey, BlobMigrationError> {
    let binding = validate_encrypted_binding(key, ctx)?;
    // hkdf-audit: info=blob-migration HKDF construction for derive_aead_subkey (expand uses BLOB_AEAD_HKDF_KEY_INFO_DOMAIN)
    let hk = build_hkdf(&binding, ctx.logical_id)?;
    Ok(AeadSubkey(expand_subkey(
        &hk,
        BlobMigrationError::AeadEncryptionFailed,
    )?))
}

/// Derive a deterministic SIV-style 192-bit `XNonce` via `HKDF-SHA256` over
/// `(key, context, plaintext_len, plaintext_blake3, plan_nonce)`.
pub fn derive_synthetic_xnonce(
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
    plaintext: &[u8],
    plan_nonce: &[u8; 16],
) -> Result<[u8; 24], BlobMigrationError> {
    if *plan_nonce == [0u8; 16] {
        return Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce",
        });
    }
    let binding = validate_encrypted_binding(key, ctx)?;
    // hkdf-audit: info=blob-migration HKDF construction for the seal nonce derivation (expand uses BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN)
    let hk = build_hkdf(&binding, ctx.logical_id)?;
    expand_nonce(&hk, plaintext, plan_nonce)
}

/// Build the length-framed AEAD Associated Data binding the 40-byte `IDBM`
/// header together with `(logical_id, media_type, principal, tier, residency)`.
pub fn build_aead_aad(
    header: &[u8; SEALED_HEADER_LEN],
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
) -> Result<Vec<u8>, BlobMigrationError> {
    let binding = validate_encrypted_binding(key, ctx)?;
    build_aead_aad_from_binding(header, &binding, ctx)
}

fn build_aead_aad_from_binding(
    header: &[u8; SEALED_HEADER_LEN],
    binding: &EncryptedBinding<'_>,
    ctx: &BlobSealContext<'_>,
) -> Result<Vec<u8>, BlobMigrationError> {
    let mut aad = Vec::with_capacity(
        BLOB_AEAD_AAD_DOMAIN.len()
            + SEALED_HEADER_LEN
            + 48
            + ctx.media_type.len()
            + binding.principal_bytes.len()
            + binding.tier_cbor.len()
            + binding.residency_cbor.len(),
    );
    aad.extend_from_slice(BLOB_AEAD_AAD_DOMAIN);
    aad.extend_from_slice(header);
    aad.extend_from_slice(ctx.logical_id.as_bytes());
    push_len_prefixed(&mut aad, ctx.media_type.as_bytes())?;
    aad.push(binding.principal_tag);
    push_len_prefixed(&mut aad, &binding.principal_bytes)?;
    push_len_prefixed(&mut aad, &binding.tier_cbor)?;
    push_len_prefixed(&mut aad, &binding.residency_cbor)?;
    Ok(aad)
}

fn validate_plaintext_pass_through(
    bytes: &[u8],
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
    side: &'static str,
) -> Result<Vec<u8>, BlobMigrationError> {
    validate_tier_combination(ctx.tier, ctx.encryption, ctx.residency_scope, side)?;
    if !key.is_plaintext() {
        return Err(BlobMigrationError::KeyMaterialMismatch {
            detail: "plaintext encryption profile requires BlobKeyMaterial::plaintext()".to_owned(),
        });
    }
    let byte_len = bytes.len() as u64;
    if byte_len > MAX_BLOB_BYTE_LEN {
        return Err(BlobMigrationError::PayloadTooLarge { byte_len });
    }
    Ok(bytes.to_vec())
}

fn parse_sealed_header(
    payload: &[u8],
    binding: &EncryptedBinding<'_>,
) -> Result<([u8; SEALED_HEADER_LEN], [u8; 24]), BlobMigrationError> {
    if payload.len() < SEALED_HEADER_LEN + POLY1305_TAG_LEN {
        return Err(BlobMigrationError::InvalidSealedFormat {
            detail: format!("sealed payload length {} below minimum", payload.len()),
        });
    }
    let mut header = [0u8; SEALED_HEADER_LEN];
    header.copy_from_slice(&payload[..SEALED_HEADER_LEN]);
    let epoch = u64::from_be_bytes([
        header[8], header[9], header[10], header[11], header[12], header[13], header[14],
        header[15],
    ]);
    if header[0..4] != SEALED_BLOB_MAGIC
        || header[4] != SEALED_BLOB_VERSION
        || header[5] != SEALED_CIPHER_XCHACHA20_POLY1305
        || header[6] != binding.profile_tag
        || header[7] != 0u8
        || epoch != binding.epoch
    {
        return Err(BlobMigrationError::InvalidSealedFormat {
            detail: "IDBM v1 header validation failed".to_owned(),
        });
    }
    let mut nonce = [0u8; 24];
    nonce.copy_from_slice(&header[16..40]);
    Ok((header, nonce))
}

/// Seal `plaintext` according to `ctx` and `key`.
///
/// Returns `plaintext` verbatim for `Plaintext`, or `IDBM` v1 header +
/// `XChaCha20Poly1305` ciphertext + 16-byte Poly1305 tag for encrypted profiles.
pub fn seal_blob_payload(
    plaintext: &[u8],
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
    plan_nonce: &[u8; 16],
) -> Result<Vec<u8>, BlobMigrationError> {
    if ctx.encryption == BlobEncryptionProfile::Plaintext {
        return validate_plaintext_pass_through(plaintext, key, ctx, "seal");
    }
    if *plan_nonce == [0u8; 16] {
        return Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce",
        });
    }
    let total_len =
        (plaintext.len() as u64).saturating_add((SEALED_HEADER_LEN + POLY1305_TAG_LEN) as u64);
    if total_len > MAX_BLOB_BYTE_LEN {
        return Err(BlobMigrationError::PayloadTooLarge {
            byte_len: total_len,
        });
    }
    let binding = validate_encrypted_binding(key, ctx)?;
    // hkdf-audit: info=blob-migration HKDF construction for sealing (subkey and nonce expansions)
    let hk = build_hkdf(&binding, ctx.logical_id)?;
    let subkey = expand_subkey(&hk, BlobMigrationError::AeadEncryptionFailed)?;
    let nonce_bytes = expand_nonce(&hk, plaintext, plan_nonce)?;

    let mut header = [0u8; SEALED_HEADER_LEN];
    header[0..4].copy_from_slice(&SEALED_BLOB_MAGIC);
    header[4] = SEALED_BLOB_VERSION;
    header[5] = SEALED_CIPHER_XCHACHA20_POLY1305;
    header[6] = binding.profile_tag;
    header[7] = 0u8;
    header[8..16].copy_from_slice(&binding.epoch.to_be_bytes());
    header[16..40].copy_from_slice(&nonce_bytes);

    let aad = build_aead_aad_from_binding(&header, &binding, ctx)?;
    let cipher = XChaCha20Poly1305::new(&Key::from(*subkey));
    let ct = cipher
        .encrypt(
            &XNonce::from(nonce_bytes),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_err| BlobMigrationError::AeadEncryptionFailed)?;

    let mut sealed = Vec::with_capacity(SEALED_HEADER_LEN + ct.len());
    sealed.extend_from_slice(&header);
    sealed.extend_from_slice(&ct);
    Ok(sealed)
}

/// Open and authenticate `payload` according to `ctx` and `key`.
pub fn open_blob_payload(
    payload: &[u8],
    key: &BlobKeyMaterial,
    ctx: &BlobSealContext<'_>,
) -> Result<Vec<u8>, BlobMigrationError> {
    if ctx.encryption == BlobEncryptionProfile::Plaintext {
        return validate_plaintext_pass_through(payload, key, ctx, "open");
    }
    let binding = validate_encrypted_binding(key, ctx)?;
    let (header, nonce_bytes) = parse_sealed_header(payload, &binding)?;
    // hkdf-audit: info=blob-migration HKDF construction for opening (subkey expansion)
    let hk = build_hkdf(&binding, ctx.logical_id)?;
    let subkey = expand_subkey(&hk, BlobMigrationError::AeadDecryptionFailed)?;
    let aad = build_aead_aad_from_binding(&header, &binding, ctx)?;
    let cipher = XChaCha20Poly1305::new(&Key::from(*subkey));
    cipher
        .decrypt(
            &XNonce::from(nonce_bytes),
            Payload {
                msg: &payload[SEALED_HEADER_LEN..],
                aad: &aad,
            },
        )
        .map_err(|_err| BlobMigrationError::AeadDecryptionFailed)
}

/// Re-encrypt `source_payload` under `(target_key, target_ctx, plan_nonce)`.
///
/// Decrypts into a zeroized buffer, seals under the target context, verifies
/// round-trip plaintext digest preservation, and enforces ciphertext digest
/// change whenever `target_ctx.encryption` is encrypted.
pub fn reencrypt_blob_payload(
    source_payload: &[u8],
    source_key: &BlobKeyMaterial,
    source_ctx: &BlobSealContext<'_>,
    target_key: &BlobKeyMaterial,
    target_ctx: &BlobSealContext<'_>,
    plan_nonce: &[u8; 16],
) -> Result<ReencryptedPayload, BlobMigrationError> {
    let plaintext = Zeroizing::new(open_blob_payload(source_payload, source_key, source_ctx)?);
    let plaintext_content_id = raw_content_id(&plaintext);
    let plaintext_byte_len = plaintext.len() as u64;

    let target_payload = seal_blob_payload(&plaintext, target_key, target_ctx, plan_nonce)?;
    let target_content_id = raw_content_id(&target_payload);

    // Defense-in-depth round-trip verification before publishing ciphertext.
    let roundtrip = Zeroizing::new(open_blob_payload(&target_payload, target_key, target_ctx)?);
    if raw_content_id(&roundtrip) != plaintext_content_id || roundtrip.len() != plaintext.len() {
        return Err(BlobMigrationError::PlaintextHashMismatch);
    }

    if !target_ctx.encryption.is_plaintext() && target_content_id == raw_content_id(source_payload)
    {
        return Err(BlobMigrationError::CiphertextUnchanged);
    }

    Ok(ReencryptedPayload {
        target_payload,
        target_content_id,
        plaintext_content_id,
        plaintext_byte_len,
    })
}

/// Derive a keyed, tenant/group-opaque COAF locator via `HKDF-SHA256`.
///
/// Even when two tenants or groups hold identical raw key bytes and identical
/// plaintext, their derived [`TenantOpaqueLocator`]s are domain-separated by
/// principal identity, encryption epoch, and deduplication tier.
pub fn derive_coaf_locator(
    key: &BlobKeyMaterial,
    tier: &BlobDeduplicationTier,
    logical_id: LogicalBlobId,
    plaintext_content_id: ContentId,
) -> Result<TenantOpaqueLocator, BlobMigrationError> {
    if plaintext_content_id.profile() != HashProfile::RawBlake3_256 {
        return Err(BlobMigrationError::InvalidField {
            field: "plaintext_content_id",
            detail: format!(
                "unsupported hash profile `{}`",
                plaintext_content_id.profile().token()
            ),
        });
    }
    let encryption = match &key.inner {
        KeyMaterialInner::Plaintext => {
            return Err(BlobMigrationError::KeyMaterialMismatch {
                detail: "COAF locator requires encrypted tenant or group key material".to_owned(),
            });
        }
        KeyMaterialInner::KeyedTenantAead { key_epoch, .. } => {
            BlobEncryptionProfile::KeyedTenantAead {
                key_epoch: *key_epoch,
            }
        }
        KeyMaterialInner::GroupE2ee { group_epoch, .. } => BlobEncryptionProfile::GroupE2ee {
            group_epoch: *group_epoch,
        },
    };
    let unscoped = BlobResidencyScope::Unscoped;
    let ctx = BlobSealContext {
        logical_id,
        media_type: "application/octet-stream",
        encryption,
        tier,
        residency_scope: &unscoped,
    };
    let binding = validate_encrypted_binding(key, &ctx)?;
    // hkdf-audit: info=blob-migration HKDF construction for derive_coaf_locator (locator expansion)
    let hk = build_hkdf(&binding, logical_id)?;
    let mut locator = [0u8; 32];
    hk.expand_multi_info(
        &[BLOB_COAF_LOCATOR_DOMAIN, plaintext_content_id.digest()],
        &mut locator,
    )
    .map_err(|_err| BlobMigrationError::AeadEncryptionFailed)?;
    Ok(TenantOpaqueLocator(locator))
}
