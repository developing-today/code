#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `graph::blob_migration` constants, residency lattice,
//! transition policy, AEAD seal/open/reencrypt, and COAF locator isolation (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/graph/blob_migration/`:
//! - Wire version is `1`, sealed format header is `IDBM` + v1 + cipher 1 (`40` bytes + `16`-byte tag),
//!   and all 11 domain constants are NUL-terminated and pairwise distinct.
//! - `compare_residency_scope` implements the residency partial-order lattice where
//!   `Equal` and `StrictlyTighter` do not require a waiver and `Widening` and `Incomparable` do.
//! - `validate_transition_policy` enforces confidentiality monotonicity, non-zero target epochs,
//!   monotonic epoch progression, and rejects no-op migrations.
//! - `BlobKeyMaterial` rejects all-zero 32-byte keys with `ZeroKeyMaterial` (class `"crypto"`).
//! - `seal_blob_payload`, `open_blob_payload`, and `reencrypt_blob_payload` enforce deterministic
//!   SIV-style XChaCha20-Poly1305 framing, reject zero `plan_nonce` and ciphertext/AAD tampering,
//!   and preserve plaintext digests while rotating ciphertext digests.
//! - `derive_coaf_locator` domain-separates locators across tenants and epochs even when raw key
//!   bytes and plaintext match.

use std::collections::BTreeSet;

use id_core::content_id::raw_content_id;
use id_core::graph::blob_migration::{
    BLOB_AEAD_AAD_DOMAIN, BLOB_AEAD_HKDF_KEY_INFO_DOMAIN, BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN,
    BLOB_AEAD_HKDF_SALT_DOMAIN, BLOB_COAF_LOCATOR_DOMAIN, BLOB_MIGRATION_WIRE_VERSION,
    BlobKeyMaterial, BlobMigrationError, BlobSealContext, MAX_JURISDICTION_BYTES, MAX_REASON_BYTES,
    MIGRATION_PLAN_DIGEST_DOMAIN, MIGRATION_PLAN_SIGNING_DOMAIN, MIGRATION_RECEIPT_DIGEST_DOMAIN,
    MIGRATION_RECEIPT_SIGNING_DOMAIN, MIGRATION_TARGET_CONTEXT_PREFIX, MigrationPlanId,
    MigrationReceiptId, POLY1305_TAG_LEN, RESIDENCY_WAIVER_DIGEST_DOMAIN,
    RESIDENCY_WAIVER_SIGNING_DOMAIN, ResidencyRelation, SEALED_BLOB_MAGIC, SEALED_BLOB_VERSION,
    SEALED_CIPHER_XCHACHA20_POLY1305, SEALED_HEADER_LEN, WaiverId, compare_residency_scope,
    derive_aead_subkey, derive_coaf_locator, derive_synthetic_xnonce, open_blob_payload,
    reencrypt_blob_payload, seal_blob_payload, validate_transition_policy,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
};

