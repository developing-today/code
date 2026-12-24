//! Cross-crate black-box integration suite for `IDEA-0655` (signed witness-set
//! handover checkpoints and verifiable prefix pruning) and `IDEA-0656`
//! (operator fork-proof inspection, durable writer-key fencing, non-LWW branch
//! archiving/reintegration, and signed fork reconciliation).
//!
//! Exercises 10 end-to-end black-box scenarios combining
//! `id_core::graph::journal`, `id_core::graph::journal_handover`,
//! `id_core::graph::journal_reconcile`, `id_store::graph_journal_store`,
//! `id_store::graph_journal_maintenance`, `id_store::graph_gc`, and
//! `id_cli::commands::graph_journal`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs;

use ed25519_dalek::SigningKey;
use id_cli::commands::graph_journal::{GraphJournalAction, run_graph_journal};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalError,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, VerificationMode,
    WitnessAttestation, WriterSetSpec, advance_chain_acc, expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    HANDOVER_INCOMING_SIGNING_DOMAIN, HANDOVER_OUTGOING_SIGNING_DOMAIN, HandoverError, HandoverId,
    JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest, verify_checkpoint_at_epoch,
    verify_handover_chain, verify_handover_public_key, verify_pruned_journal_continuity,
};
use id_core::graph::journal_reconcile::{
    BranchReintegrationPlan, ForkBranchSelector, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution, JournalForkResolutionPayload,
    ReconcileError, ReintegrationAction, WriterKeyFence, build_archived_branch_receipt,
    journal_scope_digest, verify_reconcile_public_key,
};
use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_gc::{BlobObjectId, PartitionGcBarrier};
use id_store::graph_journal_maintenance::{
    HandoverOutcome, JournalMaintenanceError, JournalPinReason, JournalRetentionPin, PruneOutcome,
    ReconcileOutcome, StoreForkInspection,
};
use id_store::graph_journal_store::{GraphJournalStore, GraphJournalStoreError};
use proptest::prelude::*;
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn hex32(h: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

/// All 8 canonical compressed Ed25519 small-order torsion keys (`E[8]`).
const EIGHT_TORSION_HEX: [&str; 8] = [
    "0100000000000000000000000000000000000000000000000000000000000000",
    "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a",
    "0000000000000000000000000000000000000000000000000000000000000080",
    "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc05",
    "ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f",
    "26e8958fc2b227b045c3f489f2ef98f0d5dfac05d3c63339b13802886d53fc85",
    "0000000000000000000000000000000000000000000000000000000000000000",
    "c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac03fa",
];

fn key(seed: u8) -> SigningKey {
    let mut b = [0u8; 32];
    b[0] = seed.wrapping_mul(31).wrapping_add(11);
    b[1] = seed;
    b[31] = seed ^ 0x6B;
    SigningKey::from_bytes(&b)
}

const fn graph(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn policy(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn make_genesis(
    mode: JournalMode,
    writers: &[&SigningKey],
    cp_policy: JournalCheckpointPolicy,
    tag: &str,
) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::Composite {
            world_id: format!("w-{tag}"),
            user_id: format!("u-{tag}"),
            session_id: format!("s-{tag}"),
        },
        mode,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x71; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: writers
                .iter()
                .map(|w| w.verifying_key().to_bytes())
                .collect(),
        },
        checkpoint_policy: cp_policy,
    }
    .sign(graph(1), "e2e/genesis", "owner", writers[0])
    .unwrap()
}

fn inline(text: &str) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::Text(text.to_owned())).unwrap())
}

fn blob_ref(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn sign_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: Vec<EnvelopeId>,
    skip_prev: Option<(u64, EnvelopeId)>,
    epoch: u64,
    payload: JournalPayload,
) -> OpenedJournalEntry {
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev,
        skip_prev,
        writer_set_epoch: epoch,
        payload,
    }
    .sign(graph(2), "e2e/entry", "writer", writer)
    .unwrap()
}

fn append_strict_entries(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    epoch: u64,
    start_seq: u64,
    count: usize,
    mut prev: EnvelopeId,
    mut acc: [u8; DIGEST_BYTES],
    prior_entries: &[OpenedJournalEntry],
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    let mut all_ids: Vec<EnvelopeId> = prior_entries.iter().map(|e| e.id).collect();
    let mut out = Vec::with_capacity(count);
    let mut accs = Vec::with_capacity(count);
    for i in 0..count {
        let seq = start_seq + (i as u64);
        let skip_prev = expected_skip_target(seq).and_then(|s| {
            let idx = usize::try_from(s - 1).ok()?;
            all_ids.get(idx).copied().map(|id| (s, id))
        });
        let payload = if seq.is_multiple_of(5) {
            JournalPayload::BlobRef(blob_ref(u8::try_from((seq % 200) + 10).unwrap()))
        } else {
            inline(&format!("e2e-seq-{seq}"))
        };
        let entry = sign_entry(genesis, writer, seq, vec![prev], skip_prev, epoch, payload);
        store.ingest_entry(&entry).unwrap();
        acc = advance_chain_acc(&acc, &entry.id);
        prev = entry.id;
        all_ids.push(entry.id);
        out.push(entry);
        accs.push(acc);
    }
    (out, accs)
}

fn append_from_genesis(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    count: usize,
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    append_strict_entries(
        store,
        genesis,
        writer,
        0,
        1,
        count,
        genesis.id,
        genesis_chain_acc(&genesis.id),
        &[],
    )
}

fn make_checkpoint(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    entry: &OpenedJournalEntry,
    chain_acc_hash: [u8; DIGEST_BYTES],
    prev_cp: Option<EnvelopeId>,
    snapshot: Option<EnvelopeId>,
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: prev_cp,
        chain_acc_hash,
        state_snapshot: snapshot,
        witness_sigs: Vec::new(),
    };
    let digest = cp.attestation_digest();
    let mut sigs: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation::sign(w, &digest))
        .collect();
    sigs.sort_by_key(|s| s.key);
    cp.witness_sigs = sigs;
    cp.sign(graph(1), "e2e/cp", "writer", writer).unwrap()
}

fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
    anchor_cp: Option<EnvelopeId>,
    out_pol: &JournalCheckpointPolicy,
    out_signers: &[&SigningKey],
    in_pol: JournalCheckpointPolicy,
    in_signers: &[&SigningKey],
) -> WitnessHandoverCheckpoint {
    WitnessHandoverCheckpoint::sign(
        WitnessHandoverPayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: genesis.id,
            from_epoch,
            to_epoch: from_epoch + 1,
            prev_handover_id: prev_id,
            anchor_seq: anchor_entry.entry.seq,
            anchor_entry_id: anchor_entry.id,
            anchor_chain_acc_hash: anchor_acc,
            anchor_checkpoint_id: anchor_cp,
            prev_policy_digest: policy_digest(out_pol).unwrap(),
            next_policy: in_pol,
            reason: format!("e2e rotate {from_epoch} -> {}", from_epoch + 1),
        },
        out_pol,
        out_signers,
        in_signers,
    )
    .unwrap()
}

fn sign_simple_resolution(
    genesis: &OpenedJournalGenesis,
    insp: &StoreForkInspection,
    branch: ForkBranchSelector,
    nonce: u8,
    fenced_writer: &SigningKey,
    replacement_writer: &SigningKey,
    next_epoch: u64,
    operator: &SigningKey,
    reason: &str,
) -> (JournalForkResolution, ForkResolutionPolicy) {
    let surviving = insp.report.branch(branch);
    let acc = surviving
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |a, e| {
            advance_chain_acc(&a, &e.entry_id)
        });
    let op_policy = ForkResolutionPolicy::operator_quorum(
        1,
        BTreeSet::from([operator.verifying_key().to_bytes()]),
    )
    .unwrap();
    let res = JournalForkResolution::sign(
        JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [nonce; 16],
            journal_id: genesis.id,
            fork_proof_digest: insp.report.fork_proof_digest,
            common_ancestor_seq: insp.report.common_ancestor_seq,
            common_ancestor_id: insp.report.common_ancestor_id,
            surviving_branch: branch,
            surviving_head_seq: surviving.head_seq,
            surviving_head_id: surviving.head_entry_id,
            surviving_head_chain_acc_hash: acc,
            surviving_branch_digest: surviving.branch_digest,
            archived_branch_receipt: build_archived_branch_receipt(&insp.report, branch, None)
                .unwrap(),
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                fenced_writer_key: fenced_writer.verifying_key().to_bytes(),
                fenced_after_seq: surviving.head_seq,
            },
            replacement_writer_set: Some(WriterSetSpec {
                epoch: next_epoch,
                writers: BTreeSet::from([replacement_writer.verifying_key().to_bytes()]),
            }),
            reintegration_plan: None,
            reason: reason.to_owned(),
        },
        &[operator],
        &op_policy,
    )
    .unwrap();
    (res, op_policy)
}

// ---------------------------------------------------------------------------
// Scenario 1: Multi-epoch witness handover (0->1->2) & O(K) cold joiner
// ---------------------------------------------------------------------------
#[test]
fn e2e_01_multi_epoch_witness_handover_and_cold_joiner() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e01.redb");
    let writer = key(1);
    let e0 = [key(10), key(11), key(12)];
    let e1 = [key(20), key(21), key(22)];
    let e2 = [key(30), key(31), key(32), key(33)];

    let p0 = policy(5, 2, &[&e0[0], &e0[1], &e0[2]]);
    let p1 = policy(5, 2, &[&e1[0], &e1[1], &e1[2]]);
    let p2 = policy(5, 3, &[&e2[0], &e2[1], &e2[2], &e2[3]]);

    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "e2e01");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = append_from_genesis(&store, &genesis, &writer, 20);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[5],
        accs[5],
        None,
        &p0,
        &[&e0[0], &e0[1]],
        p1.clone(),
        &[&e1[0], &e1[2]],
    );
    let h01_id = h01.handover_id().unwrap();
    assert!(matches!(
        store.maintenance().apply_witness_handover(&h01).unwrap(),
        HandoverOutcome::Applied {
            active_epoch: 1,
            ..
        }
    ));

    let h12 = make_handover(
        &genesis,
        1,
        Some(h01_id),
        &entries[13],
        accs[13],
        None,
        &p1,
        &[&e1[1], &e1[2]],
        p2,
        &[&e2[0], &e2[1], &e2[3]],
    );
    assert!(matches!(
        store.maintenance().apply_witness_handover(&h12).unwrap(),
        HandoverOutcome::Applied {
            active_epoch: 2,
            ..
        }
    ));

    // Epoch-2 checkpoint at seq 16.
    let cp16 = make_checkpoint(
        &genesis,
        &writer,
        &entries[15],
        accs[15],
        None,
        None,
        &[&e2[0], &e2[1], &e2[2]],
    );
    store.ingest_checkpoint(&cp16).unwrap();

    // Stale epoch-0 witness checkpoint at seq 18 MUST be rejected by epoch verifier & ignored!
    let stale_cp18 = make_checkpoint(
        &genesis,
        &writer,
        &entries[17],
        accs[17],
        Some(cp16.id),
        None,
        &[&e0[0], &e0[1]],
    );
    let chain = verify_handover_chain(&genesis, &[h01, h12]).unwrap();
    assert!(matches!(
        verify_checkpoint_at_epoch(&stale_cp18, &genesis, &chain, 0),
        Err(HandoverError::StaleWitnessEpoch {
            epoch: 0,
            attested_seq: 18,
            handover_out_seq: 6
        })
    ));
    store.ingest_checkpoint(&stale_cp18).unwrap();

    // Reopen fresh handle (cold joiner) -> fast-resumes from cp16 (O(4) tail), NOT stale_cp18!
    drop(store);
    let cold = GraphJournalStore::open(&db_path).unwrap();
    let replay = cold
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(replay.applied_entries.len(), 4); // seq 17..=20
    assert!(matches!(
        replay.status,
        JournalStatus::Clean {
            head_seq: 20,
            chain_acc_hash,
            verified_mode: VerificationMode::CheckpointTrusted { checkpoint_seq: 16, .. },
            ..
        } if chain_acc_hash == accs[19]
    ));
}

