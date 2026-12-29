//! Offline-replay adversarial tests for `id_core::graph::blob_migration::records`
//! (`Refs #6487`, `IDEA-0654`, `IDEA-0450`).
//!
//! Covers fail-closed offline verification of signed [`BlobMigrationPlan`] and
//! [`BlobMigrationReceipt`] canonical CBOR wire records:
//! - Strict Ed25519 signature verification, `#6487` key-mismatch rejection,
//!   small-order torsion public key rejection, and single-bit tamper rejection
//! - Non-zero `plan_nonce`, wire version `v == 1`, and bounded control-free
//!   `reason` validation
//! - Confidentiality downgrade, epoch regression, non-monotonic rotation, and
//!   no-op migration refusal
//! - Residency partial-order lattice (`Equal`, `StrictlyTighter`, `Widening`,
//!   `Incomparable`) and mandatory `waiver_id` enforcement on receipts
//! - Receipt lineage distinctness (`source_object_id != target_object_id`),
//!   encrypted framing overhead (`SEALED_HEADER_LEN + POLY1305_TAG_LEN`),
//!   unchanged ciphertext refusal, and payload ceiling enforcement
//! - Closed canonical CBOR round-trip determinism, trailing-byte rejection,
//!   and domain-separated `MigrationPlanId` / `MigrationReceiptId` stability

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::blob_migration::{
    BLOB_MIGRATION_WIRE_VERSION, BlobMigrationError, BlobMigrationPlan, BlobMigrationPlanPayload,
    BlobMigrationReceipt, BlobMigrationReceiptPayload, MigrationPlanId, POLY1305_TAG_LEN,
    ResidencyRelation, SEALED_HEADER_LEN, WaiverId,
};
use id_core::graph::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
    MAX_BLOB_BYTE_LEN,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn raw_cid(fill: u8) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, [fill; 32])
}

fn raw_env_id(fill: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(raw_cid(fill))
}

fn scoped(labels: &[&str]) -> BlobResidencyScope {
    let mut jurisdictions = BTreeSet::new();
    for label in labels {
        jurisdictions.insert((*label).to_owned());
    }
    BlobResidencyScope::Scoped { jurisdictions }
}

fn tenant_tier(tenant_id: u64, jurisdiction: &str) -> BlobDeduplicationTier {
    BlobDeduplicationTier::MultiTenantPartitionedAead {
        tenant_id,
        jurisdiction: jurisdiction.to_owned(),
    }
}

fn signing_key(seed_byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed_byte; 32])
}

fn sample_rotation_plan_payload(operator_key: &SigningKey) -> BlobMigrationPlanPayload {
    BlobMigrationPlanPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_nonce: [0xA5; 16],
        logical_id: LogicalBlobId::new([0x11; 32]),
        source_object_id: raw_env_id(0x21),
        source_content_id: raw_cid(0x31),
        source_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        source_tier: tenant_tier(42, "eu-west"),
        target_tier: tenant_tier(42, "eu-west"),
        source_residency: scoped(&["eu-west"]),
        target_residency: scoped(&["eu-west"]),
        operator_pk: operator_key.verifying_key().to_bytes(),
        reason: "quarterly-key-rotation".to_owned(),
    }
}

fn sample_encrypted_receipt_payload(
    plan_id: MigrationPlanId,
    executor_key: &SigningKey,
) -> BlobMigrationReceiptPayload {
    let overhead = u64::try_from(SEALED_HEADER_LEN + POLY1305_TAG_LEN).unwrap();
    let plaintext_len = 4096u64;
    BlobMigrationReceiptPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_id,
        logical_id: LogicalBlobId::new([0x11; 32]),
        source_object_id: raw_env_id(0x21),
        target_object_id: raw_env_id(0x22),
        source_content_id: raw_cid(0x31),
        target_content_id: raw_cid(0x32),
        plaintext_content_id: raw_cid(0x41),
        plaintext_byte_len: plaintext_len,
        target_byte_len: plaintext_len + overhead,
        source_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 },
        source_tier: tenant_tier(42, "eu-west"),
        target_tier: tenant_tier(42, "eu-west"),
        source_residency: scoped(&["eu-west"]),
        target_residency: scoped(&["eu-west"]),
        waiver_id: None,
        succeeds_edge_digest: [0x55; 32],
        executor_pk: executor_key.verifying_key().to_bytes(),
    }
}

