//! Unit, persistence, crash/reopen, tamper, and adversarial suites for
//! [`super`].

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry,
    JournalGenesis, JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, VerificationMode,
    WitnessAttestation, WriterSetSpec, advance_chain_acc, expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    HandoverError, HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload,
    PrefixPruneTombstone, WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::graph::journal_reconcile::{
    BranchReintegrationPlan, ForkBranchSelector, ForkResolutionPolicy,
    JOURNAL_RECONCILE_WIRE_VERSION, JournalForkResolution, JournalForkResolutionPayload,
    ReintegrationAction, WriterKeyFence, build_archived_branch_receipt, journal_scope_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_core::tuple::{TupleValue, decode as decode_tuple};
use proptest::prelude::*;
use tempfile::tempdir;

use crate::graph_gc::{BlobObjectId, PartitionGcBarrier, PinHoldReason};
use crate::graph_journal_store::{GraphJournalStore, GraphJournalStoreError};

use super::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn writer_prev_tuples(store: &GraphJournalStore, journal_id: &JournalId) -> Vec<Vec<TupleValue>> {
    let read = store.begin_read().unwrap();
    let tbl = read.open_table(GJ_BY_WRITER_PREV).unwrap();
    let prefix = TupleEncoder::new()
        .bytes(journal_id.content_id().digest())
        .build();
    tbl.range((Bound::Included(prefix.as_slice()), Bound::Unbounded))
        .unwrap()
        .map(|row| row.unwrap().0.value().to_vec())
        .take_while(|k| k.starts_with(&prefix))
        .map(|k| decode_tuple(&k).unwrap())
        .collect()
}

fn count_writer_prev_rows_up_to(
    store: &GraphJournalStore,
    journal_id: &JournalId,
    max_seq: u64,
) -> usize {
    writer_prev_tuples(store, journal_id)
        .into_iter()
        .filter(|t| {
            matches!(t.get(3), Some(TupleValue::Int(s)) if u64::try_from(*s).is_ok_and(|u| u <= max_seq))
        })
        .count()
}

fn has_writer_prev_row_for_entry(
    store: &GraphJournalStore,
    journal_id: &JournalId,
    entry_id: &EnvelopeId,
) -> bool {
    let target = entry_id.content_id().digest().as_slice();
    writer_prev_tuples(store, journal_id)
        .into_iter()
        .any(|t| matches!(t.get(4), Some(TupleValue::Bytes(eid)) if eid.as_slice() == target))
}

fn tamper_cbor_map_field(bytes: &[u8], field: &str, new_val: &Value) -> Vec<u8> {
    let Value::Map(mut pairs) = decode_canonical(bytes).unwrap() else {
        panic!("expected canonical CBOR map");
    };
    let mut replaced = false;
    for (k, v) in &mut pairs {
        if matches!(k, Value::Text(s) if s == field) {
            *v = new_val.clone();
            replaced = true;
        }
    }
    assert!(replaced, "field {field} not found in CBOR map");
    encode_canonical(&Value::Map(pairs)).unwrap()
}

fn overwrite_high_water(store: &GraphJournalStore, journal_id: &JournalId, hw: &JournalHighWater) {
    put_table_bytes(
        store,
        GJ_HIGH_WATER,
        journal_id.content_id().digest().as_slice(),
        &hw.to_cbor_bytes().unwrap(),
    );
}

fn put_table_bytes(
    store: &GraphJournalStore,
    table: redb::TableDefinition<'_, &'static [u8], &'static [u8]>,
    key: &[u8],
    val: &[u8],
) {
    let txn = store.begin_write().unwrap();
    txn.open_table(table).unwrap().insert(key, val).unwrap();
    txn.commit().unwrap();
}

fn tamper_table_field(
    store: &GraphJournalStore,
    table: redb::TableDefinition<'_, &'static [u8], &'static [u8]>,
    key: &[u8],
    field: &str,
    new_val: &Value,
) -> Vec<u8> {
    let txn = store.begin_write().unwrap();
    let orig = {
        let mut tbl = txn.open_table(table).unwrap();
        let orig = tbl.get(key).unwrap().unwrap().value().to_vec();
        let bad = tamper_cbor_map_field(&orig, field, new_val);
        tbl.insert(key, bad.as_slice()).unwrap();
        orig
    };
    txn.commit().unwrap();
    orig
}

fn remove_table_row(
    store: &GraphJournalStore,
    table: redb::TableDefinition<'_, &'static [u8], &'static [u8]>,
    key: &[u8],
) -> Vec<u8> {
    let txn = store.begin_write().unwrap();
    let orig = {
        let mut tbl = txn.open_table(table).unwrap();
        let orig = tbl.get(key).unwrap().unwrap().value().to_vec();
        tbl.remove(key).unwrap();
        orig
    };
    txn.commit().unwrap();
    orig
}

fn sign_branch_resolution(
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
    let res = JournalForkResolution::sign(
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
            reason: "store test reconcile".to_owned(),
        },
        ops,
        &policy,
    )
    .unwrap();
    (res, policy)
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn graph_id(seed: u8) -> LogicalGraphId {
    LogicalGraphId::new([seed; 32])
}

fn policy_of(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn make_genesis(
    mode: JournalMode,
    writers_list: &[&SigningKey],
    policy: JournalCheckpointPolicy,
    tag: &str,
) -> OpenedJournalGenesis {
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(graph_id(1), "test/genesis", "owner", writers_list[0])
    .unwrap()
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
    .sign(graph_id(2), "test/entry", "writer", writer)
    .unwrap()
}

fn inline_payload(label: &str) -> JournalPayload {
    JournalPayload::InlineCbor(encode_canonical(&Value::Text(label.to_owned())).unwrap())
}

fn inline_e(
    g: &OpenedJournalGenesis,
    w: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    ep: u64,
    label: &str,
) -> OpenedJournalEntry {
    sign_entry(g, w, seq, vec![prev], None, ep, inline_payload(label))
}

fn tomb_cp(
    cp: &OpenedJournalCheckpoint,
    ep: u64,
    pol: &JournalCheckpointPolicy,
    wits: &[&SigningKey],
    prev: Option<id_core::graph::journal_handover::PruneTombstoneId>,
    reason: &str,
) -> PrefixPruneTombstone {
    let payload = PrefixPrunePayload::from_checkpoint(cp, ep, pol, prev, None, reason).unwrap();
    PrefixPruneTombstone::sign(payload, ep, pol, wits).unwrap()
}

const fn hw(
    seq: u64,
    entry_id: EnvelopeId,
    chain_acc_hash: [u8; DIGEST_BYTES],
) -> JournalHighWater {
    JournalHighWater {
        seq,
        entry_id,
        chain_acc_hash,
    }
}

fn pin_spec(
    journal_id: JournalId,
    pin_id: &str,
    retain_from_seq: u64,
    reason: JournalPinReason,
    created_mono_ms: u64,
    expires_at_mono_ms: Option<u64>,
) -> JournalRetentionPin {
    JournalRetentionPin {
        journal_id,
        pin_id: pin_id.to_owned(),
        retain_from_seq,
        reason,
        created_mono_ms,
        expires_at_mono_ms,
    }
}

fn build_chain_with_skips(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    count: usize,
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    let mut entries: Vec<OpenedJournalEntry> = Vec::with_capacity(count);
    let mut accs = Vec::with_capacity(count);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=(count as u64) {
        let skip_prev = expected_skip_target(seq)
            .map(|skip_seq| (skip_seq, entries[usize::try_from(skip_seq - 1).unwrap()].id));
        let payload = if seq.is_multiple_of(3) {
            JournalPayload::BlobRef(EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [u8::try_from(seq % 251 + 1).unwrap(); 32],
            )))
        } else {
            inline_payload(&format!("entry-{seq}"))
        };
        let opened = sign_entry(genesis, writer, seq, vec![prev], skip_prev, 0, payload);
        store.ingest_entry(&opened).unwrap();
        acc = advance_chain_acc(&acc, &opened.id);
        prev = opened.id;
        entries.push(opened);
        accs.push(acc);
    }
    (entries, accs)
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
    let mut atts: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation::sign(w, &digest))
        .collect();
    atts.sort_by_key(|a| a.key);
    cp.witness_sigs = atts;
    cp.sign(graph_id(1), "test/cp", "writer", writer).unwrap()
}

fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_handover_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
    anchor_cp: Option<EnvelopeId>,
    outgoing_policy: &JournalCheckpointPolicy,
    outgoing_signers: &[&SigningKey],
    next_policy: JournalCheckpointPolicy,
    incoming_signers: &[&SigningKey],
) -> WitnessHandoverCheckpoint {
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch,
        to_epoch: from_epoch + 1,
        prev_handover_id,
        anchor_seq: anchor_entry.entry.seq,
        anchor_entry_id: anchor_entry.id,
        anchor_chain_acc_hash: anchor_acc,
        anchor_checkpoint_id: anchor_cp,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy,
        reason: format!("handover {from_epoch} -> {}", from_epoch + 1),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn witness_handover_rotation_idempotency_conflict_and_reopen() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("journal.redb");
    let (writer, w0a, w0b, w1a, w1b) = (
        key_from_seed(1),
        key_from_seed(10),
        key_from_seed(11),
        key_from_seed(20),
        key_from_seed(21),
    );
    let (p0, p1) = (
        policy_of(4, 2, &[&w0a, &w0b]),
        policy_of(4, 2, &[&w1a, &w1b]),
    );
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "handover");

    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain_with_skips(&store, &genesis, &writer, 10);

    let cp4 = make_checkpoint(
        &genesis,
        &writer,
        &entries[3],
        accs[3],
        None,
        None,
        &[&w0a, &w0b],
    );
    store.ingest_checkpoint(&cp4).unwrap();
    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        Some(cp4.id),
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );

    assert!(matches!(
        store.maintenance().apply_witness_handover(&h01).unwrap(),
        HandoverOutcome::Applied {
            active_epoch: 1,
            ..
        }
    ));
    assert!(matches!(
        store.maintenance().apply_witness_handover(&h01).unwrap(),
        HandoverOutcome::AlreadyApplied {
            active_epoch: 1,
            ..
        }
    ));

    // Conflicting handover at epoch 0 -> 1 rejected.
    let h01_conflict = make_handover(
        &genesis,
        0,
        None,
        &entries[5],
        accs[5],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    assert!(matches!(
        store.maintenance().apply_witness_handover(&h01_conflict),
        Err(JournalMaintenanceError::Conflict(_))
    ));

    // Post-handover checkpoint signed by NEW witnesses (epoch 1) enables fast-resume!
    let cp8 = make_checkpoint(
        &genesis,
        &writer,
        &entries[7],
        accs[7],
        Some(cp4.id),
        None,
        &[&w1a, &w1b],
    );
    store.ingest_checkpoint(&cp8).unwrap();

    // Reopen across fresh DB handle and verify fast-resume from epoch-1 checkpoint.
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    let (epoch, active_pol) = reopened
        .maintenance()
        .active_checkpoint_policy(&genesis.id)
        .unwrap();
    assert_eq!(epoch, 1);
    assert_eq!(active_pol, p1);
    assert_eq!(
        reopened
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .len(),
        1
    );

    let replay = reopened
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(replay.applied_entries.len(), 2); // tail seq 9..=10!
    assert!(matches!(
        replay.status,
        JournalStatus::Clean {
            head_seq: 10,
            verified_mode: VerificationMode::CheckpointTrusted {
                checkpoint_seq: 8,
                ..
            },
            ..
        }
    ));
}

#[test]
fn retention_pins_clock_regression_prune_and_blob_gc_barrier() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("prune.redb");
    let writer = key_from_seed(1);
    let w0a = key_from_seed(10);
    let w0b = key_from_seed(11);
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "prune");

    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain_with_skips(&store, &genesis, &writer, 12);
    let snapshot_blob =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0xDD; 32]));
    let cp6 = make_checkpoint(
        &genesis,
        &writer,
        &entries[5],
        accs[5],
        None,
        Some(snapshot_blob),
        &[&w0a, &w0b],
    );
    store.ingest_checkpoint(&cp6).unwrap();

    // Pin seq 4 with expiry at 1_000 ms (created at 500 ms), then re-pin looser (M10 tightening).
    let r = JournalPinReason::ReplicaCursor;
    store
        .maintenance()
        .pin_retention(pin_spec(genesis.id, "replica-r1", 4, r, 500, Some(1_000)))
        .unwrap();
    let tightened = store
        .maintenance()
        .pin_retention(pin_spec(genesis.id, "replica-r1", 9, r, 600, Some(800)))
        .unwrap();
    assert_eq!(tightened.retain_from_seq, 4);
    assert_eq!(tightened.expires_at_mono_ms, Some(1_000));
    drop(store);
    let store = GraphJournalStore::open(&db_path).unwrap();
    let listed_pins = store
        .maintenance()
        .list_retention_pins(&genesis.id)
        .unwrap();
    assert_eq!(listed_pins.len(), 1);
    assert_eq!(listed_pins[0].retain_from_seq, 4);
    assert_eq!(listed_pins[0].expires_at_mono_ms, Some(1_000));

    let tombstone = tomb_cp(&cp6, 0, &p0, &[&w0a, &w0b], None, "compact through seq 6");

    // Active pin at t=800 blocks prune; clock regression t=100 (< created_mono_ms) also fails closed!
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tombstone, 800),
        Err(JournalMaintenanceError::PrefixPinned {
            retain_from_seq: 4,
            ..
        })
    ));
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tombstone, 100),
        Err(JournalMaintenanceError::PrefixPinned { .. })
    ));

    // Exact boundary pin (retain_from_seq == pruned_through_seq == 6) blocks prune (M08).
    store
        .maintenance()
        .pin_retention(pin_spec(
            genesis.id,
            "exact-boundary",
            6,
            JournalPinReason::AuditHold,
            900,
            None,
        ))
        .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tombstone, 1_000),
        Err(JournalMaintenanceError::PrefixPinned {
            retain_from_seq: 6,
            requested_prune_seq: 6,
            ..
        })
    ));
    assert!(
        store
            .maintenance()
            .unpin_retention(&genesis.id, "exact-boundary")
            .unwrap()
    );

    // At t=1_000 (replica-r1 expired), prune succeeds atomically!
    let PruneOutcome::Pruned(report) = store
        .maintenance()
        .prune_prefix_before_checkpoint(&tombstone, 1_000)
        .unwrap()
    else {
        panic!("expected Pruned");
    };
    assert_eq!(report.pruned_through_seq, 6);
    assert_eq!(report.entries_deleted, 6);
    assert_eq!(report.index_rows_deleted, 6);
    assert_eq!(report.pruned_blob_refs.len(), 2); // seq 3 & seq 6

    // Physical deletion verified directly in GJ_BY_WRITER_PREV (M12).
    assert_eq!(count_writer_prev_rows_up_to(&store, &genesis.id, 6), 0);
    assert_eq!(
        store
            .authorized_successors(
                &genesis.id,
                &genesis.genesis.initial_writer_set.writers,
                &genesis.id,
            )
            .unwrap(),
        []
    );

    // Idempotent repeat returns AlreadyPruned; equivocating tombstone conflicts (M14); lower seq regresses (M15).
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tombstone, 1_100),
        Ok(PruneOutcome::AlreadyPruned(_))
    ));
    let tomb6_alt = tomb_cp(&cp6, 0, &p0, &[&w0a, &w0b], None, "alt compact 6");
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb6_alt, 1_100),
        Err(JournalMaintenanceError::Conflict(_))
    ));
    let cp3 = make_checkpoint(
        &genesis,
        &writer,
        &entries[2],
        accs[2],
        None,
        None,
        &[&w0a, &w0b],
    );
    let tomb3 = tomb_cp(&cp3, 0, &p0, &[&w0a, &w0b], None, "regress to 3");
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb3, 1_100),
        Err(JournalMaintenanceError::PruneRegression {
            existing_seq: 6,
            requested_seq: 3
        })
    ));

    // Pruned entries are physically absent; re-ingesting seq < 6 and seq == 6 (M04) both rejected!
    assert!(store.get_entry(&entries[0].id).unwrap().is_none());
    assert!(store.get_entry(&entries[5].id).unwrap().is_none());
    assert!(store.get_entry(&entries[6].id).unwrap().is_some());
    assert!(matches!(
        store.ingest_entry(&entries[2]),
        Err(GraphJournalStoreError::EntryAlreadyPruned {
            seq: 3,
            pruned_through_seq: 6,
            ..
        })
    ));
    assert!(matches!(
        store.ingest_entry(&entries[5]),
        Err(GraphJournalStoreError::EntryAlreadyPruned {
            seq: 6,
            pruned_through_seq: 6,
            ..
        })
    ));

    // FullChainOnly fails closed with PrefixPruned; TrustedQuorum verifies exact head & acc!
    assert!(matches!(
        store.open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly),
        Err(GraphJournalStoreError::PrefixPruned {
            pruned_through_seq: 6,
            ..
        })
    ));
    let resumed = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert_eq!(resumed.applied_entries.len(), 6);
    assert!(matches!(
        resumed.status,
        JournalStatus::Clean {
            head_seq: 12,
            chain_acc_hash,
            ..
        } if chain_acc_hash == accs[11]
    ));

    // Bisection returns None for pruned seq <= 6 and Some for retained seq >= 7.
    assert!(
        store
            .bisect_to_seq(&genesis.id, &entries[11].id, 4)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        store
            .bisect_to_seq(&genesis.id, &entries[11].id, 9)
            .unwrap()
            .unwrap()
            .id,
        entries[8].id
    );

    // Sync PartitionGcBarrier protects anchor checkpoint's state_snapshot blob via ExplicitPin (M26)!
    let mut barrier = PartitionGcBarrier::new(1_000, []);
    let pinned_blob = store
        .maintenance()
        .sync_blob_barrier_for_prune(&genesis.id, &mut barrier)
        .unwrap();
    let expected_blob_id = BlobObjectId::from_envelope_id(snapshot_blob).unwrap();
    assert_eq!(pinned_blob, Some(expected_blob_id));
    assert!(barrier.has_live_reference(&expected_blob_id));
    assert!(
        barrier
            .evaluate_pins_for_blob(expected_blob_id, &[], 5_000)
            .iter()
            .any(|p| p.reason == PinHoldReason::ExplicitPin)
    );
}

