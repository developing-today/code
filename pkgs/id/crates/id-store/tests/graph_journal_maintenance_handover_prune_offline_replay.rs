//! Defensive offline-replay verification tests for
//! `id_store::graph_journal_maintenance::handover_prune`.
//!
//! Locks dual-quorum witness handover idempotency and epoch conflict rejection,
//! monotonic retention-pin conservative tightening and clock-regression
//! fail-closed guards, prefix-prune pin blocking and regression rejection, and
//! clean post-prune replay across store reopen.
//!
//! Refs #4405.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpoint, JournalCheckpointPolicy, JournalEntry,
    JournalGenesis, JournalMode, JournalPayload, JournalScope, JournalStatus,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, WitnessAttestation,
    WriterSetSpec, advance_chain_acc, expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{
    HandoverOutcome, JournalMaintenanceError, JournalPinReason, JournalRetentionPin, PruneOutcome,
};
use id_store::graph_journal_store::GraphJournalStore;
use tempfile::tempdir;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(59).wrapping_add(17);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x6D;
    SigningKey::from_bytes(&bytes)
}

fn policy_of(max_entries: u64, quorum_m: u16, keys: &[&SigningKey]) -> JournalCheckpointPolicy {
    JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys: keys.iter().map(|k| k.verifying_key().to_bytes()).collect(),
    }
}

fn make_genesis(
    writer: &SigningKey,
    policy: JournalCheckpointPolicy,
    tag: &str,
) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-hp-{tag}"),
            run_id: format!("run-hp-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x44; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: policy,
    }
    .sign(
        LogicalGraphId::new([0x31; 32]),
        "offline-replay/hp-genesis",
        "owner",
        writer,
    )
    .unwrap()
}

fn build_chain(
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
        let payload = JournalPayload::InlineCbor(
            encode_canonical(&Value::Text(format!("hp-entry-{seq}"))).unwrap(),
        );
        let opened = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev,
            writer_set_epoch: 0,
            payload,
        }
        .sign(
            LogicalGraphId::new([0x32; 32]),
            "offline-replay/hp-entry",
            "writer",
            writer,
        )
        .unwrap();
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
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: prev_cp,
        chain_acc_hash,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let digest = cp.attestation_digest();
    let mut atts: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation::sign(w, &digest))
        .collect();
    atts.sort_by_key(|a| a.key);
    cp.witness_sigs = atts;
    cp.sign(
        LogicalGraphId::new([0x31; 32]),
        "offline-replay/hp-cp",
        "writer",
        writer,
    )
    .unwrap()
}

fn make_handover(
    genesis: &OpenedJournalGenesis,
    from_epoch: u64,
    prev_handover_id: Option<HandoverId>,
    anchor_entry: &OpenedJournalEntry,
    anchor_acc: [u8; DIGEST_BYTES],
    outgoing_policy: &JournalCheckpointPolicy,
    outgoing_signers: &[&SigningKey],
    next_policy: JournalCheckpointPolicy,
    incoming_signers: &[&SigningKey],
    reason: &str,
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
        anchor_checkpoint_id: None,
        prev_policy_digest: policy_digest(outgoing_policy).unwrap(),
        next_policy,
        reason: reason.to_owned(),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn witness_handover_is_idempotent_rejects_epoch_conflict_and_persists_across_reopen() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("handover_replay.redb");
    let (writer, w0a, w0b, w1a, w1b) = (
        key_from_seed(1),
        key_from_seed(2),
        key_from_seed(3),
        key_from_seed(4),
        key_from_seed(5),
    );
    let p0 = policy_of(8, 2, &[&w0a, &w0b]);
    let p1 = policy_of(8, 2, &[&w1a, &w1b]);

    let genesis = make_genesis(&writer, p0.clone(), "ho");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain(&store, &genesis, &writer, 4);

    let ho = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
        "epoch-0-to-1",
    );

    let first = store.maintenance().apply_witness_handover(&ho).unwrap();
    assert!(matches!(
        first,
        HandoverOutcome::Applied {
            active_epoch: 1,
            ..
        }
    ));

    // Exact replay of the same canonical handover must be idempotent.
    let second = store.maintenance().apply_witness_handover(&ho).unwrap();
    assert!(matches!(
        second,
        HandoverOutcome::AlreadyApplied {
            active_epoch: 1,
            ..
        }
    ));

    // Conflicting handover for epoch 1 (different reason / anchor) must fail closed.
    let conflict_ho = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
        "conflicting-epoch-1",
    );
    assert!(matches!(
        store.maintenance().apply_witness_handover(&conflict_ho),
        Err(JournalMaintenanceError::Conflict(_))
    ));

    // Reopen and verify active policy and handover list persisted cleanly.
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    let (epoch, active_policy) = reopened
        .maintenance()
        .active_checkpoint_policy(&genesis.id)
        .unwrap();
    assert_eq!(epoch, 1);
    assert_eq!(active_policy, p1);
    assert_eq!(
        reopened
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn retention_pins_tighten_conservatively_and_fail_closed_on_clock_regression() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("pins_replay.redb");
    let (writer, w0) = (key_from_seed(11), key_from_seed(12));
    let p0 = policy_of(8, 1, &[&w0]);

    let genesis = make_genesis(&writer, p0, "pins");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();

    // Invalid blank pin_id and retain_from_seq == 0 must fail validation.
    let bad_pin = JournalRetentionPin {
        journal_id: genesis.id,
        pin_id: "   ".to_owned(),
        retain_from_seq: 1,
        reason: JournalPinReason::AuditHold,
        created_mono_ms: 100,
        expires_at_mono_ms: Some(500),
    };
    assert!(matches!(
        store.maintenance().pin_retention(bad_pin),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    // First pin retains from seq 4 until mono_ms 500.
    let p_a = store
        .maintenance()
        .pin_retention(JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "replica-a".to_owned(),
            retain_from_seq: 4,
            reason: JournalPinReason::ReplicaCursor,
            created_mono_ms: 200,
            expires_at_mono_ms: Some(500),
        })
        .unwrap();
    assert_eq!(p_a.retain_from_seq, 4);

    // Re-pinning with looser seq (6) and earlier expiry (300) must tighten conservatively
    // to min(4, 6) = 4 and max(500, 300) = 500.
    let p_merged = store
        .maintenance()
        .pin_retention(JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "replica-a".to_owned(),
            retain_from_seq: 6,
            reason: JournalPinReason::ReplicaCursor,
            created_mono_ms: 250,
            expires_at_mono_ms: Some(300),
        })
        .unwrap();
    assert_eq!(p_merged.retain_from_seq, 4);
    assert_eq!(p_merged.expires_at_mono_ms, Some(500));

    // Clock regression (`now_mono_ms < created_mono_ms`) must fail closed as active.
    assert!(p_merged.is_active_at(100));
    assert!(p_merged.is_active_at(499));
    assert!(!p_merged.is_active_at(500));

    assert!(
        store
            .maintenance()
            .unpin_retention(&genesis.id, "replica-a")
            .unwrap()
    );
    assert!(
        !store
            .maintenance()
            .unpin_retention(&genesis.id, "replica-a")
            .unwrap()
    );
}