#[test]
fn offline_replay_plan_roundtrip_id_stability_and_single_bit_tamper_rejection() {
    let op_key = signing_key(0x17);
    let payload = sample_rotation_plan_payload(&op_key);
    let plan = BlobMigrationPlan::sign(payload, &op_key).expect("valid plan must sign");

    assert_eq!(plan.verify().unwrap(), ResidencyRelation::Equal);
    assert!(!plan.requires_residency_waiver().unwrap());

    let encoded = plan.to_canonical_cbor().unwrap();
    let decoded = BlobMigrationPlan::decode_and_verify(&encoded).unwrap();
    assert_eq!(decoded, plan);
    assert_eq!(decoded.plan_id().unwrap(), plan.plan_id().unwrap());

    // Single-bit signature flip must fail closed.
    let mut bad_sig = plan.clone();
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(bad_sig.verify(), Err(BlobMigrationError::InvalidSignature));

    // Mutating any signed payload field (e.g., plan_nonce) after signing must fail closed.
    let mut tampered_payload = plan.clone();
    tampered_payload.payload.plan_nonce[15] ^= 0x01;
    assert_eq!(
        tampered_payload.verify(),
        Err(BlobMigrationError::InvalidSignature)
    );

    // Trailing garbage bytes on canonical CBOR wire input must fail closed.
    let mut trailing = encoded.clone();
    trailing.push(0x00);
    assert!(matches!(
        BlobMigrationPlan::decode_and_verify(&trailing),
        Err(BlobMigrationError::Cbor(_))
    ));
}

#[test]
fn offline_replay_plan_rejects_key_mismatch_and_small_order_torsion_keys() {
    let op_key = signing_key(0x21);
    let wrong_key = signing_key(0x22);
    let payload = sample_rotation_plan_payload(&op_key);

    // Signing with a different key than payload.operator_pk must fail closed (#6487).
    assert_eq!(
        BlobMigrationPlan::sign(payload.clone(), &wrong_key),
        Err(BlobMigrationError::KeyMismatch {
            field: "operator_pk",
        })
    );

    // Ed25519 identity point (order-1 small-order key) must fail closed in validate().
    let mut identity_pk = [0u8; 32];
    identity_pk[0] = 0x01;
    let mut weak_payload = payload;
    weak_payload.operator_pk = identity_pk;
    assert!(matches!(
        weak_payload.validate(),
        Err(BlobMigrationError::WeakKey {
            field: "operator_pk",
        })
    ));
}

#[test]
fn offline_replay_plan_rejects_zero_nonce_bad_version_and_invalid_reason() {
    let op_key = signing_key(0x31);

    let mut zero_nonce = sample_rotation_plan_payload(&op_key);
    zero_nonce.plan_nonce = [0u8; 16];
    assert_eq!(
        zero_nonce.validate(),
        Err(BlobMigrationError::ZeroNonce {
            field: "plan_nonce",
        })
    );

    let mut bad_version = sample_rotation_plan_payload(&op_key);
    bad_version.v = BLOB_MIGRATION_WIRE_VERSION + 1;
    assert_eq!(
        bad_version.validate(),
        Err(BlobMigrationError::UnsupportedVersion {
            found: BLOB_MIGRATION_WIRE_VERSION + 1,
        })
    );

    let mut empty_reason = sample_rotation_plan_payload(&op_key);
    empty_reason.reason = String::new();
    assert!(matches!(
        empty_reason.validate(),
        Err(BlobMigrationError::InvalidField {
            field: "reason",
            ..
        })
    ));

    let mut ctrl_reason = sample_rotation_plan_payload(&op_key);
    ctrl_reason.reason = "rotate\tkey".to_owned();
    assert!(matches!(
        ctrl_reason.validate(),
        Err(BlobMigrationError::InvalidField {
            field: "reason",
            ..
        })
    ));
}

#[test]
fn offline_replay_plan_refuses_downgrade_epoch_regression_and_noop() {
    let op_key = signing_key(0x41);

    // Confidentiality downgrade: KeyedTenantAead -> Plaintext.
    let mut downgrade = sample_rotation_plan_payload(&op_key);
    downgrade.target_encryption = BlobEncryptionProfile::Plaintext;
    downgrade.target_tier = BlobDeduplicationTier::LocalSingleUserPlaintext;
    assert!(matches!(
        downgrade.validate(),
        Err(BlobMigrationError::ConfidentialityDowngrade { .. })
    ));

    // Epoch regression: epoch 2 -> epoch 1.
    let mut regression = sample_rotation_plan_payload(&op_key);
    regression.source_encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 2 };
    regression.target_encryption = BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 };
    assert_eq!(
        regression.validate(),
        Err(BlobMigrationError::EpochRegression {
            source_epoch: 2,
            target_epoch: 1,
        })
    );

    // No-op migration: identical encryption, tier, and residency.
    let mut noop = sample_rotation_plan_payload(&op_key);
    noop.target_encryption = noop.source_encryption;
    assert_eq!(noop.validate(), Err(BlobMigrationError::NoOpMigration));
}