#[test]
fn strict_chain_fork_reconciliation_fences_writer_archives_loser_and_reintegrates() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("reconcile.redb");
    let w1 = key_from_seed(1);
    let w2 = key_from_seed(2);
    let op1 = key_from_seed(30);
    let op2 = key_from_seed(31);
    let p0 = policy_of(10, 0, &[]);
    let genesis = make_genesis(JournalMode::StrictChain, &[&w1], p0, "fork-strict");

    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (prefix, accs) = build_chain_with_skips(&store, &genesis, &w1, 3);

    // Equivocate at seq 4 (two competing branches of length 2).
    let left_4 = inline_e(&genesis, &w1, 4, prefix[2].id, 0, "left-4");
    let left_5 = inline_e(&genesis, &w1, 5, left_4.id, 0, "left-5");
    let right_4 = inline_e(&genesis, &w1, 4, prefix[2].id, 0, "right-4");
    let right_5 = inline_e(&genesis, &w1, 5, right_4.id, 0, "right-5");
    store
        .ingest_entries_batch(&[left_4, left_5, right_4, right_5])
        .unwrap();

    // Open journal -> Forked!
    let forked = store
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        forked.status,
        JournalStatus::Forked { fork_seq: 4, .. }
    ));

    // Inspect fork (read-only).
    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.common_ancestor_seq, 3);
    assert_eq!(insp.common_ancestor_chain_acc, accs[2]);
    assert_eq!(insp.report.branch_a.entry_count, 2);
    assert_eq!(insp.report.branch_b.entry_count, 2);

    // Pin local high-water on Branch A head -> selecting Branch B MUST fail with RollbackDetected!
    let acc_a = insp
        .report
        .branch_a
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |acc, e| {
            advance_chain_acc(&acc, &e.entry_id)
        });
    store
        .pin_high_water(
            &genesis.id,
            JournalHighWater {
                seq: insp.report.branch_a.head_seq,
                entry_id: insp.report.branch_a.head_entry_id,
                chain_acc_hash: acc_a,
            },
        )
        .unwrap();
    let insp_hw = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert!(insp_hw.branch_a_compatible_with_hw);
    assert!(!insp_hw.branch_b_compatible_with_hw);

    // Selecting Branch B while local_hw is pinned to Branch A MUST fail with RollbackDetected (M20).
    let (res_b, policy) = sign_branch_resolution(
        &genesis,
        &insp_hw,
        ForkBranchSelector::BranchB,
        0x54,
        &w1,
        Some((&w2, 1)),
        &[&op1, &op2],
    );
    assert!(matches!(
        store.maintenance().reconcile_fork(&res_b, &policy, &[]),
        Err(JournalMaintenanceError::Journal(
            JournalError::RollbackDetected { .. }
        ))
    ));

    // Build resolution selecting Branch A, fencing W1, promoting W2 at epoch 1,
    // and replaying losing Branch B entries as W2 successors at seq 6 & 7!
    let receipt =
        build_archived_branch_receipt(&insp_hw.report, ForkBranchSelector::BranchA, None).unwrap();
    let steps: Vec<ReintegrationAction> = insp_hw
        .report
        .branch_b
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
        fork_proof_digest: insp_hw.report.fork_proof_digest,
        archived_branch_digest: receipt.archived_branch_digest,
        steps,
    };

    // Fetch losing entries' payloads so W2 replays them cleanly.
    let losing_e0 = store
        .get_entry(&insp_hw.report.branch_b.entries[0].entry_id)
        .unwrap()
        .unwrap();
    let losing_e1 = store
        .get_entry(&insp_hw.report.branch_b.entries[1].entry_id)
        .unwrap()
        .unwrap();
    let reint_6 = sign_entry(
        &genesis,
        &w2,
        6,
        vec![insp_hw.report.branch_a.head_entry_id],
        Some((4, insp_hw.report.branch_a.entries[0].entry_id)),
        1,
        losing_e0.entry.payload.clone(),
    );
    let reint_7 = sign_entry(
        &genesis,
        &w2,
        7,
        vec![reint_6.id],
        None,
        1,
        losing_e1.entry.payload,
    );

    let mut w2_set = BTreeSet::new();
    w2_set.insert(w2.verifying_key().to_bytes());
    let payload = JournalForkResolutionPayload {
        v: JOURNAL_RECONCILE_WIRE_VERSION,
        resolution_nonce: [0x55; 16],
        journal_id: genesis.id,
        fork_proof_digest: insp_hw.report.fork_proof_digest,
        common_ancestor_seq: insp_hw.report.common_ancestor_seq,
        common_ancestor_id: insp_hw.report.common_ancestor_id,
        surviving_branch: ForkBranchSelector::BranchA,
        surviving_head_seq: insp_hw.report.branch_a.head_seq,
        surviving_head_id: insp_hw.report.branch_a.head_entry_id,
        surviving_head_chain_acc_hash: acc_a,
        surviving_branch_digest: insp_hw.report.branch_a.branch_digest,
        archived_branch_receipt: receipt,
        writer_fence: WriterKeyFence {
            journal_id: genesis.id,
            scope_digest: journal_scope_digest(&genesis.genesis.scope).unwrap(),
            fenced_writer_key: w1.verifying_key().to_bytes(),
            fenced_after_seq: insp_hw.report.branch_a.head_seq,
        },
        replacement_writer_set: Some(WriterSetSpec {
            epoch: 1,
            writers: w2_set,
        }),
        reintegration_plan: Some(plan),
        reason: "keep Branch A, fence W1, replay Branch B under W2".to_owned(),
    };
    let resolution = JournalForkResolution::sign(payload.clone(), &[&op1, &op2], &policy).unwrap();

    let rec_out = store
        .maintenance()
        .reconcile_fork(&resolution, &policy, &[reint_6.clone(), reint_7.clone()])
        .unwrap();
    let ReconcileOutcome::Reconciled(rec) = rec_out else {
        panic!("expected Reconciled");
    };
    assert_eq!(rec.successor_epoch, 1);
    assert_eq!(rec.archived_entry_ids.len(), 2);
    assert_eq!(rec.reintegration_entry_ids, vec![reint_6.id, reint_7.id]);

    // Physical deletion of losing branch rows from BOTH GJ_ENTRIES and GJ_BY_WRITER_PREV (M24 & M25).
    assert!(store.get_entry(&losing_e0.id).unwrap().is_none());
    assert!(store.get_entry(&losing_e1.id).unwrap().is_none());
    assert!(!has_writer_prev_row_for_entry(
        &store,
        &genesis.id,
        &losing_e0.id
    ));
    assert!(!has_writer_prev_row_for_entry(
        &store,
        &genesis.id,
        &losing_e1.id
    ));

    // Idempotent repeat -> AlreadyReconciled; conflicting distinct resolution -> Conflict (M21).
    assert!(matches!(
        store.maintenance().reconcile_fork(
            &resolution,
            &policy,
            &[reint_6.clone(), reint_7.clone()]
        ),
        Ok(ReconcileOutcome::AlreadyReconciled(_))
    ));
    let mut alt_payload = payload;
    alt_payload.resolution_nonce = [0x56; 16];
    let alt_res = JournalForkResolution::sign(alt_payload, &[&op1, &op2], &policy).unwrap();
    assert!(matches!(
        store
            .maintenance()
            .reconcile_fork(&alt_res, &policy, &[reint_6, reint_7.clone()]),
        Err(JournalMaintenanceError::Conflict(_))
    ));

    // Journal is now CLEAN at head_seq = 7!
    let clean = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        clean.status,
        JournalStatus::Clean { head_seq: 7, .. }
    ));

    // W1 is durably fenced on BOTH single ingest and batch ingest (batch aborts atomically!).
    assert!(
        store
            .maintenance()
            .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
            .unwrap()
    );
    let w1_new = inline_e(&genesis, &w1, 8, reint_7.id, 0, "rogue");
    assert!(matches!(
        store.ingest_entry(&w1_new),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    // Re-ingesting losing branch entry e4_b is ALSO blocked by durable fence!
    assert!(matches!(
        store.ingest_entry(&losing_e0),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));

    // Batch containing 1 valid W2 entry + 1 fenced W1 entry MUST abort atomically (0 inserted)!
    let w2_seq8 = inline_e(&genesis, &w2, 8, reint_7.id, 1, "w2-8");
    assert!(matches!(
        store.ingest_entries_batch(&[w2_seq8.clone(), w1_new]),
        Err(GraphJournalStoreError::WriterKeyFenced { .. })
    ));
    assert!(store.get_entry(&w2_seq8.id).unwrap().is_none());

    // Valid W2 entry alone succeeds cleanly and advances head to seq 8!
    store.ingest_entry(&w2_seq8).unwrap();
    let after = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        after.status,
        JournalStatus::Clean { head_seq: 8, .. }
    ));

    // Archived losing-branch entries are preserved byte-for-byte.
    let archived = store
        .maintenance()
        .list_archived_fork_entries(&genesis.id)
        .unwrap();
    assert_eq!(archived.len(), 2);

    // Cross-epoch bisection walks from epoch-1 tip (seq 8) cleanly back into epoch-0 (seq 2)!
    let bisected = store
        .bisect_to_seq(&genesis.id, &w2_seq8.id, 2)
        .unwrap()
        .unwrap();
    assert_eq!(bisected.id, prefix[1].id);
}