fn scoped(labels: &[&str]) -> BlobResidencyScope {
    BlobResidencyScope::Scoped {
        jurisdictions: labels.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn tenant_tier(tenant_id: u64, jurisdiction: &str) -> BlobDeduplicationTier {
    BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id,
        jurisdiction: jurisdiction.to_owned(),
    }
}

#[test]
fn spec_table_blob_migration_constants_domains_and_id_types() {
    assert_eq!(BLOB_MIGRATION_WIRE_VERSION, 1);
    assert_eq!(MAX_REASON_BYTES, 256);
    assert_eq!(MAX_JURISDICTION_BYTES, 64);
    assert_eq!(SEALED_BLOB_MAGIC, *b"IDBM");
    assert_eq!(SEALED_BLOB_VERSION, 1);
    assert_eq!(SEALED_CIPHER_XCHACHA20_POLY1305, 1);
    assert_eq!(SEALED_HEADER_LEN, 40);
    assert_eq!(POLY1305_TAG_LEN, 16);
    assert_eq!(MIGRATION_TARGET_CONTEXT_PREFIX, "id/blob-migration/");

    let domains: [&[u8]; 11] = [
        MIGRATION_PLAN_SIGNING_DOMAIN,
        RESIDENCY_WAIVER_SIGNING_DOMAIN,
        MIGRATION_RECEIPT_SIGNING_DOMAIN,
        MIGRATION_PLAN_DIGEST_DOMAIN,
        RESIDENCY_WAIVER_DIGEST_DOMAIN,
        MIGRATION_RECEIPT_DIGEST_DOMAIN,
        BLOB_AEAD_HKDF_SALT_DOMAIN,
        BLOB_AEAD_HKDF_KEY_INFO_DOMAIN,
        BLOB_AEAD_HKDF_NONCE_INFO_DOMAIN,
        BLOB_AEAD_AAD_DOMAIN,
        BLOB_COAF_LOCATOR_DOMAIN,
    ];
    let mut seen = BTreeSet::new();
    for d in domains {
        assert!(d.ends_with(b"\0"), "domain must be NUL-terminated");
        assert!(seen.insert(d), "domains must be pairwise distinct");
    }

    let pid = MigrationPlanId::new([0x10; 32]);
    let wid = WaiverId::new([0x20; 32]);
    let rid = MigrationReceiptId::new([0x30; 32]);
    assert_eq!(pid.as_bytes(), &[0x10; 32]);
    assert_eq!(wid.as_bytes(), &[0x20; 32]);
    assert_eq!(rid.as_bytes(), &[0x30; 32]);
    assert_eq!(pid.to_string(), pid.to_hex());
    assert_eq!(wid.to_string(), wid.to_hex());
    assert_eq!(rid.to_string(), rid.to_hex());
}

#[test]
fn spec_table_blob_migration_residency_lattice_matrix() {
    let unscoped = BlobResidencyScope::Unscoped;
    let eu = scoped(&["eu-west"]);
    let eu_us = scoped(&["eu-west", "us-east"]);
    let us_ap = scoped(&["us-east", "ap-south"]);
    let ap = scoped(&["ap-south"]);

    let cases: [(
        &BlobResidencyScope,
        &BlobResidencyScope,
        ResidencyRelation,
        bool,
    ); 8] = [
        (&unscoped, &unscoped, ResidencyRelation::Equal, false),
        (&eu, &eu, ResidencyRelation::Equal, false),
        (&unscoped, &eu, ResidencyRelation::StrictlyTighter, false),
        (&eu_us, &eu, ResidencyRelation::StrictlyTighter, false),
        (&eu, &unscoped, ResidencyRelation::Widening, true),
        (&eu, &eu_us, ResidencyRelation::Widening, true),
        (&eu, &ap, ResidencyRelation::Incomparable, true),
        (&eu_us, &us_ap, ResidencyRelation::Incomparable, true),
    ];

    for (src, dst, expected_rel, expected_waiver) in cases {
        let rel = compare_residency_scope(src, dst).unwrap();
        assert_eq!(rel, expected_rel);
        assert_eq!(rel.requires_waiver(), expected_waiver);
    }

    // Empty scoped set is invalid
    let empty_scoped = BlobResidencyScope::Scoped {
        jurisdictions: BTreeSet::new(),
    };
    assert!(compare_residency_scope(&unscoped, &empty_scoped).is_err());
}

#[test]
fn spec_table_blob_migration_transition_policy_rules() {
    let unscoped = BlobResidencyScope::Unscoped;
    let eu = scoped(&["eu-west"]);
    let t_local = BlobDeduplicationTier::LocalSingleUserPlaintext;
    let t_aead = tenant_tier(7, "eu-west");

    // Plaintext -> KeyedTenantAead is valid and strictly tighter residency
    let rel = validate_transition_policy(
        BlobEncryptionProfile::Plaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        &t_local,
        &t_aead,
        &unscoped,
        &eu,
    )
    .unwrap();
    assert_eq!(rel, ResidencyRelation::StrictlyTighter);

    // Zero target encryption epoch rejected
    let zero_ep = validate_transition_policy(
        BlobEncryptionProfile::Plaintext,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 0 },
        &t_local,
        &t_aead,
        &unscoped,
        &eu,
    )
    .unwrap_err();
    assert_eq!(zero_ep, BlobMigrationError::ZeroEncryptionEpoch);
    assert_eq!(zero_ep.class(), "policy");

    // Confidentiality downgrade rejected
    let downgrade = validate_transition_policy(
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        BlobEncryptionProfile::Plaintext,
        &t_aead,
        &t_local,
        &eu,
        &unscoped,
    )
    .unwrap_err();
    assert!(matches!(
        downgrade,
        BlobMigrationError::ConfidentialityDowngrade { .. }
    ));
    assert_eq!(downgrade.class(), "policy");

    // Epoch regression rejected
    let reg = validate_transition_policy(
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 3 },
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        &t_aead,
        &t_aead,
        &eu,
        &eu,
    )
    .unwrap_err();
    assert_eq!(
        reg,
        BlobMigrationError::EpochRegression {
            source_epoch: 3,
            target_epoch: 2
        }
    );

    // Same epoch + unchanged tier and residency rejected
    let non_mono = validate_transition_policy(
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 3 },
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 3 },
        &t_aead,
        &t_aead,
        &eu,
        &eu,
    )
    .unwrap_err();
    assert_eq!(
        non_mono,
        BlobMigrationError::EpochNotMonotonic {
            source_epoch: 3,
            target_epoch: 3
        }
    );

    // Plaintext -> Plaintext no-op rejected
    let noop = validate_transition_policy(
        BlobEncryptionProfile::Plaintext,
        BlobEncryptionProfile::Plaintext,
        &t_local,
        &t_local,
        &unscoped,
        &unscoped,
    )
    .unwrap_err();
    assert_eq!(noop, BlobMigrationError::NoOpMigration);
}