#[test]
fn offline_replay_residency_lattice_enforces_waiver_on_widening_and_incomparable() {
    let op_key = signing_key(0x51);
    let exec_key = signing_key(0x52);

    // Widening: {eu-west} -> {eu-west, us-east} requires waiver.
    let mut widening_plan = sample_rotation_plan_payload(&op_key);
    widening_plan.target_residency = scoped(&["eu-west", "us-east"]);
    let signed_widening = BlobMigrationPlan::sign(widening_plan, &op_key).unwrap();
    assert_eq!(
        signed_widening.residency_relation().unwrap(),
        ResidencyRelation::Widening
    );
    assert!(signed_widening.requires_residency_waiver().unwrap());

    // Receipt for a widening migration WITHOUT waiver_id must fail closed.
    let mut receipt_no_waiver =
        sample_encrypted_receipt_payload(signed_widening.plan_id().unwrap(), &exec_key);
    receipt_no_waiver.target_residency = scoped(&["eu-west", "us-east"]);
    receipt_no_waiver.waiver_id = None;
    assert_eq!(
        receipt_no_waiver.validate(),
        Err(BlobMigrationError::ResidencyWideningRequiresWaiver {
            relation: ResidencyRelation::Widening,
        })
    );

    // Supplying a WaiverId satisfies receipt structural validation and signs cleanly.
    receipt_no_waiver.waiver_id = Some(WaiverId::new([0x77; 32]));
    let signed_receipt = BlobMigrationReceipt::sign(receipt_no_waiver, &exec_key).unwrap();
    signed_receipt.verify().unwrap();

    // Incomparable: {eu-west} -> {us-east} also requires waiver.
    let mut incomparable_receipt =
        sample_encrypted_receipt_payload(signed_widening.plan_id().unwrap(), &exec_key);
    incomparable_receipt.target_tier = tenant_tier(42, "us-east");
    incomparable_receipt.target_residency = scoped(&["us-east"]);
    incomparable_receipt.waiver_id = None;
    assert_eq!(
        incomparable_receipt.validate(),
        Err(BlobMigrationError::ResidencyWideningRequiresWaiver {
            relation: ResidencyRelation::Incomparable,
        })
    );
}

#[test]
fn offline_replay_receipt_rejects_self_lineage_unchanged_ciphertext_and_bad_framing() {
    let op_key = signing_key(0x61);
    let exec_key = signing_key(0x62);
    let plan = BlobMigrationPlan::sign(sample_rotation_plan_payload(&op_key), &op_key).unwrap();
    let plan_id = plan.plan_id().unwrap();

    // Self-lineage: source_object_id == target_object_id must fail closed.
    let mut self_lineage = sample_encrypted_receipt_payload(plan_id, &exec_key);
    self_lineage.target_object_id = self_lineage.source_object_id;
    assert!(matches!(
        self_lineage.validate(),
        Err(BlobMigrationError::LineageVerificationFailed { .. })
    ));

    // Unchanged ciphertext digest on encrypted migration must fail closed.
    let mut same_ct = sample_encrypted_receipt_payload(plan_id, &exec_key);
    same_ct.target_content_id = same_ct.source_content_id;
    assert_eq!(
        same_ct.validate(),
        Err(BlobMigrationError::CiphertextUnchanged)
    );

    // Wrong AEAD framing overhead (off by 1 byte) must fail closed.
    let mut bad_len = sample_encrypted_receipt_payload(plan_id, &exec_key);
    bad_len.target_byte_len -= 1;
    assert_eq!(
        bad_len.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );

    // Exceeding MAX_BLOB_BYTE_LEN ceiling must fail closed.
    let mut oversized = sample_encrypted_receipt_payload(plan_id, &exec_key);
    oversized.target_byte_len = MAX_BLOB_BYTE_LEN + 1;
    assert_eq!(
        oversized.validate(),
        Err(BlobMigrationError::PayloadTooLarge {
            byte_len: MAX_BLOB_BYTE_LEN + 1,
        })
    );
}