#[test]
fn causal_dag_fork_reconciliation_unfreezes_and_preserves_other_writer() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("dag.redb")).unwrap();
    let w_a = key_from_seed(40);
    let w_b = key_from_seed(41);
    let op = key_from_seed(42);
    let genesis = make_genesis(
        JournalMode::CausalDag,
        &[&w_a, &w_b],
        policy_of(10, 0, &[]),
        "dag-fork",
    );
    store.put_genesis(&genesis).unwrap();

    let b1 = inline_e(&genesis, &w_b, 1, genesis.id, 0, "b1");
    let a1_v1 = inline_e(&genesis, &w_a, 1, genesis.id, 0, "a1-v1");
    let a1_v2 = inline_e(&genesis, &w_a, 1, genesis.id, 0, "a1-v2");
    store
        .ingest_entries_batch(&[b1.clone(), a1_v1, a1_v2])
        .unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let (res, policy) = sign_branch_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x99,
        &w_a,
        Some((&w_b, 1)),
        &[&op],
    );
    store
        .maintenance()
        .reconcile_fork(&res, &policy, &[])
        .unwrap();

    // Writer B appends cleanly at epoch 1 merging both b1 and winning branch A!
    let b2 = sign_entry(
        &genesis,
        &w_b,
        2,
        vec![b1.id, insp.report.branch_a.head_entry_id],
        None,
        1,
        inline_payload("b2-merge"),
    );
    store.ingest_entry(&b2).unwrap();

    let clean = store
        .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        clean.status,
        JournalStatus::Clean { head_seq: 2, .. }
    ));
    assert_eq!(clean.applied_entries.len(), 3); // b1 + winning a1 + b2
}

