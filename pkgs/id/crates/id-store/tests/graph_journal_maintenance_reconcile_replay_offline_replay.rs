//! Defensive offline-replay verification tests for
//! `id_store::graph_journal_maintenance::reconcile_replay`.
//!
//! Locks ACID fork inspection, idempotent signed fork reconciliation,
//! equivocation conflict rejection, durable writer-key fencing across
//! reopen, losing-branch archival preservation, and reintegration
//! precondition enforcement.
//!
//! Refs #4405.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, JournalStatus, OpenedJournalEntry, OpenedJournalGenesis,
    WriterSetSpec, advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_reconcile::{
    ForkBranchSelector, ForkResolutionPolicy, JOURNAL_RECONCILE_WIRE_VERSION,
    JournalForkResolution, JournalForkResolutionPayload, WriterKeyFence,
    build_archived_branch_receipt, journal_scope_digest,
};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, ReconcileOutcome, StoreForkInspection,
};
use id_store::graph_journal_store::{GraphJournalStore, GraphJournalStoreError};
use tempfile::tempdir;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(13);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(writers_list: &[&SigningKey], tag: &str) -> OpenedJournalGenesis {
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-replay-{tag}"),
            run_id: format!("run-replay-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x29; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    }
    .sign(
        LogicalGraphId::new([0x11; 32]),
        "offline-replay/genesis",
        "owner",
        writers_list[0],
    )
    .unwrap()
}

fn sign_inline_entry(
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
        "offline-replay/entry",
        "writer",
        writer,
    )
    .unwrap()
}

fn sign_resolution(
    genesis: &OpenedJournalGenesis,
    insp: &StoreForkInspection,
    branch: ForkBranchSelector,
    nonce: u8,
    fenced: &SigningKey,
    replacement: Option<(&SigningKey, u64)>,
    ops: &[&SigningKey],
) -> (JournalForkResolution, ForkResolutionPolicy) {
    let surv = insp.report.branch(branch);
    let acc = surv
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |a, e| {
            advance_chain_acc(&a, &e.entry_id)
        });
    let op_keys: BTreeSet<[u8; 32]> = ops.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let quorum = u16::try_from(ops.len()).unwrap();
    let policy = ForkResolutionPolicy::operator_quorum(quorum, op_keys).unwrap();
    let resolution = JournalForkResolution::sign(
        JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [nonce; 16],
            journal_id: genesis.id,
            fork_proof_digest: insp.report.fork_proof_digest,
            common_ancestor_seq: insp.report.common_ancestor_seq,
            common_ancestor_id: insp.report.common_ancestor_id,
            surviving_branch: branch,
            surviving_head_seq: surv.head_seq,
            surviving_head_id: surv.head_entry_id,
            surviving_head_chain_acc_hash: acc,
            surviving_branch_digest: surv.branch_digest,
            archived_branch_receipt: build_archived_branch_receipt(&insp.report, branch, None)
                .unwrap(),
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                fenced_writer_key: fenced.verifying_key().to_bytes(),
                fenced_after_seq: surv.head_seq,
            },
            replacement_writer_set: replacement.map(|(w, epoch)| WriterSetSpec {
                epoch,
                writers: BTreeSet::from([w.verifying_key().to_bytes()]),
            }),
            reintegration_plan: None,
            reason: "offline-replay verification reconcile".to_owned(),
        },
        ops,
        &policy,
    )
    .unwrap();
    (resolution, policy)
}

#[test]
fn fork_reconcile_is_idempotent_fences_equivocator_and_survives_reopen() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("reconcile_idempotent.redb");
    let (w1, w2, op) = (key_from_seed(11), key_from_seed(12), key_from_seed(13));

    let genesis = make_genesis(&[&w1], "idem");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_inline_entry(&genesis, &w1, 1, genesis.id, 0, "seq-1");
    let e2 = sign_inline_entry(&genesis, &w1, 2, e1.id, 0, "seq-2");
    let mut fork_cands = [
        sign_inline_entry(&genesis, &w1, 3, e2.id, 0, "seq-3-alpha"),
        sign_inline_entry(&genesis, &w1, 3, e2.id, 0, "seq-3-beta"),
    ];
    fork_cands.sort_by_key(|e| *e.id.content_id().digest());
    let [e3_a, e3_b] = fork_cands;
    store
        .ingest_entries_batch(&[e1.clone(), e2.clone(), e3_a.clone(), e3_b.clone()])
        .unwrap();

    // Inspection is read-only and must not mutate fences or resolutions.
    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.common_ancestor_seq, 2);
    assert!(
        store
            .maintenance()
            .list_writer_fences(&genesis.id)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .maintenance()
            .list_fork_resolutions(&genesis.id)
            .unwrap()
            .is_empty()
    );

    let (res, pol) = sign_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x31,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );

    let first = store.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();
    assert!(matches!(first, ReconcileOutcome::Reconciled(_)));

    // Exact replay of the same signed resolution must be idempotent.
    let second = store.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();
    assert!(matches!(second, ReconcileOutcome::AlreadyReconciled(_)));

    // Conflicting resolution for the same fork proof (selecting BranchB) must fail closed.
    let (conflict_res, conflict_pol) = sign_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchB,
        0x32,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    assert!(matches!(
        store
            .maintenance()
            .reconcile_fork(&conflict_res, &conflict_pol, &[]),
        Err(JournalMaintenanceError::Conflict(_))
    ));

    // Reopen store and verify durable fence, archived losing branch, and clean replay.
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    assert!(
        reopened
            .maintenance()
            .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
            .unwrap()
    );
    let archived = reopened
        .maintenance()
        .list_archived_fork_entries(&genesis.id)
        .unwrap();
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].entry_id, e3_b.id);

    let expected_acc = [&e1.id, &e2.id, &e3_a.id]
        .into_iter()
        .fold(genesis_chain_acc(&genesis.id), |a, id| {
            advance_chain_acc(&a, id)
        });
    for replay in [
        reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
        reopened
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
    ] {
        assert_eq!(replay.applied_entries.len(), 3);
        assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq: 3, chain_acc_hash, .. }
                if chain_acc_hash == expected_acc
        ));
    }
}

