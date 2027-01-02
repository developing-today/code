//! Offline-replay verification tests for `id_core::graph::blob_migration::crypto`
//! (`IDEA-0654`, `IDEA-0450`; Refs #6487, #3447).
//!
//! Exercises deterministic AEAD sealing/opening (`IDBM` v1), AAD context
//! binding, fail-closed zero-key/zero-nonce validation, HKDF subkey and
//! synthetic `XNonce` isolation, re-encryption invariants, and keyed COAF
//! locator isolation without any network, wall-clock, or external IO.

use std::collections::BTreeSet;
use std::error::Error;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BlobKeyMaterial, BlobMigrationError, BlobSealContext, POLY1305_TAG_LEN, SEALED_BLOB_MAGIC,
    SEALED_BLOB_VERSION, SEALED_CIPHER_XCHACHA20_POLY1305, SEALED_HEADER_LEN, build_aead_aad,
    derive_aead_subkey, derive_coaf_locator, derive_synthetic_xnonce, open_blob_payload,
    reencrypt_blob_payload, seal_blob_payload,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
};

fn tenant_tier(tenant_id: u64, jurisdiction: &str) -> BlobDeduplicationTier {
    BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id,
        jurisdiction: jurisdiction.to_owned(),
    }
}

fn scoped_residency(codes: &[&str]) -> BlobResidencyScope {
    let jurisdictions: BTreeSet<String> = codes.iter().map(|s| (*s).to_owned()).collect();
    BlobResidencyScope::Scoped { jurisdictions }
}

#[test]
fn offline_replay_idbm_header_tamper_and_truncation_fail_closed() -> Result<(), Box<dyn Error>> {
    let logical_id = LogicalBlobId::new([0x11; 32]);
    let tier = tenant_tier(7, "eu-west");
    let residency = scoped_residency(&["eu-west"]);
    let key = BlobKeyMaterial::keyed_tenant_aead(7, 3, [0x42; 32])?;
    let ctx = BlobSealContext {
        logical_id,
        media_type: "application/octet-stream",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 3 },
        tier: &tier,
        residency_scope: &residency,
    };
    let plaintext = b"offline-replay authenticated blob payload";
    let plan_nonce = [0x5Au8; 16];

    let sealed = seal_blob_payload(plaintext, &key, &ctx, &plan_nonce)?;
    assert_eq!(&sealed[0..4], &SEALED_BLOB_MAGIC);
    assert_eq!(sealed[4], SEALED_BLOB_VERSION);
    assert_eq!(sealed[5], SEALED_CIPHER_XCHACHA20_POLY1305);
    assert_eq!(sealed[7], 0u8);
    assert_eq!(
        sealed.len(),
        SEALED_HEADER_LEN + plaintext.len() + POLY1305_TAG_LEN
    );

    let opened = open_blob_payload(&sealed, &key, &ctx)?;
    assert_eq!(opened, plaintext);

    // Truncated payloads below header + Poly1305 tag minimum fail closed.
    for trunc_len in [
        0usize,
        SEALED_HEADER_LEN,
        SEALED_HEADER_LEN + POLY1305_TAG_LEN - 1,
    ] {
        let err = open_blob_payload(&sealed[..trunc_len], &key, &ctx);
        assert!(matches!(
            err,
            Err(BlobMigrationError::InvalidSealedFormat { .. })
        ));
    }

    // Mutating any structured IDBM v1 header field (magic, version, cipher, profile,
    // reserved byte, or big-endian epoch) fails closed as InvalidSealedFormat.
    for idx in [0usize, 3, 4, 5, 6, 7, 8, 15] {
        let mut tampered = sealed.clone();
        tampered[idx] ^= 0x01;
        let err = open_blob_payload(&tampered, &key, &ctx);
        assert!(matches!(
            err,
            Err(BlobMigrationError::InvalidSealedFormat { .. })
        ));
    }

    // Mutating the 192-bit synthetic nonce, ciphertext body, or Poly1305 tag fails AEAD auth.
    let last_idx = sealed.len() - 1;
    for idx in [16usize, 39, SEALED_HEADER_LEN, last_idx] {
        let mut tampered = sealed.clone();
        tampered[idx] ^= 0x80;
        let err = open_blob_payload(&tampered, &key, &ctx);
        assert!(matches!(err, Err(BlobMigrationError::AeadDecryptionFailed)));
    }

    Ok(())
}