#[test]
fn handover_and_prune_refuse_forked_journal_and_rollback_pins() {
    // Kills M16, M17, M18, M19, chal2 BUG-4, and rev2 BLOCKER-6.
    let dir = tempdir().unwrap();
    let (w1, w2, wit0, wit1, op) = (
        key_from_seed(51),
        key_from_seed(52),
        key_from_seed(53),
        key_from_seed(54),
        key_from_seed(55),
    );
    let (p0, p1) = (policy_of(4, 1, &[&wit0]), policy_of(4, 1, &[&wit1]));

    // Part A: Forked journal refuses both handover (M16) and prune (M17).
    let s_fork = GraphJournalStore::open(dir.path().join("forked.redb")).unwrap();
    let gen_fork = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "fork-guard");
    s_fork.put_genesis(&gen_fork).unwrap();
    let (pfx, accs) = build_chain_with_skips(&s_fork, &gen_fork, &w1, 3);
    let cp3 = make_checkpoint(&gen_fork, &w1, &pfx[2], accs[2], None, None, &[&wit0]);
    s_fork.ingest_checkpoint(&cp3).unwrap();
    let f4a = inline_e(&gen_fork, &w1, 4, pfx[2].id, 0, "4a");
    let f4b = inline_e(&gen_fork, &w1, 4, pfx[2].id, 0, "4b");
    s_fork.ingest_entries_batch(&[f4a, f4b]).unwrap();
    let h01_f = make_handover(
        &gen_fork,
        0,
        None,
        &pfx[2],
        accs[2],
        Some(cp3.id),
        &p0,
        &[&wit0],
        p1.clone(),
        &[&wit1],
    );
    assert!(matches!(
        s_fork.maintenance().apply_witness_handover(&h01_f),
        Err(JournalMaintenanceError::JournalForked { fork_seq: 4, .. })
    ));
    let tomb3_f = tomb_cp(&cp3, 0, &p0, &[&wit0], None, "forked prune");
    assert!(matches!(
        s_fork
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb3_f, 100),
        Err(JournalMaintenanceError::JournalForked { fork_seq: 4, .. })
    ));

    // Part B: Handover (M18 + BUG-4) and Prune (M19) reject all forged local_hw pins.
    let s_hw = GraphJournalStore::open(dir.path().join("hw.redb")).unwrap();
    let gen_hw = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "hw-guard");
    s_hw.put_genesis(&gen_hw).unwrap();
    let (e_hw, a_hw) = build_chain_with_skips(&s_hw, &gen_hw, &w1, 6);
    let cp4 = make_checkpoint(&gen_hw, &w1, &e_hw[3], a_hw[3], None, None, &[&wit0]);
    s_hw.ingest_checkpoint(&cp4).unwrap();
    let h01 = make_handover(
        &gen_hw,
        0,
        None,
        &e_hw[3],
        a_hw[3],
        Some(cp4.id),
        &p0,
        &[&wit0],
        p1,
        &[&wit1],
    );
    let tomb4 = tomb_cp(&cp4, 0, &p0, &[&wit0], None, "prune 4");
    let mut bad_acc = a_hw[4];
    bad_acc[0] ^= 0xFF;
    for (bad_hw, exp_seq) in [
        (hw(99, e_hw[5].id, a_hw[5]), 99),
        (hw(4, e_hw[0].id, a_hw[3]), 4),
        (hw(5, e_hw[4].id, bad_acc), 5),
    ] {
        overwrite_high_water(&s_hw, &gen_hw.id, &bad_hw);
        assert!(matches!(
            s_hw.maintenance().apply_witness_handover(&h01),
            Err(JournalMaintenanceError::Journal(JournalError::RollbackDetected { pinned_seq, .. }))
                if pinned_seq == exp_seq
        ));
    }
    for (bad_hw, exp_seq) in [
        (hw(2, e_hw[0].id, a_hw[1]), 2),
        (hw(99, e_hw[5].id, a_hw[5]), 99),
    ] {
        overwrite_high_water(&s_hw, &gen_hw.id, &bad_hw);
        assert!(matches!(
            s_hw.maintenance().prune_prefix_before_checkpoint(&tomb4, 100),
            Err(JournalMaintenanceError::Journal(JournalError::RollbackDetected { pinned_seq, .. }))
                if pinned_seq == exp_seq
        ));
    }

    // Part C (rev2 BLOCKER-6): Multi-epoch suffix (epochs {0,1}) + prior_base local_hw rollback.
    let s_me = GraphJournalStore::open(dir.path().join("multi_epoch.redb")).unwrap();
    let gen_me = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "multi-ep-hw");
    s_me.put_genesis(&gen_me).unwrap();
    let (e_me, a_me) = build_chain_with_skips(&s_me, &gen_me, &w1, 4);
    let e5a = inline_e(&gen_me, &w1, 5, e_me[3].id, 0, "5a");
    let e5b = inline_e(&gen_me, &w1, 5, e_me[3].id, 0, "5b");
    s_me.ingest_entries_batch(&[e5a, e5b]).unwrap();
    let insp = s_me.maintenance().inspect_fork(&gen_me.id).unwrap();
    let (res, pol) = sign_branch_resolution(
        &gen_me,
        &insp,
        ForkBranchSelector::BranchA,
        0x61,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    s_me.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();
    let win5_id = insp.report.branch_a.head_entry_id;
    let win5_acc = advance_chain_acc(&a_me[3], &win5_id);
    let e6 = inline_e(&gen_me, &w2, 6, win5_id, 1, "ep1-6");
    let e7 = inline_e(&gen_me, &w2, 7, e6.id, 1, "ep1-7");
    s_me.ingest_entries_batch(&[e6, e7.clone()]).unwrap();
    let cp3 = make_checkpoint(&gen_me, &w2, &e_me[2], a_me[2], None, None, &[&wit0]);
    let mut cp5_real = JournalCheckpoint {
        journal_id: gen_me.id,
        checkpoint_seq: 5,
        entry_id: win5_id,
        prev_checkpoint_id: Some(cp3.id),
        chain_acc_hash: win5_acc,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    cp5_real.witness_sigs = vec![WitnessAttestation::sign(
        &wit0,
        &cp5_real.attestation_digest(),
    )];
    let cp5_opened = cp5_real.sign(graph_id(1), "test/cp", "w2", &w2).unwrap();
    s_me.ingest_checkpoint(&cp3).unwrap();
    s_me.ingest_checkpoint(&cp5_opened).unwrap();
    let tomb3 = tomb_cp(&cp3, 0, &p0, &[&wit0], None, "prune 3");
    overwrite_high_water(&s_me, &gen_me.id, &hw(6, e7.id, win5_acc));
    assert!(matches!(
        s_me.maintenance()
            .prune_prefix_before_checkpoint(&tomb3, 100),
        Err(JournalMaintenanceError::Journal(
            JournalError::RollbackDetected { pinned_seq: 6, .. }
        ))
    ));
    overwrite_high_water(&s_me, &gen_me.id, &hw(3, e_me[2].id, a_me[2]));
    s_me.maintenance()
        .prune_prefix_before_checkpoint(&tomb3, 100)
        .unwrap();
    overwrite_high_water(&s_me, &gen_me.id, &hw(3, e_me[0].id, a_me[2]));
    let tomb5 = tomb_cp(
        &cp5_opened,
        0,
        &p0,
        &[&wit0],
        Some(tomb3.tombstone_id().unwrap()),
        "prune 5",
    );
    assert!(matches!(
        s_me.maintenance()
            .prune_prefix_before_checkpoint(&tomb5, 200),
        Err(JournalMaintenanceError::Journal(
            JournalError::RollbackDetected { pinned_seq: 3, .. }
        ))
    ));
}

#[test]
fn three_way_equivocation_reconciliation_preserves_post_reconcile_tail() {
    // Kills rev2 BLOCKER-2 + chal2 BUG-1 (3-way equivocation & pre-fence seq > fenced_after_seq).
    let dir = tempdir().unwrap();
    let db1 = dir.path().join("three_way.redb");
    let (w1, w2, op) = (key_from_seed(61), key_from_seed(62), key_from_seed(63));
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &[&w1],
        policy_of(10, 0, &[]),
        "3way",
    );
    let store = GraphJournalStore::open(&db1).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (pfx, accs) = build_chain_with_skips(&store, &genesis, &w1, 3);

    let mut cands = [
        inline_e(&genesis, &w1, 4, pfx[2].id, 0, "4-one"),
        inline_e(&genesis, &w1, 4, pfx[2].id, 0, "4-two"),
        inline_e(&genesis, &w1, 4, pfx[2].id, 0, "4-three"),
    ];
    cands.sort_by_key(|e| *e.id.content_id().digest());
    let [e4_a, e4_b, e4_c] = cands;
    let e5_a = inline_e(&genesis, &w1, 5, e4_a.id, 0, "5-a");
    store
        .ingest_entries_batch(&[e4_a.clone(), e4_b, e4_c.clone(), e5_a.clone()])
        .unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    assert_eq!(insp.report.branch_a.entries[0].entry_id, e4_a.id);
    assert_eq!(insp.report.branch_a.head_seq, 5);
    let (res, pol) = sign_branch_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x71,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    store.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();

    let e6_w2 = inline_e(&genesis, &w2, 6, e5_a.id, 1, "6-w2");
    let e7_w2 = inline_e(&genesis, &w2, 7, e6_w2.id, 1, "7-w2");
    store
        .ingest_entries_batch(&[e6_w2.clone(), e7_w2.clone()])
        .unwrap();
    let expected_acc_7 = [&e4_a.id, &e5_a.id, &e6_w2.id, &e7_w2.id]
        .into_iter()
        .fold(accs[2], |a, id| advance_chain_acc(&a, id));

    drop(store);
    let reopened = GraphJournalStore::open(&db1).unwrap();
    for replay in [
        reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
        reopened
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
    ] {
        assert_eq!(replay.applied_entries.len(), 7);
        assert_eq!(replay.ignored_unauthorized, 1);
        assert!(matches!(
            replay.status,
            JournalStatus::Clean { head_seq: 7, chain_acc_hash, .. }
                if chain_acc_hash == expected_acc_7
        ));
    }

    // Corrupting the ignored 3rd equivocation e4_c in GJ_ENTRIES MUST still fail open_journal!
    let mut raw_c = remove_table_row(
        &reopened,
        GJ_ENTRIES,
        e4_c.id.content_id().digest().as_slice(),
    );
    let last = raw_c.len() - 1;
    raw_c[last] ^= 0xFF;
    put_table_bytes(
        &reopened,
        GJ_ENTRIES,
        e4_c.id.content_id().digest().as_slice(),
        &raw_c,
    );
    assert!(
        reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .is_err()
    );

    // Part B: replacement_writer_set: None with pre-fence rogue seq-6 W1 fork (> fenced_after_seq=5).
    let store2 = GraphJournalStore::open(dir.path().join("no_repl.redb")).unwrap();
    let gen2 = make_genesis(
        JournalMode::StrictChain,
        &[&w1],
        policy_of(10, 0, &[]),
        "norepl",
    );
    store2.put_genesis(&gen2).unwrap();
    let (pfx2, _) = build_chain_with_skips(&store2, &gen2, &w1, 3);
    let mut c2 = [
        inline_e(&gen2, &w1, 4, pfx2[2].id, 0, "nr-4a"),
        inline_e(&gen2, &w1, 4, pfx2[2].id, 0, "nr-4b"),
    ];
    c2.sort_by_key(|e| *e.id.content_id().digest());
    let [nr4_a, nr4_b] = c2;
    let nr5_a = inline_e(&gen2, &w1, 5, nr4_a.id, 0, "nr-5a");
    let nr6_rogue_1 = inline_e(&gen2, &w1, 6, nr5_a.id, 0, "nr-6-rogue-1");
    let nr6_rogue_2 = inline_e(&gen2, &w1, 6, nr5_a.id, 0, "nr-6-rogue-2");
    store2
        .ingest_entries_batch(&[nr4_a, nr4_b, nr5_a, nr6_rogue_1, nr6_rogue_2])
        .unwrap();
    let insp2 = store2.maintenance().inspect_fork(&gen2.id).unwrap();
    assert_eq!(insp2.report.branch_a.head_seq, 5);
    let (res2, pol2) = sign_branch_resolution(
        &gen2,
        &insp2,
        ForkBranchSelector::BranchA,
        0x72,
        &w1,
        None,
        &[&op],
    );
    store2
        .maintenance()
        .reconcile_fork(&res2, &pol2, &[])
        .unwrap();
    let clean2 = store2
        .verify_integrity(&gen2.id, CheckpointTrustPolicy::FullChainOnly)
        .unwrap();
    assert!(matches!(
        clean2.status,
        JournalStatus::Clean { head_seq: 5, .. }
    ));
    assert_eq!(clean2.applied_entries.len(), 5);
    assert_eq!(clean2.ignored_unauthorized, 2);
}