// ---------------------------------------------------------------------------
// Scenario 2: Verifiable prefix pruning, retention pins, clock regression & GC barrier
// ---------------------------------------------------------------------------
#[test]
fn e2e_02_verifiable_prefix_pruning_and_retention_pin_guard() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e02.redb");
    let writer = key(1);
    let w0a = key(10);
    let w0b = key(11);
    let p0 = policy(6, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "e2e02");

    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = append_from_genesis(&store, &genesis, &writer, 30);

    let snap_blob = blob_ref(0xEE);
    let cp18 = make_checkpoint(
        &genesis,
        &writer,
        &entries[17],
        accs[17],
        None,
        Some(snap_blob),
        &[&w0a, &w0b],
    );
    store.ingest_checkpoint(&cp18).unwrap();

    store
        .maintenance()
        .pin_retention(JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "audit-seq-10".to_owned(),
            retain_from_seq: 10,
            reason: JournalPinReason::AuditHold,
            created_mono_ms: 1_000,
            expires_at_mono_ms: Some(2_000),
        })
        .unwrap();

    let tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp18, 0, &p0, None, Some([0xCC; 32]), "prune 1..=18")
            .unwrap(),
        0,
        &p0,
        &[&w0a, &w0b],
    )
    .unwrap();

    // Active pin blocks at t=1_500 AND clock regression at t=500 blocks fail-closed!
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb, 1_500),
        Err(JournalMaintenanceError::PrefixPinned {
            retain_from_seq: 10,
            ..
        })
    ));
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb, 500),
        Err(JournalMaintenanceError::PrefixPinned { .. })
    ));

    // Unpin -> prune succeeds atomically!
    assert!(
        store
            .maintenance()
            .unpin_retention(&genesis.id, "audit-seq-10")
            .unwrap()
    );
    let PruneOutcome::Pruned(rep) = store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb, 1_600)
        .unwrap()
    else {
        panic!("expected Pruned");
    };
    assert_eq!(rep.pruned_through_seq, 18);
    assert_eq!(rep.entries_deleted, 18);
    assert_eq!(rep.index_rows_deleted, 18);
    assert_eq!(rep.pruned_blob_refs.len(), 3); // seq 5, 10, 15

    for pruned_entry in &entries[..18] {
        assert!(store.get_entry(&pruned_entry.id).unwrap().is_none());
    }
    assert!(matches!(
        store.ingest_entry(&entries[4]),
        Err(GraphJournalStoreError::EntryAlreadyPruned {
            seq: 5,
            pruned_through_seq: 18,
            ..
        })
    ));
    assert!(matches!(
        store.open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly),
        Err(GraphJournalStoreError::PrefixPruned {
            pruned_through_seq: 18,
            ..
        })
    ));

    let resumed = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(resumed.applied_entries.len(), 12);
    assert!(matches!(
        resumed.status,
        JournalStatus::Clean { head_seq: 30, chain_acc_hash, .. } if chain_acc_hash == accs[29]
    ));

    let mut barrier = PartitionGcBarrier::new(500, []);
    let pinned = store
        .maintenance()
        .sync_blob_barrier_for_prune(&genesis.id, &mut barrier)
        .unwrap();
    let expected_blob = BlobObjectId::from_envelope_id(snap_blob).unwrap();
    assert_eq!(pinned, Some(expected_blob));
    assert_ne!(
        barrier
            .evaluate_pins_for_blob(expected_blob, &[], 10_000)
            .len(),
        0
    );
}

// ---------------------------------------------------------------------------
// Scenario 3: Pruned prefix + rotated witness chain ("Year-5 cold joiner")
// ---------------------------------------------------------------------------
#[test]
fn e2e_03_pruned_prefix_plus_rotated_witness_chain_year5_audit() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e03.redb");
    let writer = key(1);
    let w0 = key(10);
    let w1 = key(20);
    let w2 = key(30);
    let p0 = policy(5, 1, &[&w0]);
    let p1 = policy(5, 1, &[&w1]);
    let p2 = policy(5, 1, &[&w2]);

    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "e2e03");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = append_from_genesis(&store, &genesis, &writer, 25);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[7],
        accs[7],
        None,
        &p0,
        &[&w0],
        p1.clone(),
        &[&w1],
    );
    store.maintenance().apply_witness_handover(&h01).unwrap();
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[15],
        accs[15],
        None,
        &p1,
        &[&w1],
        p2.clone(),
        &[&w2],
    );
    store.maintenance().apply_witness_handover(&h12).unwrap();

    let cp16 = make_checkpoint(
        &genesis,
        &writer,
        &entries[15],
        accs[15],
        None,
        None,
        &[&w2],
    );
    store.ingest_checkpoint(&cp16).unwrap();

    let tomb16 = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp16, 2, &p2, None, None, "year-5 prune").unwrap(),
        2,
        &p2,
        &[&w2],
    )
    .unwrap();
    store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb16, 100)
        .unwrap();

    // Stale epoch-0 witness cannot sign a prune tombstone at seq 20!
    let stale_tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_anchor(
            genesis.id,
            20,
            entries[19].id,
            accs[19],
            0,
            &p0,
            Some(tomb16.tombstone_id().unwrap()),
            None,
            "stale",
        )
        .unwrap(),
        0,
        &p0,
        &[&w0],
    )
    .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&stale_tomb, 200),
        Err(JournalMaintenanceError::Handover(
            HandoverError::StaleWitnessEpoch {
                epoch: 0,
                attested_seq: 20,
                handover_out_seq: 8
            }
        ))
    ));

    // Reopen fresh store and verify both store integrity AND pure id-core year-5 continuity!
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    let replay = reopened
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(replay.applied_entries.len(), 9); // seq 17..=25

    let pure_verified = verify_pruned_journal_continuity(
        &genesis,
        &[h01, h12],
        &tomb16,
        &replay.applied_entries,
        Some(&cp16),
        None,
        CheckpointTrustPolicy::TrustedQuorum,
        None,
    )
    .unwrap();
    assert_eq!(pure_verified.active_witness_epoch, 2);
    assert_eq!(pure_verified.head_seq, 25);
    assert_eq!(pure_verified.head_chain_acc_hash, accs[24]);
}

