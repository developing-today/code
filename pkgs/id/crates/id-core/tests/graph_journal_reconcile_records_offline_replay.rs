//! Offline-replay verification tests for `id_core::graph::journal_reconcile::records`.
//!
//! Covers canonical CBOR round-trips and fail-closed validation of
//! `WriterKeyFence`, `ArchivedBranchReceipt`, `BranchReintegrationPlan`,
//! `JournalForkResolutionPayload`, and quorum-signed `JournalForkResolution`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::WriterSetSpec;
use id_core::graph::journal_reconcile::{
    ArchivedBranchReceipt, BranchReintegrationPlan, ForkBranchSelector, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution, JournalForkResolutionPayload,
    ReconcileError, ReintegrationAction, WriterKeyFence,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::EnvelopeId;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(5);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn env_id(byte: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [byte; DIGEST_BYTES],
    ))
}

fn sample_fence(
    journal_id: EnvelopeId,
    fenced_key: [u8; 32],
    fenced_after_seq: u64,
) -> WriterKeyFence {
    WriterKeyFence {
        journal_id,
        scope_digest: [0x21; DIGEST_BYTES],
        fenced_writer_key: fenced_key,
        fenced_after_seq,
    }
}

fn sample_receipt(journal_id: EnvelopeId, archived_ids: Vec<EnvelopeId>) -> ArchivedBranchReceipt {
    ArchivedBranchReceipt {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: [0x31; DIGEST_BYTES],
        archived_branch: ForkBranchSelector::BranchB,
        archived_entry_ids: archived_ids,
        archived_branch_digest: [0x41; DIGEST_BYTES],
        archive_blob_ref: Some(env_id(0x88)),
    }
}

fn sample_payload(
    journal_id: EnvelopeId,
    fenced_key: [u8; 32],
    replacement_key: [u8; 32],
) -> JournalForkResolutionPayload {
    let archived_a = env_id(0xA1);
    let archived_b = env_id(0xA2);
    let receipt = sample_receipt(journal_id, vec![archived_a, archived_b]);
    let plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: receipt.fork_proof_digest,
        archived_branch_digest: receipt.archived_branch_digest,
        steps: vec![
            ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: archived_a,
                source_payload_digest: [0x51; DIGEST_BYTES],
                target_seq_offset: 1,
            },
            ReintegrationAction::ArchiveOnly {
                source_entry_id: archived_b,
                rationale: "superseded duplicate write on losing branch".to_owned(),
            },
        ],
    };
    let mut replacement_writers = BTreeSet::new();
    replacement_writers.insert(replacement_key);
    JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x99; 16],
        journal_id,
        fork_proof_digest: receipt.fork_proof_digest,
        common_ancestor_seq: 3,
        common_ancestor_id: env_id(0x13),
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: 5,
        surviving_head_id: env_id(0x15),
        surviving_head_chain_acc_hash: [0x61; DIGEST_BYTES],
        surviving_branch_digest: [0x71; DIGEST_BYTES],
        archived_branch_receipt: receipt,
        writer_fence: sample_fence(journal_id, fenced_key, 4),
        replacement_writer_set: Some(WriterSetSpec {
            epoch: 2,
            writers: replacement_writers,
        }),
        reintegration_plan: Some(plan),
        reason: "quorum operator reconciliation after equivocation".to_owned(),
    }
}

#[test]
fn writer_key_fence_canonical_cbor_round_trip_and_zero_scope_rejection()
-> Result<(), Box<dyn std::error::Error>> {
    let writer = key_from_seed(1);
    let fence = sample_fence(env_id(0x01), writer.verifying_key().to_bytes(), 7);
    let encoded = fence.to_canonical_cbor()?;
    let decoded = WriterKeyFence::decode_canonical(&encoded)?;
    assert_eq!(decoded, fence);
    assert_eq!(decoded.to_canonical_cbor()?, encoded);

    let mut zero_scope = fence;
    zero_scope.scope_digest = [0u8; DIGEST_BYTES];
    let err = zero_scope.validate();
    assert!(matches!(
        err,
        Err(ReconcileError::InvalidWriterFence { .. })
    ));
    Ok(())
}