#[test]
fn spec_table_blob_migration_seal_open_reencrypt_and_coaf_isolation() {
    // Zero key material rejected
    let zk1 = BlobKeyMaterial::keyed_tenant_aead(1, 1, [0u8; 32]).unwrap_err();
    assert_eq!(zk1, BlobMigrationError::ZeroKeyMaterial);
    assert_eq!(zk1.class(), "crypto");
    assert_eq!(
        BlobKeyMaterial::group_e2ee([1u8; 32], 1, [0u8; 32]).unwrap_err(),
        BlobMigrationError::ZeroKeyMaterial
    );
    assert!(BlobKeyMaterial::plaintext().is_plaintext());

    let logical_id = LogicalBlobId::new([0x42; 32]);
    let eu = scoped(&["eu-west"]);
    let t1 = tenant_tier(10, "eu-west");
    let t2 = tenant_tier(11, "eu-west");
    let k1 = BlobKeyMaterial::keyed_tenant_aead(10, 1, [0x77; 32]).unwrap();
    let k1_ep2 = BlobKeyMaterial::keyed_tenant_aead(10, 2, [0x88; 32]).unwrap();
    let k2_same_raw = BlobKeyMaterial::keyed_tenant_aead(11, 1, [0x77; 32]).unwrap();

    let ctx1 = BlobSealContext {
        logical_id,
        media_type: "application/octet-stream",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        tier: &t1,
        residency_scope: &eu,
    };
    let ctx2 = BlobSealContext {
        logical_id,
        media_type: "application/octet-stream",
        encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        tier: &t1,
        residency_scope: &eu,
    };

    let plaintext = b"deterministic blob migration payload";
    let nonce1 = [0x01; 16];
    let nonce2 = [0x02; 16];

    // Zero plan_nonce rejected
    let zn = seal_blob_payload(plaintext, &k1, &ctx1, &[0u8; 16]).unwrap_err();
    assert_eq!(
        zn,
        BlobMigrationError::ZeroNonce {
            field: "plan_nonce"
        }
    );
    assert_eq!(zn.class(), "malformed");

    // Deterministic subkey, nonce, and sealed ciphertext
    let sub_a = derive_aead_subkey(&k1, &ctx1).unwrap();
    let sub_b = derive_aead_subkey(&k1, &ctx1).unwrap();
    assert_eq!(sub_a.as_bytes(), sub_b.as_bytes());
    let xn_a = derive_synthetic_xnonce(&k1, &ctx1, plaintext, &nonce1).unwrap();
    let xn_b = derive_synthetic_xnonce(&k1, &ctx1, plaintext, &nonce1).unwrap();
    assert_eq!(xn_a, xn_b);

    let sealed = seal_blob_payload(plaintext, &k1, &ctx1, &nonce1).unwrap();
    assert_eq!(&sealed[0..4], &SEALED_BLOB_MAGIC);
    assert_eq!(sealed[4], SEALED_BLOB_VERSION);
    assert_eq!(sealed[5], SEALED_CIPHER_XCHACHA20_POLY1305);
    assert_eq!(
        sealed.len(),
        SEALED_HEADER_LEN + plaintext.len() + POLY1305_TAG_LEN
    );
    assert_eq!(open_blob_payload(&sealed, &k1, &ctx1).unwrap(), plaintext);

    // Tampered ciphertext rejected
    let mut tampered = sealed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    let tamper_err = open_blob_payload(&tampered, &k1, &ctx1).unwrap_err();
    assert_eq!(tamper_err, BlobMigrationError::AeadDecryptionFailed);
    assert_eq!(tamper_err.class(), "crypto");

    // Re-encryption to epoch 2 preserves plaintext digest and changes ciphertext digest
    let reenc = reencrypt_blob_payload(&sealed, &k1, &ctx1, &k1_ep2, &ctx2, &nonce2).unwrap();
    assert_eq!(reenc.plaintext_byte_len, plaintext.len() as u64);
    assert_eq!(reenc.plaintext_content_id, raw_content_id(plaintext));
    assert_ne!(reenc.target_content_id, raw_content_id(&sealed));
    assert_eq!(
        open_blob_payload(&reenc.target_payload, &k1_ep2, &ctx2).unwrap(),
        plaintext
    );

    // COAF locator isolation across tenants and epochs even with identical raw key bytes
    let pt_cid = raw_content_id(plaintext);
    let loc_t1 = derive_coaf_locator(&k1, &t1, logical_id, pt_cid).unwrap();
    let loc_t2 = derive_coaf_locator(&k2_same_raw, &t2, logical_id, pt_cid).unwrap();
    let loc_ep2 = derive_coaf_locator(&k1_ep2, &t1, logical_id, pt_cid).unwrap();
    assert_ne!(loc_t1, loc_t2);
    assert_ne!(loc_t1, loc_ep2);
    assert_eq!(loc_t1.to_hex().len(), 64);
}
