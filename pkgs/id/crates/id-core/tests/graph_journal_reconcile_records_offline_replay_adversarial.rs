//! Defensive offline-replay verification and tamper-rejection tests for
//! `id_core::graph::journal_reconcile::records` (Refs #10160, #12232, #3447).
//!
//! Covers:
//! - Intrinsic validation of `DivergingEntryInfo`, `SideBySideEntryDiff`,
//!   `BranchEntryDigest`, `BranchSummary`, and `AffectedGraphSummary`.
//! - Cross-field invariants and canonical CBOR round-trip / tamper rejection on
//!   `ForkInspectionReport` (version, proof digest, StrictChain contiguity,
//!   common ancestor binding, branch selector swap, overlapping branches).
//! - Fail-closed validation of `WriterKeyFence`, `ArchivedBranchReceipt`, and
//!   `BranchReintegrationPlan` (bijection, contiguous `1..=R` replay offsets).
//! - Replay-nonce, fence-window, replacement-writer-set exclusion, and quorum
//!   signature verification on `JournalForkResolutionPayload` and
//!   `JournalForkResolution`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::graph::journal::{JournalForkProof, JournalMode, WriterSetSpec};
use id_core::graph::journal_reconcile::{
    AffectedGraphSummary, ArchivedBranchReceipt, BranchEntryDigest, BranchReintegrationPlan,
    BranchSummary, DivergingEntryInfo, ForkBranchSelector, ForkInspectionReport,
    ForkResolutionPolicy, JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution,
    JournalForkResolutionPayload, PayloadKindTag, ReconcileError, ReintegrationAction,
    SideBySideEntryDiff, WriterKeyFence, compute_branch_digest, fork_proof_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(7);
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

struct ReconcileFixture {
    journal_id: EnvelopeId,
    writer: SigningKey,
    replacement: SigningKey,
    op1: SigningKey,
    op2: SigningKey,
    report: ForkInspectionReport,
    payload: JournalForkResolutionPayload,
    policy: ForkResolutionPolicy,
}

fn build_fixture() -> ReconcileFixture {
    let journal_id = env_id(0x01);
    let writer = key(1);
    let replacement = key(2);
    let op1 = key(10);
    let op2 = key(11);
    let writer_pk = writer.verifying_key().to_bytes();

    // Canonical fork proof at seq = 1 (common_ancestor_seq == 0 => common_ancestor_id == journal_id).
    let entry_a1 = env_id(0x10);
    let entry_a2 = env_id(0x11);
    let entry_b1 = env_id(0x20);
    let entry_b2 = env_id(0x21);
    let proof = JournalForkProof {
        journal_id,
        signer: writer_pk,
        seq: 1,
        entry_a: entry_a1,
        entry_b: entry_b1,
    };
    let proof_digest = fork_proof_digest(&proof).unwrap();

    let entries_a = vec![
        BranchEntryDigest {
            seq: 1,
            entry_id: entry_a1,
            signer_key: writer_pk,
            payload_digest: [0xA1; DIGEST_BYTES],
        },
        BranchEntryDigest {
            seq: 2,
            entry_id: entry_a2,
            signer_key: writer_pk,
            payload_digest: [0xA2; DIGEST_BYTES],
        },
    ];
    let entries_b = vec![
        BranchEntryDigest {
            seq: 1,
            entry_id: entry_b1,
            signer_key: writer_pk,
            payload_digest: [0xB1; DIGEST_BYTES],
        },
        BranchEntryDigest {
            seq: 2,
            entry_id: entry_b2,
            signer_key: writer_pk,
            payload_digest: [0xB2; DIGEST_BYTES],
        },
    ];

    let digest_a = compute_branch_digest(
        &journal_id,
        &proof_digest,
        ForkBranchSelector::BranchA,
        &entries_a,
    )
    .unwrap();
    let digest_b = compute_branch_digest(
        &journal_id,
        &proof_digest,
        ForkBranchSelector::BranchB,
        &entries_b,
    )
    .unwrap();

    let branch_a = BranchSummary {
        selector: ForkBranchSelector::BranchA,
        head_seq: 2,
        head_entry_id: entry_a2,
        entry_count: 2,
        branch_digest: digest_a,
        entries: entries_a,
    };
    let branch_b = BranchSummary {
        selector: ForkBranchSelector::BranchB,
        head_seq: 2,
        head_entry_id: entry_b2,
        entry_count: 2,
        branch_digest: digest_b,
        entries: entries_b,
    };

    let diffs = vec![
        SideBySideEntryDiff {
            seq: 1,
            entry_a: Some(DivergingEntryInfo {
                entry_id: entry_a1,
                seq: 1,
                signer_key: writer_pk,
                payload_kind: PayloadKindTag::InlineCbor,
                payload_digest: [0xA1; DIGEST_BYTES],
                payload_byte_len: 16,
                referenced_blob_id: None,
            }),
            entry_b: Some(DivergingEntryInfo {
                entry_id: entry_b1,
                seq: 1,
                signer_key: writer_pk,
                payload_kind: PayloadKindTag::InlineCbor,
                payload_digest: [0xB1; DIGEST_BYTES],
                payload_byte_len: 16,
                referenced_blob_id: None,
            }),
            payloads_identical: false,
        },
        SideBySideEntryDiff {
            seq: 2,
            entry_a: Some(DivergingEntryInfo {
                entry_id: entry_a2,
                seq: 2,
                signer_key: writer_pk,
                payload_kind: PayloadKindTag::BlobRef,
                payload_digest: [0xA2; DIGEST_BYTES],
                payload_byte_len: 32,
                referenced_blob_id: Some(env_id(0x50)),
            }),
            entry_b: Some(DivergingEntryInfo {
                entry_id: entry_b2,
                seq: 2,
                signer_key: writer_pk,
                payload_kind: PayloadKindTag::InlineCbor,
                payload_digest: [0xB2; DIGEST_BYTES],
                payload_byte_len: 20,
                referenced_blob_id: None,
            }),
            payloads_identical: false,
        },
    ];

    let mut signers = BTreeSet::new();
    signers.insert(writer_pk);
    let affected_summary = AffectedGraphSummary {
        total_diverging_entries: 4,
        branch_a_entry_count: 2,
        branch_b_entry_count: 2,
        distinct_payload_digests: 4,
        affected_blob_refs: vec![env_id(0x50)],
        affected_graphs: vec![LogicalGraphId::new([0x02; DIGEST_BYTES])],
        affected_signers: signers,
    };

    let report = ForkInspectionReport {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        mode: JournalMode::StrictChain,
        fork_proof: proof,
        fork_proof_digest: proof_digest,
        equivocating_writer_key: writer_pk,
        common_ancestor_seq: 0,
        common_ancestor_id: journal_id,
        branch_a,
        branch_b,
        diverging_diffs: diffs,
        affected_summary,
    };

    let receipt = ArchivedBranchReceipt {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: proof_digest,
        archived_branch: ForkBranchSelector::BranchB,
        archived_entry_ids: vec![entry_b1, entry_b2],
        archived_branch_digest: digest_b,
        archive_blob_ref: Some(env_id(0x60)),
    };

    let plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id,
        fork_proof_digest: proof_digest,
        archived_branch_digest: digest_b,
        steps: vec![
            ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: entry_b1,
                source_payload_digest: [0xB1; DIGEST_BYTES],
                target_seq_offset: 1,
            },
            ReintegrationAction::ArchiveOnly {
                source_entry_id: entry_b2,
                rationale: "superseded during offline reconciliation".to_owned(),
            },
        ],
    };

    let fence = WriterKeyFence {
        journal_id,
        scope_digest: [0x77; DIGEST_BYTES],
        fenced_writer_key: writer_pk,
        fenced_after_seq: 2,
    };

    let mut replacement_writers = BTreeSet::new();
    replacement_writers.insert(replacement.verifying_key().to_bytes());
    let replacement_ws = WriterSetSpec {
        epoch: 1,
        writers: replacement_writers,
    };

    let payload = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x42; 16],
        journal_id,
        fork_proof_digest: proof_digest,
        common_ancestor_seq: 0,
        common_ancestor_id: journal_id,
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: 2,
        surviving_head_id: entry_a2,
        surviving_head_chain_acc_hash: [0xCC; DIGEST_BYTES],
        surviving_branch_digest: digest_a,
        archived_branch_receipt: receipt,
        writer_fence: fence,
        replacement_writer_set: Some(replacement_ws),
        reintegration_plan: Some(plan),
        reason: "select branch_a and fence equivocating writer".to_owned(),
    };

    let mut approvers = BTreeSet::new();
    approvers.insert(op1.verifying_key().to_bytes());
    approvers.insert(op2.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, approvers).unwrap();

    ReconcileFixture {
        journal_id,
        writer,
        replacement,
        op1,
        op2,
        report,
        payload,
        policy,
    }
}