#[test]
fn archived_branch_receipt_rejects_empty_and_duplicate_entries_and_hashes_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let journal_id = env_id(0x02);
    let receipt = sample_receipt(journal_id, vec![env_id(0xB1), env_id(0xB2)]);
    let cbor = receipt.to_canonical_cbor()?;
    let decoded = ArchivedBranchReceipt::decode_canonical(&cbor)?;
    assert_eq!(decoded, receipt);
    assert_eq!(decoded.receipt_digest()?, receipt.receipt_digest()?);

    let empty = sample_receipt(journal_id, Vec::new());
    assert!(matches!(
        empty.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    let dup = sample_receipt(journal_id, vec![env_id(0xB1), env_id(0xB1)]);
    assert!(matches!(
        dup.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    let mut bad_version = receipt;
    bad_version.v = JOURNAL_RECONCILE_WIRE_VERSION + 1;
    assert!(matches!(
        bad_version.validate(),
        Err(ReconcileError::UnsupportedVersion { .. })
    ));
    Ok(())
}

#[test]
fn reintegration_plan_enforces_bijection_and_contiguous_replay_offsets()
-> Result<(), Box<dyn std::error::Error>> {
    let journal_id = env_id(0x03);
    let e1 = env_id(0xC1);
    let e2 = env_id(0xC2);
    let e3 = env_id(0xC3);
    let archived = vec![e1, e2, e3];

    let valid_plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: [0x31; DIGEST_BYTES],
        archived_branch_digest: [0x41; DIGEST_BYTES],
        steps: vec![
            ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: e1,
                source_payload_digest: [0x51; DIGEST_BYTES],
                target_seq_offset: 1,
            },
            ReintegrationAction::SupersedeWithManualPayload {
                source_entry_id: e2,
                replacement_payload_digest: [0x52; DIGEST_BYTES],
                rationale: "manual conflict merge".to_owned(),
            },
            ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: e3,
                source_payload_digest: [0x53; DIGEST_BYTES],
                target_seq_offset: 2,
            },
        ],
    };
    valid_plan.validate_bijection(&archived)?;
    assert_eq!(valid_plan.replay_count(), 2);

    let cbor = valid_plan.to_canonical_cbor()?;
    let decoded = BranchReintegrationPlan::decode_canonical(&cbor)?;
    assert_eq!(decoded, valid_plan);
    assert_eq!(decoded.plan_digest()?, valid_plan.plan_digest()?);

    // Non-contiguous replay offset (1, 3) must fail closed.
    let mut gapped = valid_plan.clone();
    gapped.steps[2] = ReintegrationAction::ReplayAsSuccessor {
        source_entry_id: e3,
        source_payload_digest: [0x53; DIGEST_BYTES],
        target_seq_offset: 3,
    };
    assert!(matches!(
        gapped.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // Omitting one archived entry from the bijection must fail closed.
    assert!(matches!(
        valid_plan.validate_bijection(&[e1, e2]),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // Zero target_seq_offset must fail closed.
    let mut zero_offset = valid_plan;
    zero_offset.steps[0] = ReintegrationAction::ReplayAsSuccessor {
        source_entry_id: e1,
        source_payload_digest: [0x51; DIGEST_BYTES],
        target_seq_offset: 0,
    };
    assert!(matches!(
        zero_offset.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));
    Ok(())
}

#[test]
fn fork_resolution_sign_verify_and_canonical_cbor_round_trip_blocks_self_approval()
-> Result<(), Box<dyn std::error::Error>> {
    let equivocator = key_from_seed(10);
    let operator_a = key_from_seed(11);
    let operator_b = key_from_seed(12);
    let replacement = key_from_seed(13);

    let payload = sample_payload(
        env_id(0x04),
        equivocator.verifying_key().to_bytes(),
        replacement.verifying_key().to_bytes(),
    );

    let mut authorized = BTreeSet::new();
    authorized.insert(operator_a.verifying_key().to_bytes());
    authorized.insert(operator_b.verifying_key().to_bytes());
    authorized.insert(equivocator.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, authorized)?;

    // Two independent operators satisfy the 2-of-3 quorum and round-trip deterministically.
    let resolution =
        JournalForkResolution::sign(payload.clone(), &[&operator_b, &operator_a], &policy)?;
    let verified = resolution.verify_signatures(&policy)?;
    assert_eq!(verified.len(), 2);

    let encoded = resolution.to_canonical_cbor()?;
    let decoded = JournalForkResolution::decode_canonical(&encoded)?;
    assert_eq!(decoded, resolution);
    assert_eq!(decoded.resolution_id()?, resolution.resolution_id()?);

    // Self-approval by the fenced equivocating writer must be rejected even if in authorized_keys.
    let self_approved = JournalForkResolution::sign(payload, &[&equivocator, &operator_a], &policy);
    assert!(self_approved.is_err());
    Ok(())
}

#[test]
fn resolution_payload_rejects_zero_nonce_fenced_replacement_and_out_of_range_fence()
-> Result<(), Box<dyn std::error::Error>> {
    let equivocator = key_from_seed(20);
    let replacement = key_from_seed(21);
    let base = sample_payload(
        env_id(0x05),
        equivocator.verifying_key().to_bytes(),
        replacement.verifying_key().to_bytes(),
    );
    base.validate()?;

    let mut zero_nonce = base.clone();
    zero_nonce.resolution_nonce = [0u8; 16];
    assert!(matches!(
        zero_nonce.validate(),
        Err(ReconcileError::InvalidField {
            field: "resolution_nonce",
            ..
        })
    ));

    let mut fenced_still_present = base.clone();
    let mut bad_writers = BTreeSet::new();
    bad_writers.insert(equivocator.verifying_key().to_bytes());
    bad_writers.insert(replacement.verifying_key().to_bytes());
    fenced_still_present.replacement_writer_set = Some(WriterSetSpec {
        epoch: 2,
        writers: bad_writers,
    });
    assert!(matches!(
        fenced_still_present.validate(),
        Err(ReconcileError::FencedKeyStillAuthorized { .. })
    ));

    let mut same_branch = base.clone();
    same_branch.archived_branch_receipt.archived_branch = ForkBranchSelector::BranchA;
    assert!(matches!(
        same_branch.validate(),
        Err(ReconcileError::BranchMismatch { .. })
    ));

    let mut fence_past_head = base;
    fence_past_head.writer_fence.fenced_after_seq = 6;
    assert!(matches!(
        fence_past_head.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));
    Ok(())
}
