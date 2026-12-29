//! Defensive offline-replay verification guards for `id_store::graph_journal_maintenance`
//! (`reconcile_replay.rs`, `IDEA-0655`, `IDEA-0656`).
//!
//! Covers fork detection on equivocating `StrictChain` entries, read-only fork
//! inspection (`inspect_fork`), atomic signed fork reconciliation (`reconcile_fork`),
//! durable writer-key fencing (`is_writer_fenced` / `list_writer_fences`),
//! losing-branch archival preservation, and post-reconciliation replay unfreezing.
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, JournalStatus, OpenedJournalEntry, OpenedJournalGenesis,
    WriterSetSpec, advance_chain_acc,
};
use id_core::graph::journal_reconcile::{
    ForkBranchSelector, ForkResolutionPolicy, JOURNAL_RECONCILE_WIRE_VERSION,
    JournalForkResolution, JournalForkResolutionPayload, WriterKeyFence,
    build_archived_branch_receipt, journal_scope_digest,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{GraphJournalMaintenanceStore, JournalMaintenanceError};
use id_store::graph_journal_store::GraphJournalStore;
use tempfile::tempdir;

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(
    writers: &[&SigningKey],
    witnesses: &[&SigningKey],
    tag: &str,
) -> OpenedJournalGenesis {
    let writer_keys: BTreeSet<[u8; 32]> = writers
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let witness_keys: BTreeSet<[u8; 32]> = witnesses
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x24; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: writer_keys,
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 1,
            witness_keys,
        },
    }
    .sign(
        LogicalGraphId::new([0x11; 32]),
        "test/genesis",
        "owner",
        writers[0],
    )
    .unwrap()
}

fn sign_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    epoch: u64,
    label: &str,
) -> OpenedJournalEntry {
    let payload =
        JournalPayload::InlineCbor(encode_canonical(&Value::Text(label.to_owned())).unwrap());
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev: None,
        writer_set_epoch: epoch,
        payload,
    }
    .sign(
        LogicalGraphId::new([0x22; 32]),
        "test/entry",
        "writer",
        writer,
    )
    .unwrap()
}

#[test]
fn inspect_fork_rejects_unforked_linear_journal() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("linear.redb")).unwrap();
    let maint = GraphJournalMaintenanceStore::new(&store);

    let writer = signing_key(1);
    let witness = signing_key(2);
    let genesis = make_genesis(&[&writer], &[&witness], "linear");
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, 0, "seq-1");
    store.ingest_entry(&e1).unwrap();

    let replay = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(replay.status, JournalStatus::Clean { .. }));
    assert!(
        !maint
            .is_writer_fenced(&genesis.id, &writer.verifying_key().to_bytes())
            .unwrap()
    );
    assert!(maint.list_fork_resolutions(&genesis.id).unwrap().is_empty());
    assert!(maint.inspect_fork(&genesis.id).is_err());
}