#[test]
fn causal_dag_cross_epoch_same_author_equivocation_freezes_forked() {
    // Kills rev2 BLOCKER-4 (CausalDag equivocation keyed by (signer, seq), not epoch).
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("dag_xepoch.redb")).unwrap();
    let (w_a, w_b, op) = (key_from_seed(71), key_from_seed(72), key_from_seed(73));
    let genesis = make_genesis(
        JournalMode::CausalDag,
        &[&w_a, &w_b],
        policy_of(10, 0, &[]),
        "dag-xep",
    );
    store.put_genesis(&genesis).unwrap();
    let b1_ep0 = inline_e(&genesis, &w_b, 1, genesis.id, 0, "b1-ep0");
    let a1_v1 = inline_e(&genesis, &w_a, 1, genesis.id, 0, "a1-v1");
    let a1_v2 = inline_e(&genesis, &w_a, 1, genesis.id, 0, "a1-v2");
    store.ingest_entries_batch(&[b1_ep0, a1_v1, a1_v2]).unwrap();

    let insp = store.maintenance().inspect_fork(&genesis.id).unwrap();
    let (res, pol) = sign_branch_resolution(
        &genesis,
        &insp,
        ForkBranchSelector::BranchA,
        0x75,
        &w_a,
        Some((&w_b, 1)),
        &[&op],
    );
    store.maintenance().reconcile_fork(&res, &pol, &[]).unwrap();

    let b1_ep1 = inline_e(&genesis, &w_b, 1, genesis.id, 1, "b1-ep1");
    store.ingest_entry(&b1_ep1).unwrap();
    let expected_signer = w_b.verifying_key().to_bytes();
    for replay in [
        store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
        store
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .unwrap(),
    ] {
        assert!(matches!(
            replay.status,
            JournalStatus::Forked { fork_seq: 1, proof, .. } if proof.signer == expected_signer
        ));
    }
}

#[test]
fn disk_tamper_across_all_maintenance_tables_and_checkpoints_fails_closed() {
    // Kills M27, chal2 BUG-2 & BUG-3, and rev2 BLOCKER-3 across all tables + checkpoints.
    let dir = tempdir().unwrap();
    let (w1, w2, wit0, wit1, op) = (
        key_from_seed(81),
        key_from_seed(82),
        key_from_seed(83),
        key_from_seed(84),
        key_from_seed(85),
    );
    let (p0, p1) = (policy_of(4, 1, &[&wit0]), policy_of(4, 1, &[&wit1]));

    // (a) GJ_HANDOVERS key-matches-body tamper (M27) + (c) broken checkpoint chain (BLOCKER-3).
    let s1 = GraphJournalStore::open(dir.path().join("t1.redb")).unwrap();
    let g1 = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "tamper-hp");
    s1.put_genesis(&g1).unwrap();
    let (e1, a1) = build_chain_with_skips(&s1, &g1, &w1, 8);
    let cp4 = make_checkpoint(&g1, &w1, &e1[3], a1[3], None, None, &[&wit0]);
    s1.ingest_checkpoint(&cp4).unwrap();
    let h01 = make_handover(
        &g1,
        0,
        None,
        &e1[3],
        a1[3],
        Some(cp4.id),
        &p0,
        &[&wit0],
        p1,
        &[&wit1],
    );
    s1.maintenance().apply_witness_handover(&h01).unwrap();
    let cp8_broken = make_checkpoint(&g1, &w1, &e1[7], a1[7], None, None, &[&wit1]);
    s1.ingest_checkpoint(&cp8_broken).unwrap();
    assert!(matches!(
        s1.open_journal(&g1.id, None, CheckpointTrustPolicy::TrustedQuorum),
        Err(GraphJournalStoreError::Journal(
            JournalError::BrokenCheckpointChain(_)
        ))
    ));
    let g1d = g1.id.content_id().digest();
    let h_key = TupleEncoder::new().bytes(g1d).int(1).build();
    let h_raw = remove_table_row(&s1, GJ_HANDOVERS, &h_key);
    let h_bad_key = TupleEncoder::new().bytes(g1d).int(2).build();
    put_table_bytes(&s1, GJ_HANDOVERS, &h_bad_key, &h_raw);
    assert!(matches!(
        s1.maintenance().list_handovers(&g1.id),
        Err(JournalMaintenanceError::CorruptRecord(_))
    ));
    assert!(matches!(
        s1.verify_integrity(&g1.id, CheckpointTrustPolicy::TrustedQuorum),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_))
    ));

    // (b) GJ_PRUNE_TOMBSTONES tamper + 4-field anchor-checkpoint parity mismatch (BLOCKER-3).
    let s2 = GraphJournalStore::open(dir.path().join("t2.redb")).unwrap();
    let g2 = make_genesis(JournalMode::StrictChain, &[&w1], p0.clone(), "tamper-tomb");
    s2.put_genesis(&g2).unwrap();
    let (e2, a2) = build_chain_with_skips(&s2, &g2, &w1, 6);
    let cp4_b = make_checkpoint(&g2, &w1, &e2[3], a2[3], None, None, &[&wit0]);
    s2.ingest_checkpoint(&cp4_b).unwrap();
    let tomb_bad_cp = PrefixPruneTombstone::sign(
        PrefixPrunePayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: g2.id,
            pruned_through_seq: 3,
            retained_from_seq: 4,
            anchor_entry_id: e2[2].id,
            anchor_chain_acc_hash: a2[2],
            anchor_checkpoint_digest: cp4_b.checkpoint.attestation_digest(),
            anchor_checkpoint_id: Some(cp4_b.id),
            witness_epoch: 0,
            witness_policy_digest: policy_digest(&p0).unwrap(),
            prev_tombstone_id: None,
            cold_archive_digest: None,
            reason: "mismatched cp anchor".to_owned(),
        },
        0,
        &p0,
        &[&wit0],
    )
    .unwrap();
    let enc_tomb = codec::encode_prune_tombstone(&codec::PersistedPruneTombstone {
        journal_id: g2.id,
        pruned_through_seq: 3,
        anchor_checkpoint_id: Some(cp4_b.id),
        anchor_entry_id: e2[2].id,
        anchor_chain_acc_hash: a2[2],
        witness_epoch: 0,
        tombstone_cbor: tomb_bad_cp.to_canonical_cbor().unwrap(),
        entries_deleted: 3,
        index_rows_deleted: 3,
        pruned_blob_refs: Vec::new(),
    })
    .unwrap();
    let g2_key = g2.id.content_id().digest().as_slice();
    put_table_bytes(&s2, GJ_PRUNE_TOMBSTONES, g2_key, &enc_tomb);
    assert!(matches!(
        s2.open_journal(&g2.id, None, CheckpointTrustPolicy::TrustedQuorum),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_))
    ));
    let _ = tamper_table_field(
        &s2,
        GJ_PRUNE_TOMBSTONES,
        g2_key,
        "pruned_through_seq",
        &Value::UInt(99),
    );
    assert!(matches!(
        s2.verify_integrity(&g2.id, CheckpointTrustPolicy::TrustedQuorum),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_))
    ));

    // (d)(e)(f)(g) Reconciled journal tamper across GJ_FORK_RESOLUTIONS, GJ_WRITER_FENCES, GJ_FORK_ARCHIVE.
    let s3 = GraphJournalStore::open(dir.path().join("t3.redb")).unwrap();
    let g3 = make_genesis(
        JournalMode::StrictChain,
        &[&w1],
        policy_of(10, 0, &[]),
        "tamper-rec",
    );
    s3.put_genesis(&g3).unwrap();
    let (e3, _) = build_chain_with_skips(&s3, &g3, &w1, 3);
    let f4a = inline_e(&g3, &w1, 4, e3[2].id, 0, "t-4a");
    let f4b = inline_e(&g3, &w1, 4, e3[2].id, 0, "t-4b");
    s3.ingest_entries_batch(&[f4a, f4b]).unwrap();
    let insp3 = s3.maintenance().inspect_fork(&g3.id).unwrap();
    let (res3, pol3) = sign_branch_resolution(
        &g3,
        &insp3,
        ForkBranchSelector::BranchA,
        0x81,
        &w1,
        Some((&w2, 1)),
        &[&op],
    );
    s3.maintenance().reconcile_fork(&res3, &pol3, &[]).unwrap();
    let w2_e5 = inline_e(&g3, &w2, 5, insp3.report.branch_a.head_entry_id, 1, "w2-5");
    s3.ingest_entry(&w2_e5).unwrap();
    let res_key = TupleEncoder::new()
        .bytes(g3.id.content_id().digest())
        .int(1)
        .build();
    let fence_key = TupleEncoder::new()
        .bytes(g3.id.content_id().digest())
        .bytes(&w1.verifying_key().to_bytes())
        .build();
    let arch_key = TupleEncoder::new()
        .bytes(g3.id.content_id().digest())
        .bytes(res3.resolution_id().unwrap().as_bytes())
        .int(4)
        .bytes(
            insp3.report.branch_b.entries[0]
                .entry_id
                .content_id()
                .digest(),
        )
        .build();

    // (d) Tamper outer GJ_FORK_RESOLUTIONS winning_head_seq (chal2 BUG-2).
    let saved_res = tamper_table_field(
        &s3,
        GJ_FORK_RESOLUTIONS,
        &res_key,
        "winning_head_seq",
        &Value::UInt(99),
    );
    for err in [
        s3.verify_integrity(&g3.id, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err(),
        s3.open_journal(&g3.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err(),
    ] {
        assert!(matches!(
            err,
            GraphJournalStoreError::CorruptMaintenanceState(_)
        ));
    }
    put_table_bytes(&s3, GJ_FORK_RESOLUTIONS, &res_key, &saved_res);

    // (e) Tamper GJ_WRITER_FENCES common_ancestor_seq > fenced_after_seq; (f) delete fence row (chal2 BUG-3).
    let saved_fence = tamper_table_field(
        &s3,
        GJ_WRITER_FENCES,
        &fence_key,
        "common_ancestor_seq",
        &Value::UInt(99),
    );
    assert!(matches!(
        s3.maintenance().list_writer_fences(&g3.id),
        Err(JournalMaintenanceError::CorruptRecord(_))
    ));
    assert!(matches!(
        s3.verify_integrity(&g3.id, CheckpointTrustPolicy::FullChainOnly),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_))
    ));
    let _ = remove_table_row(&s3, GJ_WRITER_FENCES, &fence_key);
    let rogue_w1 = inline_e(&g3, &w1, 6, w2_e5.id, 0, "rogue-6");
    for res_err in [
        s3.verify_integrity(&g3.id, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err(),
        s3.open_journal(&g3.id, None, CheckpointTrustPolicy::FullChainOnly)
            .unwrap_err(),
        s3.ingest_entry(&rogue_w1).unwrap_err(),
    ] {
        assert!(matches!(
            res_err,
            GraphJournalStoreError::CorruptMaintenanceState(_)
        ));
    }
    put_table_bytes(&s3, GJ_WRITER_FENCES, &fence_key, &saved_fence);

    // (g) GJ_FORK_ARCHIVE row deletion & envelope_bytes bitflip (chal2 BUG-3).
    let saved_arch = remove_table_row(&s3, GJ_FORK_ARCHIVE, &arch_key);
    assert!(matches!(
        s3.verify_integrity(&g3.id, CheckpointTrustPolicy::FullChainOnly),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_))
    ));
    let Value::Map(mut pairs) = decode_canonical(&saved_arch).unwrap() else {
        panic!("expected archive map");
    };
    for (k, v) in &mut pairs {
        if matches!(k, Value::Text(s) if s == "envelope_bytes")
            && let Value::Bytes(ref mut b) = *v
        {
            let last = b.len() - 1;
            b[last] ^= 0xFF;
        }
    }
    put_table_bytes(
        &s3,
        GJ_FORK_ARCHIVE,
        &arch_key,
        &encode_canonical(&Value::Map(pairs)).unwrap(),
    );
    assert!(matches!(
        s3.verify_integrity(&g3.id, CheckpointTrustPolicy::FullChainOnly),
        Err(GraphJournalStoreError::CorruptMaintenanceState(_)
            | GraphJournalStoreError::Envelope(_)
            | GraphJournalStoreError::Journal(_))
    ));
}

