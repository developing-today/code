//! Defensive offline-replay verification tests for `id_core::graph::journal_reconcile::verify`.
//!
//! Covers canonical fork inspection, writer-key fencing (`evaluate_fenced_entry`),
//! self-approval rejection by the equivocating signer, bijective reintegration-plan
//! tamper detection, and cross-journal resolution splicing (`IDEA-0656`, `#10160`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalEntry, JournalForkProof, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalEntry, OpenedJournalGenesis, WriterSetSpec,
    advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_reconcile::{
    BranchReintegrationPlan, FencedEntryDecision, ForkBranchSelector, ForkInspectionReport,
    ForkResolutionPolicy, JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution,
    JournalForkResolutionPayload, ReconcileError, ReintegrationAction, WriterKeyFence,
    build_archived_branch_receipt, evaluate_fenced_entry, inspect_fork, journal_scope_digest,
    verify_fork_resolution,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(43).wrapping_add(5);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5C;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn make_genesis(writers_list: &[&SigningKey], scope_tag: &str) -> OpenedJournalGenesis {
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let genesis = JournalGenesis {
        scope: JournalScope::User {
            account_id: "acct-offline".to_owned(),
            app_id: scope_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x24; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 10,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    };
    genesis
        .sign(graph_id(1), "test/genesis", "owner", writers_list[0])
        .unwrap()
}

fn sign_inline_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: Vec<EnvelopeId>,
    tag: &str,
) -> OpenedJournalEntry {
    let bytes = encode_canonical(&Value::Text(tag.to_owned())).unwrap();
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev,
        skip_prev: None,
        writer_set_epoch: 0,
        payload: JournalPayload::InlineCbor(bytes),
    }
    .sign(graph_id(2), "test/entry", "writer", writer)
    .unwrap()
}

struct ForkFixture {
    genesis: OpenedJournalGenesis,
    writer: SigningKey,
    replacement: SigningKey,
    op1: SigningKey,
    op2: SigningKey,
    prefix: Vec<OpenedJournalEntry>,
    common_ancestor_acc: [u8; DIGEST_BYTES],
    proof: JournalForkProof,
    branch_a: Vec<OpenedJournalEntry>,
    branch_b: Vec<OpenedJournalEntry>,
    report: ForkInspectionReport,
    policy: ForkResolutionPolicy,
}

fn build_fixture(scope_tag: &str) -> ForkFixture {
    let writer = key_from_seed(1);
    let replacement = key_from_seed(2);
    let op1 = key_from_seed(10);
    let op2 = key_from_seed(11);
    let genesis = make_genesis(&[&writer], scope_tag);

    let mut prefix = Vec::with_capacity(2);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=2u64 {
        let e = sign_inline_entry(&genesis, &writer, seq, vec![prev], &format!("p-{seq}"));
        acc = advance_chain_acc(&acc, &e.id);
        prev = e.id;
        prefix.push(e);
    }

    let left = sign_inline_entry(&genesis, &writer, 3, vec![prev], "fork-left");
    let right = sign_inline_entry(&genesis, &writer, 3, vec![prev], "fork-right");
    let proof = JournalForkProof::canonical(
        genesis.id,
        writer.verifying_key().to_bytes(),
        3,
        left.id,
        right.id,
    );
    let (root_a, root_b) = if left.id == proof.entry_a {
        (left, right)
    } else {
        (right, left)
    };
    let a2 = sign_inline_entry(&genesis, &writer, 4, vec![root_a.id], "a-2");
    let b2 = sign_inline_entry(&genesis, &writer, 4, vec![root_b.id], "b-2");
    let branch_a = vec![root_a, a2];
    let branch_b = vec![root_b, b2];
    let report = inspect_fork(&genesis, &proof, &branch_a, &branch_b).unwrap();

    let mut ops = BTreeSet::new();
    ops.insert(op1.verifying_key().to_bytes());
    ops.insert(op2.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, ops).unwrap();

    ForkFixture {
        genesis,
        writer,
        replacement,
        op1,
        op2,
        prefix,
        common_ancestor_acc: acc,
        proof,
        branch_a,
        branch_b,
        report,
        policy,
    }
}

fn build_resolution_payload(
    fx: &ForkFixture,
    surviving_branch: ForkBranchSelector,
    with_plan: bool,
) -> JournalForkResolutionPayload {
    let surviving = fx.report.branch(surviving_branch);
    let surviving_acc = surviving
        .entries
        .iter()
        .fold(fx.common_ancestor_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let receipt = build_archived_branch_receipt(&fx.report, surviving_branch, None).unwrap();
    let reintegration_plan = with_plan.then(|| {
        let archived = fx.report.branch(surviving_branch.opposite());
        let steps = archived
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| ReintegrationAction::ReplayAsSuccessor {
                source_entry_id: e.entry_id,
                source_payload_digest: e.payload_digest,
                target_seq_offset: (i as u64) + 1,
            })
            .collect();
        BranchReintegrationPlan {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            journal_id: fx.genesis.id,
            fork_proof_digest: fx.report.fork_proof_digest,
            archived_branch_digest: receipt.archived_branch_digest,
            steps,
        }
    });

    let mut repl_writers = BTreeSet::new();
    repl_writers.insert(fx.replacement.verifying_key().to_bytes());
    JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x22; 16],
        journal_id: fx.genesis.id,
        fork_proof_digest: fx.report.fork_proof_digest,
        common_ancestor_seq: fx.report.common_ancestor_seq,
        common_ancestor_id: fx.report.common_ancestor_id,
        surviving_branch,
        surviving_head_seq: surviving.head_seq,
        surviving_head_id: surviving.head_entry_id,
        surviving_head_chain_acc_hash: surviving_acc,
        surviving_branch_digest: surviving.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: fx.genesis.id,
            scope_digest: journal_scope_digest(&fx.genesis.genesis.scope).unwrap(),
            fenced_writer_key: fx.proof.signer,
            fenced_after_seq: surviving.head_seq,
        },
        replacement_writer_set: Some(WriterSetSpec {
            epoch: 1,
            writers: repl_writers,
        }),
        reintegration_plan,
        reason: "resolve offline dual-device fork".to_owned(),
    }
}