#[test]
fn equivocating_strict_chain_freezes_and_reconcile_fences_and_archives_losing_branch() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("forked.redb")).unwrap();
    let maint = GraphJournalMaintenanceStore::new(&store);

    let rogue_writer = signing_key(10);
    let replacement_writer = signing_key(11);
    let witness = signing_key(12);
    let op1 = signing_key(21);
    let op2 = signing_key(22);

    let genesis = make_genesis(&[&rogue_writer], &[&witness], "fork");
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_entry(&genesis, &rogue_writer, 1, genesis.id, 0, "common-1");
    let e2_a = sign_entry(&genesis, &rogue_writer, 2, e1.id, 0, "branch-a");
    let e2_b = sign_entry(&genesis, &rogue_writer, 2, e1.id, 0, "branch-b");
    store.ingest_entry(&e1).unwrap();
    store.ingest_entry(&e2_a).unwrap();
    store.ingest_entry(&e2_b).unwrap();

    let frozen = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(frozen.status, JournalStatus::Forked { .. }));

    let insp = maint.inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.common_ancestor_seq, 1);
    assert_eq!(insp.report.common_ancestor_id, e1.id);

    let surviving = insp.report.branch(ForkBranchSelector::BranchA);
    let surviving_acc = surviving
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let op_keys: BTreeSet<[u8; 32]> = [&op1, &op2]
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let policy = ForkResolutionPolicy::operator_quorum(2, op_keys).unwrap();
    let resolution = JournalForkResolution::sign(
        JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [0x67; 16],
            journal_id: genesis.id,
            fork_proof_digest: insp.report.fork_proof_digest,
            common_ancestor_seq: insp.report.common_ancestor_seq,
            common_ancestor_id: insp.report.common_ancestor_id,
            surviving_branch: ForkBranchSelector::BranchA,
            surviving_head_seq: surviving.head_seq,
            surviving_head_id: surviving.head_entry_id,
            surviving_head_chain_acc_hash: surviving_acc,
            surviving_branch_digest: surviving.branch_digest,
            archived_branch_receipt: build_archived_branch_receipt(
                &insp.report,
                ForkBranchSelector::BranchA,
                None,
            )
            .unwrap(),
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                fenced_writer_key: rogue_writer.verifying_key().to_bytes(),
                fenced_after_seq: surviving.head_seq,
            },
            replacement_writer_set: Some(WriterSetSpec {
                epoch: 1,
                writers: BTreeSet::from([replacement_writer.verifying_key().to_bytes()]),
            }),
            reintegration_plan: None,
            reason: "defensive offline-replay fork reconciliation guard".to_owned(),
        },
        &[&op1, &op2],
        &policy,
    )
    .unwrap();

    // Insufficient quorum policy (tampered/wrong operator key) must fail closed.
    let wrong_op = signing_key(99);
    let bad_policy = ForkResolutionPolicy::operator_quorum(
        1,
        BTreeSet::from([wrong_op.verifying_key().to_bytes()]),
    )
    .unwrap();
    let bad_err = maint
        .reconcile_fork(&resolution, &bad_policy, &[])
        .expect_err("wrong operator quorum must be rejected");
    assert!(matches!(bad_err, JournalMaintenanceError::Reconcile(_)));

    // Authorized 2-of-2 operator quorum reconciles atomically, fences rogue writer, and archives losing branch.
    let outcome = maint.reconcile_fork(&resolution, &policy, &[]).unwrap();
    assert!(
        maint
            .is_writer_fenced(&genesis.id, &rogue_writer.verifying_key().to_bytes())
            .unwrap()
    );
    assert_eq!(maint.list_writer_fences(&genesis.id).unwrap().len(), 1);
    assert_eq!(maint.list_fork_resolutions(&genesis.id).unwrap().len(), 1);
    assert_eq!(
        maint.list_archived_fork_entries(&genesis.id).unwrap().len(),
        1
    );
    let _ = outcome;

    let unfrozen = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(unfrozen.status, JournalStatus::Clean { .. }));
}