#[test]
fn diverging_entry_and_diff_reject_inconsistent_blob_refs_and_lies() {
    let f = build_fixture();
    let writer_pk = f.writer.verifying_key().to_bytes();

    // BlobRef without referenced_blob_id is refused.
    let missing_blob = DivergingEntryInfo {
        entry_id: env_id(0x31),
        seq: 1,
        signer_key: writer_pk,
        payload_kind: PayloadKindTag::BlobRef,
        payload_digest: [0x31; DIGEST_BYTES],
        payload_byte_len: 32,
        referenced_blob_id: None,
    };
    assert!(matches!(
        missing_blob.validate(),
        Err(ReconcileError::InvalidField {
            field: "diverging_entry.referenced_blob_id",
            ..
        })
    ));

    // InlineCbor with Some(referenced_blob_id) is refused.
    let spurious_blob = DivergingEntryInfo {
        entry_id: env_id(0x32),
        seq: 1,
        signer_key: writer_pk,
        payload_kind: PayloadKindTag::InlineCbor,
        payload_digest: [0x32; DIGEST_BYTES],
        payload_byte_len: 16,
        referenced_blob_id: Some(env_id(0x55)),
    };
    assert!(matches!(
        spurious_blob.validate(),
        Err(ReconcileError::InvalidField {
            field: "diverging_entry.referenced_blob_id",
            ..
        })
    ));

    // SideBySideEntryDiff lying that differing payloads are identical is refused.
    let mut bad_diff = f.report.diverging_diffs[0].clone();
    bad_diff.payloads_identical = true;
    assert!(matches!(
        bad_diff.validate(),
        Err(ReconcileError::InvalidField {
            field: "diverging_diff.payloads_identical",
            ..
        })
    ));

    // SideBySideEntryDiff with both entries None is refused.
    let empty_diff = SideBySideEntryDiff {
        seq: 1,
        entry_a: None,
        entry_b: None,
        payloads_identical: false,
    };
    assert!(matches!(
        empty_diff.validate(),
        Err(ReconcileError::InvalidField {
            field: "diverging_diff",
            ..
        })
    ));
}