#[test]
fn offline_replay_valid_fork_resolution_unfreezes_surviving_high_water() {
    let fx = build_fixture("valid-resolution");
    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();

    let verified = verify_fork_resolution(
        &fx.genesis,
        &fx.report,
        fx.common_ancestor_acc,
        &res,
        &fx.policy,
    )
    .unwrap();
    assert_eq!(verified.unfrozen_high_water.seq, 4);
    assert_eq!(verified.unfrozen_high_water.entry_id, fx.branch_a[1].id);
}

#[test]
fn offline_replay_writer_fence_blocks_post_fence_and_losing_branch_entries() {
    let fx = build_fixture("writer-fence");
    let fence = WriterKeyFence {
        journal_id: fx.genesis.id,
        scope_digest: journal_scope_digest(&fx.genesis.genesis.scope).unwrap(),
        fenced_writer_key: fx.proof.signer,
        fenced_after_seq: 4,
    };
    let committed_ids: Vec<EnvelopeId> = fx.branch_a.iter().map(|e| e.id).collect();

    // Clean pre-fork prefix and committed surviving-branch entries remain allowed.
    assert_eq!(
        evaluate_fenced_entry(&fence, &committed_ids, 2, &fx.prefix[1]).unwrap(),
        FencedEntryDecision::Allowed
    );
    assert_eq!(
        evaluate_fenced_entry(&fence, &committed_ids, 2, &fx.branch_a[0]).unwrap(),
        FencedEntryDecision::Allowed
    );

    // Losing-branch entry inside (common_ancestor_seq, fenced_after_seq] is rejected.
    assert_eq!(
        evaluate_fenced_entry(&fence, &committed_ids, 2, &fx.branch_b[0]).unwrap(),
        FencedEntryDecision::RejectedArchivedOrUnselected
    );

    // Post-fence entry by the revoked writer strictly after fenced_after_seq is rejected.
    let post_fence =
        sign_inline_entry(&fx.genesis, &fx.writer, 5, vec![fx.branch_a[1].id], "rogue");
    assert_eq!(
        evaluate_fenced_entry(&fence, &committed_ids, 2, &post_fence).unwrap(),
        FencedEntryDecision::RejectedFenced
    );
}

#[test]
fn offline_replay_rejects_self_approval_by_equivocating_writer() {
    let fx = build_fixture("self-approval");
    let mut ops = BTreeSet::new();
    ops.insert(fx.writer.verifying_key().to_bytes());
    ops.insert(fx.op1.verifying_key().to_bytes());
    let policy = ForkResolutionPolicy::operator_quorum(2, ops).unwrap();

    let payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    // Equivocating signer attempting to co-sign their own fork resolution must fail closed.
    let attempt = JournalForkResolution::sign(payload, &[&fx.writer, &fx.op1], &policy);
    assert!(attempt.is_err());
}

#[test]
fn offline_replay_rejects_reintegration_plan_with_silently_dropped_entry() {
    let fx = build_fixture("dropped-entry");
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, true);
    // Drop one entry from the bijective reintegration plan.
    if let Some(plan) = payload.reintegration_plan.as_mut() {
        plan.steps.pop();
    }
    // The dropped-entry plan is rejected fail-closed: `sign` validates the
    // payload (bijective reintegration coverage) before signing, so the
    // rejection surfaces at sign time as ReintegrationMismatch rather than
    // later in verify_fork_resolution.
    let err = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap_err();
    assert!(matches!(err, ReconcileError::ReintegrationMismatch { .. }));
}

#[test]
fn offline_replay_rejects_tampered_surviving_chain_accumulator_hash() {
    let fx = build_fixture("tampered-acc");
    let mut payload = build_resolution_payload(&fx, ForkBranchSelector::BranchA, false);
    payload.surviving_head_chain_acc_hash[0] ^= 0xFF;
    let res = JournalForkResolution::sign(payload, &[&fx.op1, &fx.op2], &fx.policy).unwrap();

    let err = verify_fork_resolution(
        &fx.genesis,
        &fx.report,
        fx.common_ancestor_acc,
        &res,
        &fx.policy,
    )
    .unwrap_err();
    assert!(!err.to_string().is_empty());
}

#[test]
fn offline_replay_rejects_cross_journal_fenced_entry_evaluation() {
    let fx = build_fixture("journal-a");
    let other_genesis = make_genesis(&[&fx.writer], "journal-b");
    let foreign_entry =
        sign_inline_entry(&other_genesis, &fx.writer, 1, vec![other_genesis.id], "x");

    let fence = WriterKeyFence {
        journal_id: fx.genesis.id,
        scope_digest: journal_scope_digest(&fx.genesis.genesis.scope).unwrap(),
        fenced_writer_key: fx.proof.signer,
        fenced_after_seq: 4,
    };
    let err = evaluate_fenced_entry(&fence, &[], 2, &foreign_entry).unwrap_err();
    assert!(matches!(err, ReconcileError::JournalMismatch { .. }));
}