// ---------------------------------------------------------------------------
// Scenario 4 & 5: StrictChain fork inspect, signed reconciliation, non-LWW replay & durable fencing
// ---------------------------------------------------------------------------
#[test]
fn e2e_04_strict_chain_fork_inspect_and_signed_reconciliation() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("e2e04.redb")).unwrap();
    let w1 = key(1);
    let w2 = key(2);
    let op1 = key(40);
    let op2 = key(41);
    let op3 = key(42);
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &[&w1],
        policy(10, 0, &[]),
        "e2e04",
    );
    store.put_genesis(&genesis).unwrap();

    let (prefix, accs) = append_from_genesis(&store, &genesis, &w1, 5);

    // Equivocate at seq 6: Branch 1 (len 3: seq 6..=8) vs Branch 2 (len 2: seq 6..=7 with BlobRef).
    let b1_6 = sign_entry(
        &genesis,
        &w1,
        6,
        vec![prefix[4].id],
        None,
        0,
        inline("b1-6"),
    );
    let b1_7 = sign_entry(&genesis, &w1, 7, vec![b1_6.id], None, 0, inline("b1-7"));
    let b1_8 = sign_entry(&genesis, &w1, 8, vec![b1_7.id], None, 0, inline("b1-8"));
    let b2_6 = sign_entry(
        &genesis,
        &w1,
        6,
        vec![prefix[4].id],
        None,
        0,
        JournalPayload::BlobRef(blob_ref(0x91)),
    );
    let b2_7 = sign_entry(&genesis, &w1, 7, vec![b2_6.id], None, 0, inline("b2-7"));
    store
        .ingest_entries_batch(&[b1_6, b1_7, b1_8, b2_6, b2_7])
        .unwrap();

    let forked = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        forked.status,
        JournalStatus::Forked { fork_seq: 6, .. }
    ));

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.common_ancestor_seq, 5);
    assert_eq!(insp.common_ancestor_chain_acc, accs[4]);
    assert_eq!(insp.report.diverging_diffs.len(), 3);
    assert_eq!(insp.report.affected_summary.affected_blob_refs.len(), 1);

    // Choose whichever branch has 3 entries (len 3) as surviving, replay the 2 losing entries under W2!
    let surviving_selector = if insp.report.branch_a.entry_count == 3 {
        ForkBranchSelector::BranchA
    } else {
        ForkBranchSelector::BranchB
    };
    let surviving = insp.report.branch(surviving_selector);
    let archived = insp.report.branch(surviving_selector.opposite());
    let surviving_acc = surviving
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let receipt = build_archived_branch_receipt(&insp.report, surviving_selector, None).unwrap();
    let steps: Vec<ReintegrationAction> = archived
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| ReintegrationAction::ReplayAsSuccessor {
            source_entry_id: e.entry_id,
            source_payload_digest: e.payload_digest,
            target_seq_offset: (i as u64) + 1,
        })
        .collect();
    let plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: genesis.id,
        fork_proof_digest: insp.report.fork_proof_digest,
        archived_branch_digest: receipt.archived_branch_digest,
        steps,
    };

    let lost0 = store
        .get_entry(&archived.entries[0].entry_id)
        .unwrap()
        .unwrap();
    let lost1 = store
        .get_entry(&archived.entries[1].entry_id)
        .unwrap()
        .unwrap();
    let r9 = sign_entry(
        &genesis,
        &w2,
        9,
        vec![surviving.head_entry_id],
        None,
        1,
        lost0.entry.payload,
    );
    let r10 = sign_entry(&genesis, &w2, 10, vec![r9.id], None, 1, lost1.entry.payload);

    let op_policy = ForkResolutionPolicy::operator_quorum(
        2,
        BTreeSet::from([
            op1.verifying_key().to_bytes(),
            op2.verifying_key().to_bytes(),
            op3.verifying_key().to_bytes(),
        ]),
    )
    .unwrap();
    let res = JournalForkResolution::sign(
        JournalForkResolutionPayload {
            v: JOURNAL_RECONCILE_WIRE_VERSION,
            resolution_nonce: [0xA1; 16],
            journal_id: genesis.id,
            fork_proof_digest: insp.report.fork_proof_digest,
            common_ancestor_seq: 5,
            common_ancestor_id: prefix[4].id,
            surviving_branch: surviving_selector,
            surviving_head_seq: surviving.head_seq,
            surviving_head_id: surviving.head_entry_id,
            surviving_head_chain_acc_hash: surviving_acc,
            surviving_branch_digest: surviving.branch_digest,
            archived_branch_receipt: receipt,
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
                fenced_writer_key: w1.verifying_key().to_bytes(),
                fenced_after_seq: surviving.head_seq,
            },
            replacement_writer_set: Some(WriterSetSpec {
                epoch: 1,
                writers: BTreeSet::from([w2.verifying_key().to_bytes()]),
            }),
            reintegration_plan: Some(plan),
            reason: "e2e04 reconcile + replay".to_owned(),
        },
        &[&op1, &op3],
        &op_policy,
    )
    .unwrap();

    let ReconcileOutcome::Reconciled(rec) = store
        .maintenance()
        .reconcile_fork(&res, &op_policy, &[r9, r10.clone()])
        .unwrap()
    else {
        panic!("expected Reconciled");
    };
    assert_eq!(rec.archived_entry_ids.len(), 2);
    assert_eq!(rec.reintegration_entry_ids.len(), 2);

    let clean = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        clean.status,
        JournalStatus::Clean { head_seq: 10, heads, .. } if heads == vec![r10.id]
    ));
}