#[test]
fn offline_replay_aad_context_binding_prevents_cross_scope_and_metadata_substitution()
-> Result<(), Box<dyn Error>> {
    let logical_id = LogicalBlobId::new([0x21; 32]);
    let other_logical_id = LogicalBlobId::new([0x22; 32]);
    let tier_eu = tenant_tier(11, "eu-west");
    let tier_us = tenant_tier(11, "us-east");
    let residency_both = scoped_residency(&["eu-west", "us-east"]);
    let residency_eu_only = scoped_residency(&["eu-west"]);
    let residency_unscoped = BlobResidencyScope::Unscoped;
    let key = BlobKeyMaterial::keyed_tenant_aead(11, 2, [0x77; 32])?;
    let plan_nonce = [0x99u8; 16];
    let plaintext = b"residency-bound blob bytes";

    let base_ctx = BlobSealContext {
        logical_id,
        media_type: "application/pdf",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        tier: &tier_eu,
        residency_scope: &residency_both,
    };
    let sealed = seal_blob_payload(plaintext, &key, &base_ctx, &plan_nonce)?;
    let mut header = [0u8; SEALED_HEADER_LEN];
    header.copy_from_slice(&sealed[..SEALED_HEADER_LEN]);
    let base_aad = build_aead_aad(&header, &key, &base_ctx)?;

    // Mutating logical_id, media_type, residency_scope, or tier jurisdiction
    // produces distinct AAD and rejects decryption fail-closed.
    let swapped_logical = BlobSealContext {
        logical_id: other_logical_id,
        ..base_ctx.clone()
    };
    assert_ne!(build_aead_aad(&header, &key, &swapped_logical)?, base_aad);
    assert!(matches!(
        open_blob_payload(&sealed, &key, &swapped_logical),
        Err(BlobMigrationError::AeadDecryptionFailed)
    ));

    let swapped_media = BlobSealContext {
        media_type: "image/png",
        ..base_ctx.clone()
    };
    assert_ne!(build_aead_aad(&header, &key, &swapped_media)?, base_aad);
    assert!(matches!(
        open_blob_payload(&sealed, &key, &swapped_media),
        Err(BlobMigrationError::AeadDecryptionFailed)
    ));

    let swapped_residency_narrow = BlobSealContext {
        residency_scope: &residency_eu_only,
        ..base_ctx.clone()
    };
    assert_ne!(
        build_aead_aad(&header, &key, &swapped_residency_narrow)?,
        base_aad
    );
    assert!(matches!(
        open_blob_payload(&sealed, &key, &swapped_residency_narrow),
        Err(BlobMigrationError::AeadDecryptionFailed)
    ));

    let swapped_residency_unscoped = BlobSealContext {
        residency_scope: &residency_unscoped,
        ..base_ctx.clone()
    };
    assert_ne!(
        build_aead_aad(&header, &key, &swapped_residency_unscoped)?,
        base_aad
    );
    assert!(matches!(
        open_blob_payload(&sealed, &key, &swapped_residency_unscoped),
        Err(BlobMigrationError::AeadDecryptionFailed)
    ));

    let swapped_jurisdiction = BlobSealContext {
        tier: &tier_us,
        ..base_ctx.clone()
    };
    assert_ne!(
        build_aead_aad(&header, &key, &swapped_jurisdiction)?,
        base_aad
    );
    assert!(matches!(
        open_blob_payload(&sealed, &key, &swapped_jurisdiction),
        Err(BlobMigrationError::AeadDecryptionFailed)
    ));

    // Mismatched tenant_id or key_epoch in key material fails closed before decrypt.
    let wrong_tenant_key = BlobKeyMaterial::keyed_tenant_aead(12, 2, [0x77; 32])?;
    assert!(matches!(
        open_blob_payload(&sealed, &wrong_tenant_key, &base_ctx),
        Err(BlobMigrationError::KeyMaterialMismatch { .. })
    ));

    let wrong_epoch_key = BlobKeyMaterial::keyed_tenant_aead(11, 3, [0x77; 32])?;
    assert!(matches!(
        open_blob_payload(&sealed, &wrong_epoch_key, &base_ctx),
        Err(BlobMigrationError::KeyMaterialMismatch { .. })
    ));

    Ok(())
}