// ---- fix-forward r11 content-compare union (published/offline-replay-reconcile-replay-guards-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn equivocating_strict_chain_freezes_and_reconcile_fences_and_archives_losing_branch_cc11() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("forked.redb")).unwrap();
    let maint = GraphJournalMaintenanceStore::new(&store);

    let rogue_writer = signing_key(10);
    let replacement_writer = signing_key(11);
    let witness = signing_key(12);
    let op1 = signing_key(21);
    let op2 = signing_key(22);

    let genesis = make_genesis(&[&rogue_writer], &[&witness], "fork");
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_entry(&genesis, &rogue_writer, 1, genesis.id, 0, "common-1");
    let e2_a = sign_entry(&genesis, &rogue_writer, 2, e1.id, 0, "branch-a");
    let e2_b = sign_entry(&genesis, &rogue_writer, 2, e1.id, 0, "branch-b");
    store.ingest_entry(&e1).unwrap();
    store.ingest_entry(&e2_a).unwrap();
    store.ingest_entry(&e2_b).unwrap();

    let frozen = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::VerifyFull)
        .unwrap();
    assert!(matches!(frozen.status, JournalStatus::Frozen(_)));

    let insp = maint.inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.common_ancestor_seq, 1);
    assert_eq!(insp.report.common_ancestor_id, e1.id);

    let surviving = insp.report.branch(ForkBranchSelector::BranchA);
    let surviving_acc = surviving
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let op_keys: BTreeSet<[u8; 32]> = [&op1, &op2]
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    let policy = ForkResolutionPolicy::operator_quorum(2, op_keys).unwrap();
    let resolution = JournalForkResolution::sign(
        JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [0x67; 16],
            journal_id: genesis.id,
            fork_proof_digest: insp.report.fork_proof_digest,
            common_ancestor_seq: insp.report.common_ancestor_seq,
            common_ancestor_id: insp.report.common_ancestor_id,
            surviving_branch: ForkBranchSelector::BranchA,
            surviving_head_seq: surviving.head_seq,
            surviving_head_id: surviving.head_entry_id,
            surviving_head_chain_acc_hash: surviving_acc,
            surviving_branch_digest: surviving.branch_digest,
            archived_branch_receipt: build_archived_branch_receipt(
                &insp.report,
                ForkBranchSelector::BranchA,
                None,
            )
            .unwrap(),
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                fenced_writer_key: rogue_writer.verifying_key().to_bytes(),
                fenced_after_seq: surviving.head_seq,
            },
            replacement_writer_set: Some(WriterSetSpec {
                epoch: 1,
                writers: BTreeSet::from([replacement_writer.verifying_key().to_bytes()]),
            }),
            reintegration_plan: None,
            reason: "defensive offline-replay fork reconciliation guard".to_owned(),
        },
        &[&op1, &op2],
        &policy,
    )
    .unwrap();

    // Insufficient quorum policy (tampered/wrong operator key) must fail closed.
    let wrong_op = signing_key(99);
    let bad_policy = ForkResolutionPolicy::operator_quorum(
        1,
        BTreeSet::from([wrong_op.verifying_key().to_bytes()]),
    )
    .unwrap();
    let bad_err = maint
        .reconcile_fork(&resolution, &bad_policy, &[])
        .expect_err("wrong operator quorum must be rejected");
    assert!(matches!(bad_err, JournalMaintenanceError::Reconcile(_)));

    // Authorized 2-of-2 operator quorum reconciles atomically, fences rogue writer, and archives losing branch.
    let outcome = maint.reconcile_fork(&resolution, &policy, &[]).unwrap();
    assert!(
        maint
            .is_writer_fenced(&genesis.id, &rogue_writer.verifying_key().to_bytes())
            .unwrap()
    );
    assert_eq!(maint.list_writer_fences(&genesis.id).unwrap().len(), 1);
    assert_eq!(maint.list_fork_resolutions(&genesis.id).unwrap().len(), 1);
    assert_eq!(maint.list_archived_fork_entries(&genesis.id).unwrap().len(), 1);
    let _ = outcome;

    let unfrozen = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::VerifyFull)
        .unwrap();
    assert!(matches!(unfrozen.status, JournalStatus::Active));
}

#[test]
fn inspect_fork_rejects_unforked_linear_journal_cc11() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("linear.redb")).unwrap();
    let maint = GraphJournalMaintenanceStore::new(&store);

    let writer = signing_key(1);
    let witness = signing_key(2);
    let genesis = make_genesis(&[&writer], &[&witness], "linear");
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_entry(&genesis, &writer, 1, genesis.id, 0, "seq-1");
    store.ingest_entry(&e1).unwrap();

    let replay = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::VerifyFull)
        .unwrap();
    assert!(matches!(replay.status, JournalStatus::Active));
    assert!(!maint.is_writer_fenced(&genesis.id, &writer.verifying_key().to_bytes()).unwrap());
    assert!(maint.list_fork_resolutions(&genesis.id).unwrap().is_empty());
    assert!(maint.inspect_fork(&genesis.id).is_err());
}