#[test]
fn e2e_05_writer_key_fencing_blocks_replayed_losing_branch_and_new_writes() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e05.redb");
    let w1 = key(1);
    let w2 = key(2);
    let op = key(40);
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &[&w1],
        policy(10, 0, &[]),
        "e2e05",
    );
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    let (prefix, _) = append_from_genesis(&store, &genesis, &w1, 2);
    let f1 = sign_entry(&genesis, &w1, 3, vec![prefix[1].id], None, 0, inline("f1"));
    let f2 = sign_entry(&genesis, &w1, 3, vec![prefix[1].id], None, 0, inline("f2"));
    store.ingest_entries_batch(&[f1, f2]).unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let losing_entry = store
        .get_entry(&insp.report.branch_b.entries[0].entry_id)
        .unwrap()
        .unwrap();
    let (res, op_policy) = sign_simple_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x51,
        &w1,
        &w2,
        1,
        &op,
        "fence W1",
    );
    store
        .maintenance()
        .reconcile_fork(&res, &op_policy, &[])
        .unwrap();

    // Reopen fresh handle to verify durability of the writer fence!
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    assert!(
        reopened
            .maintenance()
            .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
            .unwrap()
    );

    // 1) Re-ingesting archived losing entry -> WriterKeyFenced.
    assert!(matches!(
        reopened.ingest_entry(&losing_entry),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    // 2) New W1 entry at seq 4 -> WriterKeyFenced.
    let w1_seq4 = sign_entry(
        &genesis,
        &w1,
        4,
        vec![insp.report.branch_a.head_entry_id],
        None,
        0,
        inline("rogue"),
    );
    assert!(matches!(
        reopened.ingest_entry(&w1_seq4),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    // 3) Mixed batch [W2 valid, W1 fenced] aborts atomically (W2 NOT inserted)!
    let w2_seq4 = sign_entry(
        &genesis,
        &w2,
        4,
        vec![insp.report.branch_a.head_entry_id],
        None,
        1,
        inline("good-w2"),
    );
    assert!(matches!(
        reopened.ingest_entries_batch(&[w2_seq4.clone(), w1_seq4]),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    assert!(reopened.get_entry(&w2_seq4.id).unwrap().is_none());
    // 4) Valid W2 entry alone succeeds!
    reopened.ingest_entry(&w2_seq4).unwrap();
    let replay = reopened
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        replay.status,
        JournalStatus::Clean { head_seq: 4, .. }
    ));
}

// ---------------------------------------------------------------------------
// Scenario 6: CausalDag same-author fork reconciliation
// ---------------------------------------------------------------------------
#[test]
fn e2e_06_causal_dag_same_author_fork_reconciliation() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("e2e06.redb")).unwrap();
    let w_a = key(50);
    let w_b = key(51);
    let op = key(52);
    let genesis = make_genesis(
        JournalMode::CausalDag,
        &[&w_a, &w_b],
        policy(10, 0, &[]),
        "e2e06",
    );
    store.put_genesis(&genesis).unwrap();

    let a1 = sign_entry(&genesis, &w_a, 1, vec![genesis.id], None, 0, inline("a1"));
    let b1 = sign_entry(&genesis, &w_b, 1, vec![genesis.id], None, 0, inline("b1"));
    let a2_left = sign_entry(&genesis, &w_a, 2, vec![a1.id], None, 0, inline("a2-left"));
    let a2_right = sign_entry(&genesis, &w_a, 2, vec![a1.id], None, 0, inline("a2-right"));
    store
        .ingest_entries_batch(&[a1, b1.clone(), a2_left, a2_right])
        .unwrap();

    assert!(matches!(
        store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap()
            .status,
        JournalStatus::Forked { fork_seq: 2, .. }
    ));

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let (res, op_policy) = sign_simple_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x61,
        &w_a,
        &w_b,
        1,
        &op,
        "e2e06 fence DAG writer A",
    );
    store
        .maintenance()
        .reconcile_fork(&res, &op_policy, &[])
        .unwrap();

    // W_B merges clean state at epoch 1; W_A is durably fenced!
    let b2 = sign_entry(
        &genesis,
        &w_b,
        2,
        vec![b1.id, insp.report.branch_a.head_entry_id],
        None,
        1,
        inline("b2-merge"),
    );
    store.ingest_entry(&b2).unwrap();
    let a3 = sign_entry(&genesis, &w_a, 3, vec![b2.id], None, 0, inline("a3-fenced"));
    assert!(matches!(
        store.ingest_entry(&a3),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));

    let clean = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        clean.status,
        JournalStatus::Clean { head_seq: 3, .. }
    ));
    assert_eq!(clean.applied_entries.len(), 4);
}

// ---------------------------------------------------------------------------
// Scenario 7: Rollback high-water pin protection during reconcile & prune
// ---------------------------------------------------------------------------
#[test]
fn e2e_07_rollback_pin_protection_during_reconcile_and_prune() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("e2e07.redb")).unwrap();
    let w1 = key(1);
    let w2 = key(2);
    let wit = key(10);
    let op = key(40);
    let p0 = policy(5, 1, &[&wit]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "e2e07");
    store.put_genesis(&genesis).unwrap();

    let (prefix, _) = append_from_genesis(&store, &genesis, &w1, 2);
    let f1 = sign_entry(
        &genesis,
        &w1,
        3,
        vec![prefix[1].id],
        None,
        0,
        inline("hw-1"),
    );
    let f2 = sign_entry(
        &genesis,
        &w1,
        3,
        vec![prefix[1].id],
        None,
        0,
        inline("hw-2"),
    );
    store.ingest_entries_batch(&[f1, f2]).unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let acc_a = advance_chain_acc(
        &insp.common_ancestor_chain_acc,
        &insp.report.branch_a.entries[0].entry_id,
    );

    // Pin local high-water on Branch A!
    store
        .pin_high_water(
            &genesis.id,
            JournalHighWater {
                seq: 3,
                entry_id: insp.report.branch_a.head_entry_id,
                chain_acc_hash: acc_a,
            },
        )
        .unwrap();
    let insp2 = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert!(insp2.branch_a_compatible_with_hw);
    assert!(!insp2.branch_b_compatible_with_hw);

    // Selecting Branch B contradicts local high-water -> RollbackDetected!
    let (bad_res, op_policy) = sign_simple_resolution(
        &genesis,
        &insp2,
        ForkBranchSelector::BranchB,
        0x71,
        &w1,
        &w2,
        1,
        &op,
        "attempt rollback to B",
    );
    assert!(matches!(
        store
            .maintenance()
            .reconcile_fork(&bad_res, &op_policy, &[]),
        Err(JournalMaintenanceError::Journal(
            JournalError::RollbackDetected { pinned_seq: 3, .. }
        ))
    ));

    // Selecting Branch A succeeds and preserves high-water!
    let (good_res, op_policy2) = sign_simple_resolution(
        &genesis,
        &insp2,
        ForkBranchSelector::BranchA,
        0x72,
        &w1,
        &w2,
        1,
        &op,
        "reconcile consistent with hw",
    );
    store
        .maintenance()
        .reconcile_fork(&good_res, &op_policy2, &[])
        .unwrap();

    // Also verify high-water pin prevents pruning against a mismatched fake high-water seq 99!
    store
        .pin_high_water(
            &genesis.id,
            JournalHighWater {
                seq: 99,
                entry_id: blob_ref(0x99),
                chain_acc_hash: [0x99; 32],
            },
        )
        .unwrap();
    let cp2 = make_checkpoint(
        &genesis,
        &w1,
        &prefix[1],
        advance_chain_acc(
            &advance_chain_acc(&genesis_chain_acc(&genesis.id), &prefix[0].id),
            &prefix[1].id,
        ),
        None,
        None,
        &[&wit],
    );
    store.ingest_checkpoint(&cp2).unwrap();
    let tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp2, 0, &p0, None, None, "prune behind hw").unwrap(),
        0,
        &p0,
        &[&wit],
    )
    .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb, 100),
        Err(JournalMaintenanceError::Journal(
            JournalError::RollbackDetected { pinned_seq: 99, .. }
        ))
    ));
}