#[test]
fn offline_replay_zero_key_and_zero_nonce_reject_fail_closed() -> Result<(), Box<dyn Error>> {
    assert!(matches!(
        BlobKeyMaterial::keyed_tenant_aead(1, 1, [0u8; 32]),
        Err(BlobMigrationError::ZeroKeyMaterial)
    ));
    assert!(matches!(
        BlobKeyMaterial::group_e2ee([0x33; 32], 1, [0u8; 32]),
        Err(BlobMigrationError::ZeroKeyMaterial)
    ));

    let logical_id = LogicalBlobId::new([0x31; 32]);
    let tier = tenant_tier(1, "us-east");
    let residency = BlobResidencyScope::Unscoped;
    let key = BlobKeyMaterial::keyed_tenant_aead(1, 1, [0x55; 32])?;
    let enc_ctx = BlobSealContext {
        logical_id,
        media_type: "text/plain",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier: &tier,
        residency_scope: &residency,
    };

    assert!(matches!(
        derive_synthetic_xnonce(&key, &enc_ctx, b"data", &[0u8; 16]),
        Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce"
        })
    ));
    assert!(matches!(
        seal_blob_payload(b"data", &key, &enc_ctx, &[0u8; 16]),
        Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce"
        })
    ));

    // Plaintext key material cannot seal an encrypted profile, and encrypted key material
    // cannot pass through a plaintext profile.
    let pt_key = BlobKeyMaterial::plaintext();
    assert!(matches!(
        seal_blob_payload(b"data", &pt_key, &enc_ctx, &[0x01; 16]),
        Err(BlobMigrationError::KeyMaterialMismatch { .. })
    ));

    let local_tier = BlobDeduplicationTier::LocalSingleUserPlaintext;
    let pt_ctx = BlobSealContext {
        logical_id,
        media_type: "text/plain",
        encryption: BlobEncryptionProfile::Plaintext,
        tier: &local_tier,
        residency_scope: &residency,
    };
    assert!(matches!(
        seal_blob_payload(b"data", &key, &pt_ctx, &[0x01; 16]),
        Err(BlobMigrationError::KeyMaterialMismatch { .. })
    ));

    Ok(())
}