#[test]
fn fork_inspection_report_round_trips_and_rejects_tampering_and_overlap() {
    let f = build_fixture();
    f.report.validate().unwrap();
    let cbor = f.report.to_canonical_cbor().unwrap();
    let decoded = ForkInspectionReport::decode_canonical(&cbor).unwrap();
    assert_eq!(decoded, f.report);
    assert_eq!(
        decoded.report_digest().unwrap(),
        f.report.report_digest().unwrap()
    );

    // Unsupported wire version.
    let mut bad_v = f.report.clone();
    bad_v.v = JOURNAL_RECONCILE_WIRE_VERSION + 1;
    assert!(matches!(
        bad_v.validate(),
        Err(ReconcileError::UnsupportedVersion { .. })
    ));

    // Tampered fork_proof_digest.
    let mut bad_pd = f.report.clone();
    bad_pd.fork_proof_digest[0] ^= 0xFF;
    assert!(matches!(
        bad_pd.validate(),
        Err(ReconcileError::ForkProofMismatch { .. })
    ));

    // Common ancestor seq == 0 with non-journal common_ancestor_id.
    let mut bad_anc = f.report.clone();
    bad_anc.common_ancestor_id = env_id(0x99);
    assert!(matches!(
        bad_anc.validate(),
        Err(ReconcileError::InvalidField {
            field: "report.common_ancestor_id",
            ..
        })
    ));

    // Tampered branch_digest fails BranchMismatch.
    let mut bad_bd = f.report.clone();
    bad_bd.branch_a.branch_digest[0] ^= 0x01;
    assert!(matches!(
        bad_bd.validate(),
        Err(ReconcileError::BranchMismatch { .. })
    ));

    // Overlapping entry ID across Branch A and Branch B fails OverlappingBranches.
    let mut overlap = f.report.clone();
    overlap.branch_b.entries[1].entry_id = overlap.branch_a.entries[1].entry_id;
    overlap.branch_b.head_entry_id = overlap.branch_a.entries[1].entry_id;
    overlap.branch_b.branch_digest = compute_branch_digest(
        &overlap.journal_id,
        &overlap.fork_proof_digest,
        ForkBranchSelector::BranchB,
        &overlap.branch_b.entries,
    )
    .unwrap();
    assert!(matches!(
        overlap.validate(),
        Err(ReconcileError::OverlappingBranches { .. })
    ));

    // Unsorted affected_blob_refs fails validation.
    let mut bad_summary = f.report.affected_summary.clone();
    bad_summary.affected_blob_refs = vec![env_id(0x52), env_id(0x51)];
    assert!(matches!(
        bad_summary.validate(),
        Err(ReconcileError::InvalidField {
            field: "affected_summary.affected_blob_refs",
            ..
        })
    ));
}