#[test]
fn prefix_prune_respects_active_pins_rejects_regression_and_replays_cleanly_after_reopen() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("prune_replay.redb");
    let (writer, w0) = (key_from_seed(21), key_from_seed(22));
    let p0 = policy_of(8, 1, &[&w0]);

    let genesis = make_genesis(&writer, p0.clone(), "prune");
    let store = GraphJournalStore::open(&db_path).unwrap();
    store.put_genesis(&genesis).unwrap();
    let (entries, accs) = build_chain(&store, &genesis, &writer, 5);

    let cp2 = make_checkpoint(&genesis, &writer, &entries[1], accs[1], None, &[&w0]);
    let cp3 = make_checkpoint(
        &genesis,
        &writer,
        &entries[2],
        accs[2],
        Some(cp2.id),
        &[&w0],
    );
    store.ingest_checkpoint(&cp2).unwrap();
    store.ingest_checkpoint(&cp3).unwrap();

    let tomb3_payload =
        PrefixPrunePayload::from_checkpoint(&cp3, 0, &p0, None, None, "prune-through-3").unwrap();
    let tomb3 = PrefixPruneTombstone::sign(tomb3_payload, 0, &p0, &[&w0]).unwrap();

    // Active pin at seq 2 must block pruning through seq 3 (including on regressed clock).
    store
        .maintenance()
        .pin_retention(JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "hold-seq-2".to_owned(),
            retain_from_seq: 2,
            reason: JournalPinReason::AuditHold,
            created_mono_ms: 500,
            expires_at_mono_ms: Some(1000),
        })
        .unwrap();
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb3, 100),
        Err(JournalMaintenanceError::PrefixPinned { .. })
    ));

    // Once past expiry (`now_mono_ms = 1000`), pruning succeeds and is idempotent.
    let first = store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb3, 1000)
        .unwrap();
    assert!(matches!(first, PruneOutcome::Pruned(_)));

    let replay_prune = store
        .maintenance()
        .prune_prefix_before_checkpoint(&tomb3, 1001)
        .unwrap();
    assert!(matches!(replay_prune, PruneOutcome::AlreadyPruned(_)));

    // Attempting to prune an earlier checkpoint (`seq 2 < 3`) must fail with PruneRegression.
    let tomb2_payload =
        PrefixPrunePayload::from_checkpoint(&cp2, 0, &p0, None, None, "regressive-prune-2")
            .unwrap();
    let tomb2 = PrefixPruneTombstone::sign(tomb2_payload, 0, &p0, &[&w0]).unwrap();
    assert!(matches!(
        store
            .maintenance()
            .prune_prefix_before_checkpoint(&tomb2, 1002),
        Err(JournalMaintenanceError::PruneRegression {
            existing_seq: 3,
            requested_seq: 2,
        })
    ));

    // Reopen and verify pruned journal replays cleanly from anchor through seq 5.
    // FullChainOnly refuses a pruned prefix (PrefixPruned); replay from the
    // prune anchor runs under TrustedQuorum.
    drop(store);
    let reopened = GraphJournalStore::open(&db_path).unwrap();
    let opened = reopened
        .open_journal(&genesis.id, None, CheckpointTrustPolicy::TrustedQuorum)
        .unwrap();
    assert!(matches!(
        opened.status,
        JournalStatus::Clean { head_seq: 5, chain_acc_hash, .. }
            if chain_acc_hash == accs[4]
    ));
}