#[test]
fn offline_replay_subkey_and_synthetic_xnonce_isolation_across_principals_and_epochs()
-> Result<(), Box<dyn Error>> {
    let raw_key = [0xAB; 32];
    let logical_id = LogicalBlobId::new([0x44; 32]);
    let residency = BlobResidencyScope::Unscoped;
    let plaintext = b"identical plaintext across principals";
    let plan_nonce = [0xCD; 16];

    let tier_t1_eu = tenant_tier(1, "eu-west");
    let tier_t1_us = tenant_tier(1, "us-east");
    let tier_t2_eu = tenant_tier(2, "eu-west");

    let key_t1_e1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, raw_key)?;
    let key_t1_e2 = BlobKeyMaterial::keyed_tenant_aead(1, 2, raw_key)?;
    let key_t2_e1 = BlobKeyMaterial::keyed_tenant_aead(2, 1, raw_key)?;
    let key_g1_e1 = BlobKeyMaterial::group_e2ee([0xAA; 32], 1, raw_key)?;
    let key_g2_e1 = BlobKeyMaterial::group_e2ee([0xBB; 32], 1, raw_key)?;

    let ctx_t1_e1_eu = BlobSealContext {
        logical_id,
        media_type: "application/octet-stream",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier: &tier_t1_eu,
        residency_scope: &residency,
    };
    let ctx_t1_e1_us = BlobSealContext {
        tier: &tier_t1_us,
        ..ctx_t1_e1_eu.clone()
    };
    let ctx_t1_e2_eu = BlobSealContext {
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        ..ctx_t1_e1_eu.clone()
    };
    let ctx_t2_e1_eu = BlobSealContext {
        tier: &tier_t2_eu,
        ..ctx_t1_e1_eu.clone()
    };
    let ctx_g_e1_eu = BlobSealContext {
        encryption: BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
        ..ctx_t1_e1_eu.clone()
    };

    // Determinism check.
    let sk_t1_e1 = derive_aead_subkey(&key_t1_e1, &ctx_t1_e1_eu)?;
    let sk_t1_e1_repeat = derive_aead_subkey(&key_t1_e1, &ctx_t1_e1_eu)?;
    assert_eq!(sk_t1_e1.as_bytes(), sk_t1_e1_repeat.as_bytes());

    let n_t1_e1 = derive_synthetic_xnonce(&key_t1_e1, &ctx_t1_e1_eu, plaintext, &plan_nonce)?;
    let n_t1_e1_repeat =
        derive_synthetic_xnonce(&key_t1_e1, &ctx_t1_e1_eu, plaintext, &plan_nonce)?;
    assert_eq!(n_t1_e1, n_t1_e1_repeat);

    // Pairwise isolation across jurisdiction, epoch, tenant, profile, and group.
    let subkeys = [
        sk_t1_e1,
        derive_aead_subkey(&key_t1_e1, &ctx_t1_e1_us)?,
        derive_aead_subkey(&key_t1_e2, &ctx_t1_e2_eu)?,
        derive_aead_subkey(&key_t2_e1, &ctx_t2_e1_eu)?,
        derive_aead_subkey(&key_g1_e1, &ctx_g_e1_eu)?,
        derive_aead_subkey(&key_g2_e1, &ctx_g_e1_eu)?,
    ];
    let nonces = [
        n_t1_e1,
        derive_synthetic_xnonce(&key_t1_e1, &ctx_t1_e1_us, plaintext, &plan_nonce)?,
        derive_synthetic_xnonce(&key_t1_e2, &ctx_t1_e2_eu, plaintext, &plan_nonce)?,
        derive_synthetic_xnonce(&key_t2_e1, &ctx_t2_e1_eu, plaintext, &plan_nonce)?,
        derive_synthetic_xnonce(&key_g1_e1, &ctx_g_e1_eu, plaintext, &plan_nonce)?,
        derive_synthetic_xnonce(&key_g2_e1, &ctx_g_e1_eu, plaintext, &plan_nonce)?,
    ];

    for i in 0..subkeys.len() {
        for j in (i + 1)..subkeys.len() {
            assert_ne!(subkeys[i].as_bytes(), subkeys[j].as_bytes());
            assert_ne!(nonces[i], nonces[j]);
        }
    }

    // Secret key bytes are redacted in Debug output.
    let key_dbg = format!("{key_t1_e1:?}");
    let subkey_dbg = format!("{:?}", subkeys[0]);
    assert!(key_dbg.contains("<redacted>"));
    assert!(subkey_dbg.contains("<redacted>"));

    Ok(())
}

#[test]
fn offline_replay_reencrypt_epoch_rotation_preserves_plaintext_and_rejects_identical_replay()
-> Result<(), Box<dyn Error>> {
    let logical_id = LogicalBlobId::new([0x55; 32]);
    let tier = tenant_tier(9, "eu-west");
    let residency = scoped_residency(&["eu-west"]);
    let plaintext = b"re-encrypted deterministic blob contents";
    let initial_nonce = [0x12; 16];
    let rotate_nonce = [0x34; 16];

    let key_e1 = BlobKeyMaterial::keyed_tenant_aead(9, 1, [0x61; 32])?;
    let key_e2 = BlobKeyMaterial::keyed_tenant_aead(9, 2, [0x62; 32])?;
    let key_g1 = BlobKeyMaterial::group_e2ee([0x88; 32], 1, [0x63; 32])?;

    let ctx_e1 = BlobSealContext {
        logical_id,
        media_type: "application/cbor",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier: &tier,
        residency_scope: &residency,
    };
    let ctx_e2 = BlobSealContext {
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        ..ctx_e1.clone()
    };
    let ctx_g1 = BlobSealContext {
        encryption: BlobEncryptionProfile::GroupE2ee { group_epoch: 1 },
        ..ctx_e1.clone()
    };

    let sealed_e1 = seal_blob_payload(plaintext, &key_e1, &ctx_e1, &initial_nonce)?;
    let source_cid = raw_content_id(&sealed_e1);
    let expected_pt_cid = raw_content_id(plaintext);

    // Replaying identical key, context, and plan_nonce produces identical ciphertext
    // and must fail closed with CiphertextUnchanged.
    let unchanged_err = reencrypt_blob_payload(
        &sealed_e1,
        &key_e1,
        &ctx_e1,
        &key_e1,
        &ctx_e1,
        &initial_nonce,
    );
    assert!(matches!(
        unchanged_err,
        Err(BlobMigrationError::CiphertextUnchanged)
    ));

    // Epoch 1 -> Epoch 2 rotation preserves plaintext digest and changes ciphertext digest.
    let rotated = reencrypt_blob_payload(
        &sealed_e1,
        &key_e1,
        &ctx_e1,
        &key_e2,
        &ctx_e2,
        &rotate_nonce,
    )?;
    assert_eq!(rotated.plaintext_content_id, expected_pt_cid);
    assert_eq!(rotated.plaintext_byte_len, plaintext.len() as u64);
    assert_eq!(
        rotated.target_content_id,
        raw_content_id(&rotated.target_payload)
    );
    assert_ne!(rotated.target_content_id, source_cid);
    assert_eq!(
        open_blob_payload(&rotated.target_payload, &key_e2, &ctx_e2)?,
        plaintext
    );

    // KeyedTenantAead -> GroupE2ee upgrade preserves plaintext and changes ciphertext digest.
    let upgraded = reencrypt_blob_payload(
        &rotated.target_payload,
        &key_e2,
        &ctx_e2,
        &key_g1,
        &ctx_g1,
        &rotate_nonce,
    )?;
    assert_eq!(upgraded.plaintext_content_id, expected_pt_cid);
    assert_ne!(upgraded.target_content_id, rotated.target_content_id);
    assert_eq!(
        open_blob_payload(&upgraded.target_payload, &key_g1, &ctx_g1)?,
        plaintext
    );

    Ok(())
}