#[test]
fn apply_witness_handover_rejects_mismatched_anchor_entry_id_and_chain_acc_hash() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("handover_anchor_mismatch.redb")).unwrap();
    let (writer, w0a, w0b, w1a, w1b) = (
        key_from_seed(61),
        key_from_seed(62),
        key_from_seed(63),
        key_from_seed(64),
        key_from_seed(65),
    );
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &[&writer],
        p0.clone(),
        "anchor-mismatch",
    );
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain_with_skips(&store, &genesis, &writer, 3);

    // (a) Valid dual-quorum handover at anchor_seq = 2 (anchor_checkpoint_id: None)
    //     with wrong anchor_entry_id and correct anchor_chain_acc_hash MUST fail closed (kills M3).
    let wrong_entry_id = entries[2].id;
    assert_ne!(wrong_entry_id, entries[1].id);
    let bad_entry_handover = WitnessHandoverCheckpoint::sign(
        WitnessHandoverPayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: genesis.id,
            from_epoch: 0,
            to_epoch: 1,
            prev_handover_id: None,
            anchor_seq: 2,
            anchor_entry_id: wrong_entry_id,
            anchor_chain_acc_hash: accs[1],
            anchor_checkpoint_id: None,
            prev_policy_digest: policy_digest(&p0).unwrap(),
            next_policy: p1.clone(),
            reason: "mismatched anchor_entry_id".to_owned(),
        },
        &p0,
        &[&w0a, &w0b],
        &[&w1a, &w1b],
    )
    .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .apply_witness_handover(&bad_entry_handover),
        Err(JournalMaintenanceError::Handover(
            HandoverError::AnchorMismatch { seq: 2, .. }
        ))
    ));

    // (b) Valid dual-quorum handover at anchor_seq = 2 (anchor_checkpoint_id: None)
    //     with correct anchor_entry_id and wrong anchor_chain_acc_hash MUST fail closed (kills M3).
    let mut wrong_acc = accs[1];
    wrong_acc[0] ^= 0x01;
    let bad_acc_handover = WitnessHandoverCheckpoint::sign(
        WitnessHandoverPayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: genesis.id,
            from_epoch: 0,
            to_epoch: 1,
            prev_handover_id: None,
            anchor_seq: 2,
            anchor_entry_id: entries[1].id,
            anchor_chain_acc_hash: wrong_acc,
            anchor_checkpoint_id: None,
            prev_policy_digest: policy_digest(&p0).unwrap(),
            next_policy: p1.clone(),
            reason: "mismatched anchor_chain_acc_hash".to_owned(),
        },
        &p0,
        &[&w0a, &w0b],
        &[&w1a, &w1b],
    )
    .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .apply_witness_handover(&bad_acc_handover),
        Err(JournalMaintenanceError::Handover(
            HandoverError::AnchorMismatch { seq: 2, .. }
        ))
    ));

    assert_eq!(
        store
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .len(),
        0
    );

    // Positive control: matching anchor_entry_id and anchor_chain_acc_hash succeeds.
    let valid_handover = make_handover(
        &genesis,
        0,
        None,
        &entries[1],
        accs[1],
        None,
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
    );
    assert!(matches!(
        store
            .maintenance()
            .apply_witness_handover(&valid_handover)
            .unwrap(),
        HandoverOutcome::Applied {
            active_epoch: 1,
            ..
        }
    ));
    assert_eq!(
        store
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .len(),
        1
    );
}