// ---------------------------------------------------------------------------
// Scenario 8: Full combined lifecycle (handover -> prune -> fork -> reconcile -> handover -> prune)
// ---------------------------------------------------------------------------
#[test]
fn e2e_08_full_lifecycle_handover_prune_fork_reconcile_handover_prune() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e08.redb");
    let w1 = key(1);
    let w2 = key(2);
    let wit0 = key(10);
    let wit1 = key(20);
    let wit2 = key(30);
    let op = key(40);
    let p0 = policy(4, 1, &[&wit0]);
    let p1 = policy(4, 1, &[&wit1]);
    let p2 = policy(4, 1, &[&wit2]);

    let genesis = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "e2e08");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    // 1) Append entries 1..=8 under W1 (epoch 0).
    let (e_1_8, acc_1_8) = append_from_genesis(&store, &genesis, &w1, 8);

    // 2) Handover witness 0 -> 1 at seq 4 & prune 1..=4.
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &e_1_8[3],
        acc_1_8[3],
        None,
        &p0,
        &[&wit0],
        p1.clone(),
        &[&wit1],
    );
    store.maintenance().apply_witness_handover(&h01).unwrap();
    let cp4 = make_checkpoint(&genesis, &w1, &e_1_8[3], acc_1_8[3], None, None, &[&wit1]);
    store.ingest_checkpoint(&cp4).unwrap();
    let tomb4 = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp4, 1, &p1, None, None, "prune 1..=4").unwrap(),
        1,
        &p1,
        &[&wit1],
    )
    .unwrap();
    store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb4, 100)
        .unwrap();

    // 3) Fork at seq 9 (W1 equivocates with two length-2 branches 9..=10).
    let left_seq9 = sign_entry(&genesis, &w1, 9, vec![e_1_8[7].id], None, 0, inline("fa9"));
    let left_seq10 = sign_entry(
        &genesis,
        &w1,
        10,
        vec![left_seq9.id],
        None,
        0,
        inline("fa10"),
    );
    let right_seq9 = sign_entry(&genesis, &w1, 9, vec![e_1_8[7].id], None, 0, inline("fb9"));
    let right_seq10 = sign_entry(
        &genesis,
        &w1,
        10,
        vec![right_seq9.id],
        None,
        0,
        inline("fb10"),
    );
    store
        .ingest_entries_batch(&[left_seq9, left_seq10, right_seq9, right_seq10])
        .unwrap();

    // 4) Reconcile fork: keep BranchA (9..=10), fence W1, promote W2 at writer epoch 1!
    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let acc_win = insp
        .report
        .branch_a
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    let (res, op_policy) = sign_simple_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x88,
        &w1,
        &w2,
        1,
        &op,
        "e2e08 fence W1 -> W2",
    );
    store
        .maintenance()
        .reconcile_fork(&res, &op_policy, &[])
        .unwrap();

    // 5) W2 appends seq 11..=16 at writer epoch 1!
    let mut prior_all = e_1_8;
    prior_all.push(
        store
            .get_entry(&insp.report.branch_a.entries[0].entry_id)
            .unwrap()
            .unwrap(),
    );
    prior_all.push(
        store
            .get_entry(&insp.report.branch_a.entries[1].entry_id)
            .unwrap()
            .unwrap(),
    );
    let (e_11_16, acc_11_16) = append_strict_entries(
        &store,
        &genesis,
        &w2,
        1,
        11,
        6,
        insp.report.branch_a.head_entry_id,
        acc_win,
        &prior_all,
    );

    // 6) Handover witness 1 -> 2 at seq 12, checkpoint cp12, prune 1..=12!
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &e_11_16[1],
        acc_11_16[1],
        None,
        &p1,
        &[&wit1],
        p2.clone(),
        &[&wit2],
    );
    store.maintenance().apply_witness_handover(&h12).unwrap();
    let cp12 = make_checkpoint(
        &genesis,
        &w2,
        &e_11_16[1],
        acc_11_16[1],
        Some(cp4.id),
        None,
        &[&wit2],
    );
    store.ingest_checkpoint(&cp12).unwrap();
    let tomb12 = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(
            &cp12,
            2,
            &p2,
            Some(tomb4.tombstone_id().unwrap()),
            None,
            "prune 1..=12",
        )
        .unwrap(),
        2,
        &p2,
        &[&wit2],
    )
    .unwrap();
    store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb12, 200)
        .unwrap();

    // 7) Reopen fresh DB handle and verify everything end-to-end!
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    let verified = reopened
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(verified.applied_entries.len(), 4); // seq 13..=16
    assert!(matches!(
        verified.status,
        JournalStatus::Clean { head_seq: 16, chain_acc_hash, .. } if chain_acc_hash == acc_11_16[5]
    ));
    assert!(
        reopened
            .bisect_to_seq(&genesis.id, &e_11_16[5].id, 10)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        reopened
            .bisect_to_seq(&genesis.id, &e_11_16[5].id, 14)
            .unwrap()
            .unwrap()
            .id,
        e_11_16[3].id
    );
    assert!(
        reopened
            .maintenance()
            .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
            .unwrap()
    );
}