#[test]
fn writer_fence_receipt_and_reintegration_plan_enforce_bijection_and_offsets() {
    let f = build_fixture();

    // WriterKeyFence round-trip + zero scope_digest rejection.
    let fence_cbor = f.payload.writer_fence.to_canonical_cbor().unwrap();
    assert_eq!(
        WriterKeyFence::decode_canonical(&fence_cbor).unwrap(),
        f.payload.writer_fence
    );
    let mut zero_scope = f.payload.writer_fence.clone();
    zero_scope.scope_digest = [0u8; DIGEST_BYTES];
    assert!(matches!(
        zero_scope.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    // ArchivedBranchReceipt round-trip + duplicate entry ID rejection.
    let rec_cbor = f
        .payload
        .archived_branch_receipt
        .to_canonical_cbor()
        .unwrap();
    assert_eq!(
        ArchivedBranchReceipt::decode_canonical(&rec_cbor).unwrap(),
        f.payload.archived_branch_receipt
    );
    let mut dup_rec = f.payload.archived_branch_receipt.clone();
    dup_rec.archived_entry_ids[1] = dup_rec.archived_entry_ids[0];
    assert!(matches!(
        dup_rec.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // BranchReintegrationPlan round-trip + non-contiguous target_seq_offset rejection.
    let plan = f.payload.reintegration_plan.as_ref().unwrap();
    let plan_cbor = plan.to_canonical_cbor().unwrap();
    assert_eq!(
        BranchReintegrationPlan::decode_canonical(&plan_cbor).unwrap(),
        *plan
    );
    plan.validate_bijection(&f.payload.archived_branch_receipt.archived_entry_ids)
        .unwrap();

    // Silent drop of one archived entry fails bijection.
    let mut dropped = plan.clone();
    dropped.steps.pop();
    assert!(matches!(
        dropped.validate_bijection(&f.payload.archived_branch_receipt.archived_entry_ids),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // Gap in ReplayAsSuccessor target_seq_offset (offset 2 without offset 1) fails validate.
    let mut gapped = plan.clone();
    gapped.steps[0] = ReintegrationAction::ReplayAsSuccessor {
        source_entry_id: f.payload.archived_branch_receipt.archived_entry_ids[0],
        source_payload_digest: [0xB1; DIGEST_BYTES],
        target_seq_offset: 2,
    };
    assert!(matches!(
        gapped.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));
}

#[test]
fn fork_resolution_rejects_zero_nonce_fenced_replacement_and_self_approval() {
    let f = build_fixture();

    // 1. Valid 2-of-2 quorum signing, canonical CBOR round-trip, and verification.
    let signed =
        JournalForkResolution::sign(f.payload.clone(), &[&f.op1, &f.op2], &f.policy).unwrap();
    let cbor = signed.to_canonical_cbor().unwrap();
    let decoded = JournalForkResolution::decode_canonical(&cbor).unwrap();
    assert_eq!(decoded, signed);
    let verified = decoded.verify_signatures(&f.policy).unwrap();
    assert_eq!(verified.len(), 2);
    assert_eq!(
        decoded.resolution_id().unwrap(),
        signed.resolution_id().unwrap()
    );

    // 2. Zero resolution_nonce (replay-uniqueness bypass) is refused.
    let mut zero_nonce = f.payload.clone();
    zero_nonce.resolution_nonce = [0u8; 16];
    assert!(matches!(
        zero_nonce.validate(),
        Err(ReconcileError::InvalidField {
            field: "resolution_nonce",
            ..
        })
    ));

    // 3. Replacement writer set still authorizing fenced_writer_key is refused.
    let mut leaky_ws = f.payload.clone();
    leaky_ws
        .replacement_writer_set
        .as_mut()
        .unwrap()
        .writers
        .insert(f.writer.verifying_key().to_bytes());
    assert!(matches!(
        leaky_ws.validate(),
        Err(ReconcileError::FencedKeyStillAuthorized { .. })
    ));

    // 4. Writer fence cutoff beyond surviving_head_seq is refused.
    let mut bad_cutoff = f.payload.clone();
    bad_cutoff.writer_fence.fenced_after_seq = bad_cutoff.surviving_head_seq + 1;
    assert!(matches!(
        bad_cutoff.validate(),
        Err(ReconcileError::InvalidWriterFence { .. })
    ));

    // 5. Archived branch matching surviving_branch (instead of opposite) is refused.
    let mut same_branch = f.payload.clone();
    same_branch.archived_branch_receipt.archived_branch = same_branch.surviving_branch;
    assert!(matches!(
        same_branch.validate(),
        Err(ReconcileError::BranchMismatch { .. })
    ));

    // 6. Equivocating writer attempting to self-approve fails EquivocatingSignerForbidden.
    let mut self_policy_keys = BTreeSet::new();
    self_policy_keys.insert(f.writer.verifying_key().to_bytes());
    self_policy_keys.insert(f.op1.verifying_key().to_bytes());
    let self_policy = ForkResolutionPolicy::operator_quorum(2, self_policy_keys).unwrap();
    assert!(matches!(
        JournalForkResolution::sign(f.payload.clone(), &[&f.writer, &f.op1], &self_policy),
        Err(ReconcileError::EquivocatingSignerForbidden)
    ));

    // 7. Tampering with payload reason after signing invalidates quorum signatures.
    let mut tampered = signed;
    tampered.payload.reason = "tampered post-signature reason".to_owned();
    assert!(matches!(
        tampered.verify_signatures(&f.policy),
        Err(ReconcileError::InvalidSignature { .. })
    ));

    // Touch unused fixture fields so all fields remain exercised.
    assert_eq!(f.journal_id, tampered.payload.journal_id);
    assert_ne!(
        f.replacement.verifying_key().to_bytes(),
        f.writer.verifying_key().to_bytes()
    );
}