proptest! {
    #![proptest_config(proptest_cfg(16))]

    #[test]
    fn prop_retention_pin_tightening_and_clock_regression_invariants(
        seq1 in 1u64..=50u64,
        seq2 in 1u64..=50u64,
        c1 in 10u64..=500u64,
        d1 in 0u64..=500u64,
        c2 in 10u64..=500u64,
        d2 in 0u64..=500u64,
        now in 0u64..=1_500u64,
        opt_indef in any::<bool>(),
    ) {
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("prop_pins.redb")).unwrap();
        let w = key_from_seed(91);
        let genesis = make_genesis(JournalMode::StrictChain, &[&w], policy_of(10, 0, &[]), "ppin");
        store.put_genesis(&genesis).unwrap();
        let e1 = Some(c1 + d1);
        let e2 = if opt_indef { None } else { Some(c2 + d2) };
        let r = JournalPinReason::ReplicaCursor;
        let p1 = pin_spec(genesis.id, "prop-pin", seq1, r, c1, e1);
        if now < c1 {
            prop_assert!(p1.is_active_at(now));
        } else {
            prop_assert_eq!(p1.is_active_at(now), now < c1 + d1);
        }
        store.maintenance().pin_retention(p1).unwrap();
        let eff = store
            .maintenance()
            .pin_retention(pin_spec(genesis.id, "prop-pin", seq2, r, c2, e2))
            .unwrap();
        prop_assert_eq!(eff.retain_from_seq, seq1.min(seq2));
        prop_assert_eq!(eff.created_mono_ms, c1.max(c2));
        let exp_expiry = match (e1, e2) {
            (Some(a), Some(b)) => Some(a.max(b).max(c1.max(c2))),
            _ => None,
        };
        prop_assert_eq!(eff.expires_at_mono_ms, exp_expiry);
        if now < eff.created_mono_ms {
            prop_assert!(eff.is_active_at(now));
        }
    }

    #[test]
    fn prop_handover_and_prune_accumulator_and_bisection_parity(
        total_len in 4usize..=8usize,
        prune_frac in 0usize..=100usize,
        handover_frac in 0usize..=100usize,
    ) {
        let prune_seq = 1 + (prune_frac % (total_len - 1));
        let handover_seq = 1 + (handover_frac % prune_seq);
        let dir = tempdir().unwrap();
        let store = GraphJournalStore::open(dir.path().join("prop_hp.redb")).unwrap();
        let (writer, w0, w1) = (key_from_seed(92), key_from_seed(93), key_from_seed(94));
        let (p0, p1) = (policy_of(4, 1, &[&w0]), policy_of(4, 1, &[&w1]));
        let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "php");
        store.put_genesis(&genesis).unwrap();

        let mut entries: Vec<OpenedJournalEntry> = Vec::with_capacity(total_len);
        let mut accs = Vec::with_capacity(total_len);
        let mut prev = genesis.id;
        let mut acc = genesis_chain_acc(&genesis.id);
        for seq in 1..=(total_len as u64) {
            let skip_prev = expected_skip_target(seq)
                .map(|s| (s, entries[usize::try_from(s - 1).unwrap()].id));
            let opened = sign_entry(&genesis, &writer, seq, vec![prev], skip_prev, 0, inline_payload(&format!("p-{seq}")));
            acc = advance_chain_acc(&acc, &opened.id);
            prev = opened.id;
            entries.push(opened);
            accs.push(acc);
        }
        store.ingest_entries_batch(&entries).unwrap();
        let h01 = make_handover(
            &genesis, 0, None, &entries[handover_seq - 1], accs[handover_seq - 1], None, &p0, &[&w0], p1.clone(), &[&w1],
        );
        store.maintenance().apply_witness_handover(&h01).unwrap();
        let cp = make_checkpoint(&genesis, &writer, &entries[prune_seq - 1], accs[prune_seq - 1], None, None, &[&w1]);
        store.ingest_checkpoint(&cp).unwrap();
        let tomb = PrefixPruneTombstone::sign(
            PrefixPrunePayload::from_checkpoint(&cp, 1, &p1, None, None, "prop prune").unwrap(),
            1,
            &p1,
            &[&w1],
        )
        .unwrap();
        store.maintenance().prune_prefix_before_checkpoint(&tomb, 100).unwrap();

        let full_err = store.open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly);
        prop_assert!(matches!(full_err, Err(GraphJournalStoreError::PrefixPruned { .. })), "expected PrefixPruned");
        let resumed = store.verify_integrity(&genesis.id, CheckpointTrustPolicy::TrustedQuorum).unwrap();
        let clean_ok = matches!(
            resumed.status,
            JournalStatus::Clean { head_seq, chain_acc_hash, .. }
                if head_seq == total_len as u64 && chain_acc_hash == accs[total_len - 1]
        );
        prop_assert!(clean_ok, "unexpected status: {:?}", resumed.status);
        let reingest = store.ingest_entry(&entries[prune_seq - 1]);
        prop_assert!(matches!(reingest, Err(GraphJournalStoreError::EntryAlreadyPruned { .. })), "expected EntryAlreadyPruned");
        prop_assert_eq!(count_writer_prev_rows_up_to(&store, &genesis.id, prune_seq as u64), 0);
        prop_assert!(store.bisect_to_seq(&genesis.id, &entries[total_len - 1].id, prune_seq as u64).unwrap().is_none());
        prop_assert_eq!(
            store.bisect_to_seq(&genesis.id, &entries[total_len - 1].id, total_len as u64).unwrap().unwrap().id,
            entries[total_len - 1].id
        );
    }
}

#[test]
fn prune_tombstone_identity_is_stable_for_the_same_signer_set() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("order.redb")).unwrap();
    let writer = key_from_seed(1);
    let a = key_from_seed(10);
    let b = key_from_seed(11);
    let c = key_from_seed(12);
    let policy = policy_of(4, 2, &[&a, &b, &c]);
    let genesis = make_genesis(
        JournalMode::StrictChain,
        &[&writer],
        policy.clone(),
        "order",
    );
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain_with_skips(&store, &genesis, &writer, 4);
    let cp = make_checkpoint(
        &genesis,
        &writer,
        &entries[3],
        accs[3],
        None,
        None,
        &[&a, &b],
    );
    store.ingest_checkpoint(&cp).unwrap();

    let canonical = tomb_cp(&cp, 0, &policy, &[&a, &b, &c], None, "compact fixture");
    let bytes = canonical.to_canonical_cbor().unwrap();
    let id = canonical.tombstone_id().unwrap();
    for order in [
        [&a, &c, &b],
        [&b, &a, &c],
        [&b, &c, &a],
        [&c, &a, &b],
        [&c, &b, &a],
    ] {
        let reordered = tomb_cp(&cp, 0, &policy, &order, None, "compact fixture");
        assert_eq!(reordered.to_canonical_cbor().unwrap(), bytes);
        assert_eq!(reordered.tombstone_id().unwrap(), id);
    }

    // A different quorum can approve the same payload, but it is not the
    // same signed record. Treat signer ordering and signer membership separately.
    let smaller = tomb_cp(&cp, 0, &policy, &[&a, &b], None, "compact fixture");
    assert_eq!(smaller.payload, canonical.payload);
    assert_ne!(smaller.tombstone_id().unwrap(), id);

    let decoded = PrefixPruneTombstone::decode_canonical(&bytes).unwrap();
    decoded.verify_against_policy(0, &policy).unwrap();
    assert_eq!(decoded.tombstone_id().unwrap(), id);
}

// IDEA-0686: a store seeds journal gossip with what it holds, and a second
// store applies the gossiped rotation through its own verified apply.
#[test]
fn gossip_seeds_from_one_store_and_applies_rotations_to_another() {
    use id_core::graph::journal_gossip::{GossipLimits, GossipLog};

    let dir = tempdir().unwrap();
    let (writer, w0a, w0b, w1a, w1b) = (
        key_from_seed(1),
        key_from_seed(10),
        key_from_seed(11),
        key_from_seed(20),
        key_from_seed(21),
    );
    let (p0, p1) = (
        policy_of(4, 2, &[&w0a, &w0b]),
        policy_of(4, 2, &[&w1a, &w1b]),
    );
    let genesis = make_genesis(JournalMode::StrictChain, &[&writer], p0.clone(), "gossip");
    let source = GraphJournalStore::open(dir.path().join("source.redb")).unwrap();
    let target = GraphJournalStore::open(dir.path().join("target.redb")).unwrap();
    let mut handover = None;
    for store in [&source, &target] {
        store.put_genesis(&genesis).unwrap();
        let (entries, accs) = build_chain_with_skips(store, &genesis, &writer, 10);
        let cp4 = make_checkpoint(
            &genesis,
            &writer,
            &entries[3],
            accs[3],
            None,
            None,
            &[&w0a, &w0b],
        );
        store.ingest_checkpoint(&cp4).unwrap();
        handover = Some(make_handover(
            &genesis,
            0,
            None,
            &entries[3],
            accs[3],
            Some(cp4.id),
            &p0,
            &[&w0a, &w0b],
            p1.clone(),
            &[&w1a, &w1b],
        ));
    }
    let h01 = handover.unwrap();
    source.maintenance().apply_witness_handover(&h01).unwrap();

    let mut log = GossipLog::new(GossipLimits::default());
    let seed = source
        .maintenance()
        .seed_gossip(&genesis.id, &mut log)
        .unwrap();
    assert_eq!((seed.published, seed.skipped), (1, 0));
    assert_eq!(seed.verifier.chain().active_epoch, 1);
    assert_eq!(log.summary(&genesis.id).count, 1);

    assert!(
        target
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .is_empty()
    );
    let report = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!(
        (report.applied, report.already),
        (1, 0),
        "{:?}",
        report.failed
    );
    assert_eq!(
        target.maintenance().list_handovers(&genesis.id).unwrap(),
        vec![h01]
    );
    let again = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((again.applied, again.already), (0, 1));

    let unknown =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x77; 32]));
    assert!(matches!(
        source.maintenance().seed_gossip(&unknown, &mut log),
        Err(JournalMaintenanceError::GenesisNotFound(_))
    ));
}