// ---------------------------------------------------------------------------
// Scenario 9: CLI graph_journal JSON & TSV end-to-end workflow
// ---------------------------------------------------------------------------
#[test]
fn e2e_09_cli_graph_journal_json_and_tsv_workflow() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("e2e09.redb");
    let w1 = key(1);
    let w2 = key(2);
    let wit0 = key(10);
    let wit1 = key(11);
    let op = key(40);
    let p0 = policy(4, 1, &[&wit0]);
    let p1 = policy(4, 1, &[&wit1]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "e2e09");

    let (entries, accs) = {
        let store = GraphJournalStore::open(&db_path).unwrap();
        store.put_genesis(&genesis).unwrap();
        append_from_genesis(&store, &genesis, &w1, 4)
    };

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&wit0],
        p1.clone(),
        &[&wit1],
    );
    let h_path = dir.path().join("h01.cbor");
    fs::write(&h_path, h01.to_canonical_cbor().unwrap()).unwrap();
    let cp2 = make_checkpoint(&genesis, &w1, &entries[1], accs[1], None, None, &[&wit1]);
    GraphJournalStore::open(&db_path)
        .unwrap()
        .ingest_checkpoint(&cp2)
        .unwrap();

    let jid_hex = hex_encode(genesis.id.content_id().digest());
    let h_json: serde_json::Value = serde_json::from_str(
        &run_graph_journal(&GraphJournalAction::HandoverApply {
            store_path: db_path.clone(),
            handover_cbor: h_path,
            json: true,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(h_json["outcome"], "applied");
    assert_eq!(h_json["active_epoch"], 1);

    let tomb = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp2, 1, &p1, None, None, "cli prune").unwrap(),
        1,
        &p1,
        &[&wit1],
    )
    .unwrap();
    let t_path = dir.path().join("tomb.cbor");
    fs::write(&t_path, tomb.to_canonical_cbor().unwrap()).unwrap();
    let p_json: serde_json::Value = serde_json::from_str(
        &run_graph_journal(&GraphJournalAction::PrunePrefix {
            store_path: db_path.clone(),
            tombstone_cbor: t_path,
            now_mono_ms: 100,
            json: true,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(p_json["outcome"], "pruned");
    assert_eq!(p_json["pruned_through_seq"], 2);

    // Induce fork & reconcile via CLI.
    {
        let store = GraphJournalStore::open(&db_path).unwrap();
        let fa = sign_entry(&genesis, &w1, 5, vec![entries[3].id], None, 0, inline("a"));
        let fb = sign_entry(&genesis, &w1, 5, vec![entries[3].id], None, 0, inline("b"));
        store.ingest_entries_batch(&[fa, fb]).unwrap();
    }

    let insp_json: serde_json::Value = serde_json::from_str(
        &run_graph_journal(&GraphJournalAction::InspectFork {
            store_path: db_path.clone(),
            journal_id: jid_hex.clone(),
            json: true,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(insp_json["fork_seq"], 5);

    let insp = GraphJournalStore::open(&db_path)
        .unwrap()
        .maintenance()
        .inspect_fork(&genesis.id)
        .unwrap();
    let (res, _op_policy) = sign_simple_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x91,
        &w1,
        &w2,
        1,
        &op,
        "e2e09 cli",
    );
    let r_path = dir.path().join("res.cbor");
    fs::write(&r_path, res.to_canonical_cbor().unwrap()).unwrap();
    let r_json: serde_json::Value = serde_json::from_str(
        &run_graph_journal(&GraphJournalAction::ReconcileFork {
            store_path: db_path.clone(),
            resolution_cbor: r_path,
            quorum_m: 1,
            operator_keys: vec![hex_encode(&op.verifying_key().to_bytes())],
            reintegration_entry_files: Vec::new(),
            json: true,
        })
        .unwrap(),
    )
    .unwrap();
    assert_eq!(r_json["outcome"], "reconciled");

    let status_tsv = run_graph_journal(&GraphJournalAction::Status {
        store_path: db_path,
        journal_id: jid_hex,
        trust: "quorum".to_owned(),
        json: false,
    })
    .unwrap();
    assert!(status_tsv.contains("status\tclean\n"));
    assert!(status_tsv.contains("active_witness_epoch\t1\n"));
    assert!(status_tsv.contains("pruned_through_seq\t2\n"));
    assert!(status_tsv.contains("fenced_writers\t1\n"));
}

// ---------------------------------------------------------------------------
// Scenario 10: Adversarial weak keys, domain replay, silent-drop LWW & CBOR strictness
// ---------------------------------------------------------------------------
#[test]
fn e2e_10_adversarial_weak_keys_tampered_records_and_non_lww_rejection() {
    // 1) All 8 EIGHT_TORSION weak keys rejected in both handover & reconcile.
    for weak_hex in EIGHT_TORSION_HEX {
        let weak = hex32(weak_hex);
        assert!(matches!(
            verify_handover_public_key(&weak, "weak"),
            Err(HandoverError::WeakKey { field: "weak" })
        ));
        assert!(matches!(
            verify_reconcile_public_key(&weak, "weak"),
            Err(ReconcileError::WeakKey { field: "weak" })
        ));
    }

    // 2) Domain separation: outgoing handover sig cannot replay as incoming ack on overlapping key.
    let writer = key(1);
    let shared_w = key(10);
    let p0 = policy(4, 1, &[&shared_w]);
    let p1 = policy(8, 1, &[&shared_w]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "e2e10");
    let e1 = sign_entry(
        &genesis,
        &writer,
        1,
        vec![genesis.id],
        None,
        0,
        inline("e1"),
    );
    let acc1 = advance_chain_acc(&genesis_chain_acc(&genesis.id), &e1.id);
    assert_ne!(
        HANDOVER_OUTGOING_SIGNING_DOMAIN,
        HANDOVER_INCOMING_SIGNING_DOMAIN
    );
    let mut h = make_handover(
        &genesis,
        0,
        None,
        &e1,
        acc1,
        None,
        &p0,
        &[&shared_w],
        p1,
        &[&shared_w],
    );
    h.next_epoch_sigs = h.prev_epoch_sigs.clone();
    assert!(matches!(
        h.verify_against_policy(&p0),
        Err(HandoverError::InvalidSignature {
            field: "next_epoch_sigs",
            index: 0
        })
    ));

    // 3) Closed CBOR rejects trailing bytes & unknown fields.
    let mut cbor = h.to_canonical_cbor().unwrap();
    cbor.push(0x00);
    assert!(WitnessHandoverCheckpoint::decode_canonical(&cbor).is_err());
    let Value::Map(mut pairs) = decode_canonical(&h.payload.to_canonical_cbor().unwrap()).unwrap()
    else {
        panic!("expected map");
    };
    pairs.push((Value::Text("unknown_key".to_owned()), Value::UInt(42)));
    assert!(matches!(
        WitnessHandoverPayload::decode_canonical(&encode_canonical(&Value::Map(pairs)).unwrap()),
        Err(HandoverError::UnknownField { .. })
    ));

    // 4) Non-LWW silent-drop reintegration plan & equivocating signer self-approval rejected!
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("e2e10.redb")).unwrap();
    store.put_genesis(&genesis).unwrap();
    let e1_b = sign_entry(
        &genesis,
        &writer,
        1,
        vec![genesis.id],
        None,
        0,
        inline("e1-fork"),
    );
    let e2_b = sign_entry(
        &genesis,
        &writer,
        2,
        vec![e1_b.id],
        None,
        0,
        inline("e2-fork"),
    );
    store.ingest_entries_batch(&[e1, e1_b, e2_b]).unwrap();
    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();

    let (surv_sel, arch_sel) = if insp.report.branch_a.entry_count == 1 {
        (ForkBranchSelector::BranchA, ForkBranchSelector::BranchB)
    } else {
        (ForkBranchSelector::BranchB, ForkBranchSelector::BranchA)
    };
    let surv = insp.report.branch(surv_sel);
    let arch = insp.report.branch(arch_sel);
    let receipt = build_archived_branch_receipt(&insp.report, surv_sel, None).unwrap();
    // Drop second entry of archived branch -> ReintegrationMismatch!
    let incomplete_plan = BranchReintegrationPlan {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        journal_id: genesis.id,
        fork_proof_digest: insp.report.fork_proof_digest,
        archived_branch_digest: receipt.archived_branch_digest,
        steps: vec![ReintegrationAction::ArchiveOnly {
            source_entry_id: arch.entries[0].entry_id,
            rationale: "silently drop second entry".to_owned(),
        }],
    };
    let payload_bad_plan = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0xEE; 16],
        journal_id: genesis.id,
        fork_proof_digest: insp.report.fork_proof_digest,
        common_ancestor_seq: 0,
        common_ancestor_id: genesis.id,
        surviving_branch: surv_sel,
        surviving_head_seq: surv.head_seq,
        surviving_head_id: surv.head_entry_id,
        surviving_head_chain_acc_hash: advance_chain_acc(
            &genesis_chain_acc(&genesis.id),
            &surv.head_entry_id,
        ),
        surviving_branch_digest: surv.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: genesis.id,
            scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
            fenced_writer_key: writer.verifying_key().to_bytes(),
            fenced_after_seq: surv.head_seq,
        },
        replacement_writer_set: None,
        reintegration_plan: Some(incomplete_plan),
        reason: "incomplete plan".to_owned(),
    };
    assert!(matches!(
        payload_bad_plan.validate(),
        Err(ReconcileError::ReintegrationMismatch { .. })
    ));

    // Equivocating writer self-approval rejected!
    let mut payload_self = payload_bad_plan;
    payload_self.reintegration_plan = None;
    let self_pol = ForkResolutionPolicy::operator_quorum(
        1,
        BTreeSet::from([writer.verifying_key().to_bytes()]),
    )
    .unwrap();
    assert!(matches!(
        JournalForkResolution::sign(payload_self, &[&writer], &self_pol),
        Err(ReconcileError::EquivocatingSignerForbidden)
    ));
}

proptest! {
    #![proptest_config(proptest_cfg(16))]

    // Scenario 11: Randomized fork/reconcile/fence/archive lifecycle incl. 3-way equivocation.
    #[test]
    fn e2e_11_proptest_fork_reconcile_fence_and_archive_lifecycle(
        prefix_len in 2usize..=4usize,
        a_len in 1usize..=2usize,
        b_len in 1usize..=2usize,
        pick_b in any::<bool>(),
        with_third_equiv in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("e2e11.redb");
        let w1 = key(11);
        let w2 = key(12);
        let op = key(13);
        let genesis = make_genesis(JournalMode::StrictChain, &[&w1], policy(10, 0, &[]), "e2e11");
        let store = GraphJournalStore::open(&db_path).unwrap();
        store.put_genesis(&genesis).unwrap();

        let mut batch = Vec::new();
        let mut prev = genesis.id;
        let mut pfx_acc = genesis_chain_acc(&genesis.id);
        for seq in 1..=(prefix_len as u64) {
            let e = sign_entry(&genesis, &w1, seq, vec![prev], None, 0, inline(&format!("p{seq}")));
            pfx_acc = advance_chain_acc(&pfx_acc, &e.id);
            prev = e.id;
            batch.push(e);
        }
        let fork_seq = (prefix_len as u64) + 1;
        let mut roots = vec![
            sign_entry(&genesis, &w1, fork_seq, vec![prev], None, 0, inline("f-left")),
            sign_entry(&genesis, &w1, fork_seq, vec![prev], None, 0, inline("f-right")),
        ];
        if with_third_equiv {
            roots.push(sign_entry(&genesis, &w1, fork_seq, vec![prev], None, 0, inline("f-third")));
        }
        roots.sort_by_key(|e| *e.id.content_id().digest());
        let mut br_a = vec![roots[0].clone()];
        for step in 1..a_len {
            let p = br_a[step - 1].id;
            br_a.push(sign_entry(&genesis, &w1, fork_seq + step as u64, vec![p], None, 0, inline(&format!("a{step}"))));
        }
        let mut br_b = vec![roots[1].clone()];
        for step in 1..b_len {
            let p = br_b[step - 1].id;
            br_b.push(sign_entry(&genesis, &w1, fork_seq + step as u64, vec![p], None, 0, inline(&format!("b{step}"))));
        }
        batch.extend(br_a.iter().cloned());
        batch.extend(br_b.iter().cloned());
        if with_third_equiv {
            batch.push(roots[2].clone());
        }
        store.ingest_entries_batch(&batch).unwrap();

        let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
        let sel = if pick_b { ForkBranchSelector::BranchB } else { ForkBranchSelector::BranchA };
        let (res, op_pol) = sign_simple_resolution(&genesis, &insp, sel, 0xB1, &w1, &w2, 1, &op, "prop");
        store.maintenance().reconcile_fork(&res, &op_pol, &[]).unwrap();

        let (win, lose) = if pick_b { (&br_b, &br_a) } else { (&br_a, &br_b) };
        let win_head = win[win.len() - 1].id;
        let win_seq = win[win.len() - 1].entry.seq;
        let post = sign_entry(&genesis, &w2, win_seq + 1, vec![win_head], None, 1, inline("post-w2"));
        store.ingest_entry(&post).unwrap();
        let exp_acc = win.iter().chain(std::iter::once(&post)).fold(pfx_acc, |a, e| advance_chain_acc(&a, &e.id));

        drop(store);
        let reopened = GraphJournalStore::open(&db_path).unwrap();
        let clean = reopened.verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly).unwrap();
        let is_clean = matches!(
            clean.status,
            JournalStatus::Clean { head_seq, chain_acc_hash, .. }
                if head_seq == win_seq + 1 && chain_acc_hash == exp_acc
        );
        prop_assert!(is_clean, "unexpected replay status: {:?}", clean.status);
        let rogue = sign_entry(&genesis, &w1, win_seq + 2, vec![post.id], None, 0, inline("rogue"));
        let is_fenced = matches!(
            reopened.ingest_entry(&rogue),
            Err(GraphJournalStoreError::WriterKeyFenced { .. })
        );
        prop_assert!(is_fenced, "expected fenced writer rejection");
        let archived = reopened.maintenance().list_archived_fork_entries(&genesis.id).unwrap();
        prop_assert_eq!(archived.len(), lose.len());
        for le in lose {
            prop_assert!(reopened.get_entry(&le.id).unwrap().is_none());
            prop_assert!(archived.iter().any(|a| a.entry_id == le.id && a.envelope_bytes == le.envelope.canonical_bytes().unwrap()));
        }
    }
}