#[test]
fn fenced_writer_post_reconcile_entries_are_ignored_while_successor_advances() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("reconcile_fenced_tail.redb");
    let (w1, w2, op) = (key_from_seed(21), key_from_seed(22), key_from_seed(23));

    let genesis = make_genesis(&[&w1], "fenced-tail");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_inline_entry(&genesis, &w1, 1, genesis.id, 0, "seq-1");
    let mut cands = [
        sign_inline_entry(&genesis, &w1, 2, e1.id, 0, "seq-2-a"),
        sign_inline_entry(&genesis, &w1, 2, e1.id, 0, "seq-2-b"),
    ];
    cands.sort_by_key(|e| *e.id.content_id().digest());
    let [e2_a, e2_b] = cands;
    store
        .ingest_entries_batch(&[e1.clone(), e2_a.clone(), e2_b])
        .unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let (res, pol) = sign_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x41,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    store.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();

    // Fenced writer attempts a late seq-3 entry; authorized successor w2 appends valid seq-3.
    let late_fenced = sign_inline_entry(&genesis, &w1, 3, e2_a.id, 0, "late-fenced");
    let valid_w2 = sign_inline_entry(&genesis, &w2, 3, e2_a.id, 1, "valid-successor");
    // A batch containing a fenced writer's entry aborts atomically with
    // WriterKeyFenced; the successor's entry then lands on its own.
    assert!(matches!(
        store.ingest_entries_batch(&[late_fenced, valid_w2.clone()]),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    store.ingest_entries_batch(&[valid_w2.clone()]).unwrap();

    let replay = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert_eq!(replay.applied_entries.len(), 3);
    assert_eq!(replay.applied_entries[2].id, valid_w2.id);
    // The fenced entry was rejected at ingest, so nothing unauthorized
    // reaches replay (the fence moved from replay-time to ingest-time).
    assert_eq!(replay.ignored_unauthorized, 0);
    assert!(matches!(
        replay.status,
        JournalStatus::Clean { head_seq: 3, .. }
    ));
}

#[test]
fn reintegration_entries_require_replacement_writer_set_and_unfenced_signer() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("reconcile_reint_guard.redb");
    let (w1, w2, op) = (key_from_seed(31), key_from_seed(32), key_from_seed(33));

    let genesis = make_genesis(&[&w1], "reint-guard");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    let e1 = sign_inline_entry(&genesis, &w1, 1, genesis.id, 0, "seq-1");
    let mut cands = [
        sign_inline_entry(&genesis, &w1, 2, e1.id, 0, "seq-2-a"),
        sign_inline_entry(&genesis, &w1, 2, e1.id, 0, "seq-2-b"),
    ];
    cands.sort_by_key(|e| *e.id.content_id().digest());
    let [e2_a, e2_b] = cands;
    store
        .ingest_entries_batch(&[e1, e2_a.clone(), e2_b])
        .unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();

    // Supplying reintegration entries without replacement_writer_set must fail closed.
    let (res_no_ws, pol_no_ws) = sign_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x51,
        &w1,
        None,
        &[&op],
    );
    let reint_w2 = sign_inline_entry(&genesis, &w2, 3, e2_a.id, 1, "reint-w2");
    assert!(matches!(
        store
            .maintenance()
            .reconcile_fork(&res_no_ws, &pol_no_ws, &[reint_w2]),
        Err(JournalMaintenanceError::InvalidReintegration(_))
    ));

    // Supplying a reintegration entry signed by the fenced writer must fail closed.
    let (res_with_ws, pol_with_ws) = sign_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x52,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    let reint_fenced = sign_inline_entry(&genesis, &w1, 3, e2_a.id, 1, "reint-fenced");
    assert!(matches!(
        store
            .maintenance()
            .reconcile_fork(&res_with_ws, &pol_with_ws, &[reint_fenced]),
        Err(JournalMaintenanceError::InvalidReintegration(_))
    ));

    // Failed reconciliations must leave zero committed resolutions or fences.
    assert!(
        store
            .maintenance()
            .list_fork_resolutions(&genesis.id)
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .maintenance()
            .list_writer_fences(&genesis.id)
            .unwrap()
            .is_empty()
    );
}