#[test]
fn offline_replay_coaf_locator_isolation_and_plaintext_refusal() -> Result<(), Box<dyn Error>> {
    let raw_key = [0xEF; 32];
    let logical_id = LogicalBlobId::new([0x66; 32]);
    let plaintext_cid = raw_content_id(b"shared plaintext content across tenants");

    let tier_t1_eu = tenant_tier(1, "eu-west");
    let tier_t1_us = tenant_tier(1, "us-east");
    let tier_t2_eu = tenant_tier(2, "eu-west");

    let key_t1_e1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, raw_key)?;
    let key_t1_e2 = BlobKeyMaterial::keyed_tenant_aead(1, 2, raw_key)?;
    let key_t2_e1 = BlobKeyMaterial::keyed_tenant_aead(2, 1, raw_key)?;
    let key_g1_e1 = BlobKeyMaterial::group_e2ee([0x10; 32], 1, raw_key)?;
    let key_g2_e1 = BlobKeyMaterial::group_e2ee([0x20; 32], 1, raw_key)?;

    // Determinism check.
    let loc_t1_e1_eu = derive_coaf_locator(&key_t1_e1, &tier_t1_eu, logical_id, plaintext_cid)?;
    let loc_repeat = derive_coaf_locator(&key_t1_e1, &tier_t1_eu, logical_id, plaintext_cid)?;
    assert_eq!(loc_t1_e1_eu, loc_repeat);

    // Pairwise isolation across jurisdiction, epoch, tenant, profile, and group.
    let locators = [
        loc_t1_e1_eu,
        derive_coaf_locator(&key_t1_e1, &tier_t1_us, logical_id, plaintext_cid)?,
        derive_coaf_locator(&key_t1_e2, &tier_t1_eu, logical_id, plaintext_cid)?,
        derive_coaf_locator(&key_t2_e1, &tier_t2_eu, logical_id, plaintext_cid)?,
        derive_coaf_locator(&key_g1_e1, &tier_t1_eu, logical_id, plaintext_cid)?,
        derive_coaf_locator(&key_g2_e1, &tier_t1_eu, logical_id, plaintext_cid)?,
    ];
    for i in 0..locators.len() {
        for j in (i + 1)..locators.len() {
            assert_ne!(locators[i], locators[j]);
        }
    }

    // Plaintext key material is refused fail-closed.
    let pt_err = derive_coaf_locator(
        &BlobKeyMaterial::plaintext(),
        &tier_t1_eu,
        logical_id,
        plaintext_cid,
    );
    assert!(matches!(
        pt_err,
        Err(BlobMigrationError::KeyMaterialMismatch { .. })
    ));

    Ok(())
}