#[test]
fn offline_replay_receipt_roundtrip_id_stability_and_tamper_rejection() {
    let op_key = signing_key(0x71);
    let exec_key = signing_key(0x72);
    let wrong_exec = signing_key(0x73);
    let plan = BlobMigrationPlan::sign(sample_rotation_plan_payload(&op_key), &op_key).unwrap();
    let payload = sample_encrypted_receipt_payload(plan.plan_id().unwrap(), &exec_key);

    // Executor key mismatch must fail closed at sign time (#6487).
    assert_eq!(
        BlobMigrationReceipt::sign(payload.clone(), &wrong_exec),
        Err(BlobMigrationError::KeyMismatch {
            field: "executor_pk",
        })
    );

    let receipt = BlobMigrationReceipt::sign(payload, &exec_key).unwrap();
    let encoded = receipt.to_canonical_cbor().unwrap();
    let decoded = BlobMigrationReceipt::decode_and_verify(&encoded).unwrap();
    assert_eq!(decoded, receipt);
    assert_eq!(decoded.receipt_id().unwrap(), receipt.receipt_id().unwrap());

    // Tampering with succeeds_edge_digest after signing invalidates the signature.
    let mut tampered = receipt.clone();
    tampered.payload.succeeds_edge_digest[0] ^= 0xFF;
    assert_eq!(tampered.verify(), Err(BlobMigrationError::InvalidSignature));

    // Replaying a signed plan's CBOR bytes into receipt decoding must fail closed.
    let plan_cbor = plan.to_canonical_cbor().unwrap();
    assert!(BlobMigrationReceipt::decode_and_verify(&plan_cbor).is_err());
}

#[test]
fn offline_replay_plaintext_to_encrypted_receipt_rejects_plaintext_digest_mismatch() {
    let op_key = signing_key(0x81);
    let exec_key = signing_key(0x82);
    let overhead = u64::try_from(SEALED_HEADER_LEN + POLY1305_TAG_LEN).unwrap();

    let plan_payload = BlobMigrationPlanPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_nonce: [0x5A; 16],
        logical_id: LogicalBlobId::new([0x91; 32]),
        source_object_id: raw_env_id(0x92),
        source_content_id: raw_cid(0x93),
        source_encryption: BlobEncryptionProfile::Plaintext,
        target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
        target_tier: tenant_tier(99, "eu-west"),
        source_residency: BlobResidencyScope::Unscoped,
        target_residency: scoped(&["eu-west"]),
        operator_pk: op_key.verifying_key().to_bytes(),
        reason: "promote-plaintext-to-aead".to_owned(),
    };
    let plan = BlobMigrationPlan::sign(plan_payload, &op_key).unwrap();
    assert_eq!(
        plan.residency_relation().unwrap(),
        ResidencyRelation::StrictlyTighter
    );
    assert!(!plan.requires_residency_waiver().unwrap());

    // For a Plaintext source, plaintext_content_id MUST equal source_content_id.
    let mut bad_receipt = BlobMigrationReceiptPayload {
        v: BLOB_MIGRATION_WIRE_VERSION,
        plan_id: plan.plan_id().unwrap(),
        logical_id: LogicalBlobId::new([0x91; 32]),
        source_object_id: raw_env_id(0x92),
        target_object_id: raw_env_id(0x94),
        source_content_id: raw_cid(0x93),
        target_content_id: raw_cid(0x95),
        plaintext_content_id: raw_cid(0x99), // Mismatch!
        plaintext_byte_len: 1024,
        target_byte_len: 1024 + overhead,
        source_encryption: BlobEncryptionProfile::Plaintext,
        target_encryption: BlobEncryptionProfile::KeyedTenantAead { key_epoch: 1 },
        source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
        target_tier: tenant_tier(99, "eu-west"),
        source_residency: BlobResidencyScope::Unscoped,
        target_residency: scoped(&["eu-west"]),
        waiver_id: None,
        succeeds_edge_digest: [0x96; 32],
        executor_pk: exec_key.verifying_key().to_bytes(),
    };
    assert_eq!(
        bad_receipt.validate(),
        Err(BlobMigrationError::PlaintextHashMismatch)
    );

    bad_receipt.plaintext_content_id = raw_cid(0x93);
    let good_receipt = BlobMigrationReceipt::sign(bad_receipt, &exec_key).unwrap();
    good_receipt.verify().unwrap();
}
