//! Defensive offline-replay verification tests for transactional witness
//! handover, monotonic retention pins, and verifiable prefix pruning
//! (`id_store::graph_journal_maintenance`, Refs #20785).
//!
//! Covers fail-closed retention pin clock-regression behavior, active pin
//! enforcement during prefix pruning, prune-boundary regression rejection, and
//! dual-quorum witness handover idempotency vs. conflicting epoch rejection.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, WitnessAttestation, WriterSetSpec, advance_chain_acc,
    expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_handover::{
    JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{
    GraphJournalMaintenanceStore, HandoverOutcome, JournalMaintenanceError, JournalPinReason,
    JournalRetentionPin, PruneOutcome,
};
use id_store::graph_journal_store::GraphJournalStore;
use tempfile::tempdir;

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
    writer: &SigningKey,
    policy: JournalCheckpointPolicy,
    tag: &str,
) -> OpenedJournalGenesis {
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
        },
        checkpoint_policy: policy,
    }
    .sign(graph_id(1), "test/genesis", "owner", writer)
    .expect("sign genesis")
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
        let skip_prev = expected_skip_target(seq).map(|skip_seq| {
            (
                skip_seq,
                entries[usize::try_from(skip_seq - 1).expect("idx")].id,
            )
        });
        let payload = JournalPayload::InlineCbor(
            encode_canonical(&Value::Text(format!("entry-{seq}"))).expect("encode cbor"),
        );
        let opened = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev,
            writer_set_epoch: 0,
            payload,
        }
        .sign(graph_id(2), "test/entry", "writer", writer)
        .expect("sign entry");
        store.ingest_entry(&opened).expect("ingest entry");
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
    cp.sign(graph_id(1), "test/cp", "writer", writer)
        .expect("sign checkpoint")
}

#[test]
fn retention_pin_fails_closed_on_clock_regression_and_invalid_fields() {
    let writer = key_from_seed(1);
    let w0 = key_from_seed(10);
    let genesis = make_genesis(&writer, policy_of(4, 1, &[&w0]), "pin-val");

    let pin = JournalRetentionPin {
        journal_id: genesis.id,
        pin_id: "replica-cursor-1".to_owned(),
        retain_from_seq: 2,
        reason: JournalPinReason::ReplicaCursor,
        created_mono_ms: 5_000,
        expires_at_mono_ms: Some(10_000),
    };
    pin.validate().expect("valid pin");

    // Clock regression (now < created) MUST fail closed as active.
    assert!(pin.is_active_at(0));
    assert!(pin.is_active_at(4_999));
    assert!(pin.is_active_at(5_000));
    assert!(pin.is_active_at(9_999));
    assert!(!pin.is_active_at(10_000));

    let bad_seq = JournalRetentionPin {
        retain_from_seq: 0,
        ..pin.clone()
    };
    assert!(matches!(
        bad_seq.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let bad_expiry = JournalRetentionPin {
        expires_at_mono_ms: Some(4_999),
        ..pin.clone()
    };
    assert!(matches!(
        bad_expiry.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let bad_id = JournalRetentionPin {
        pin_id: "   \n".to_owned(),
        ..pin
    };
    assert!(matches!(
        bad_id.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));
}

#[test]
fn active_retention_pin_blocks_prefix_prune_until_expiry_and_is_idempotent() {
    let dir = tempdir().expect("tempdir");
    let store = GraphJournalStore::open(dir.path().join("journal.redb")).expect("open store");
    let maint = GraphJournalMaintenanceStore::new(&store);

    let writer = key_from_seed(2);
    let w0a = key_from_seed(11);
    let w0b = key_from_seed(12);
    let pol0 = policy_of(4, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, pol0.clone(), "pin-prune");
    store.put_genesis(&genesis).expect("put genesis");

    let (entries, accs) = build_chain(&store, &genesis, &writer, 6);
    let cp4 = make_checkpoint(&genesis, &writer, &entries[3], accs[3], None, &[&w0a, &w0b]);
    store.ingest_checkpoint(&cp4).expect("ingest cp4");

    maint
        .pin_retention(JournalRetentionPin {
            journal_id: genesis.id,
            pin_id: "audit-hold-1".to_owned(),
            retain_from_seq: 2,
            reason: JournalPinReason::AuditHold,
            created_mono_ms: 1_000,
            expires_at_mono_ms: Some(2_000),
        })
        .expect("pin retention");

    let payload = PrefixPrunePayload::from_checkpoint(&cp4, 0, &pol0, None, None, "compact-4")
        .expect("prune payload");
    let tombstone =
        PrefixPruneTombstone::sign(payload, 0, &pol0, &[&w0a, &w0b]).expect("sign tombstone");

    // Blocked while active and under clock regression.
    assert!(matches!(
        maint.prune_prefix_before_checkpoint(&tombstone, 500),
        Err(JournalMaintenanceError::PrefixPinned {
            retain_from_seq: 2,
            requested_prune_seq: 4,
            ..
        })
    ));
    assert!(matches!(
        maint.prune_prefix_before_checkpoint(&tombstone, 1_500),
        Err(JournalMaintenanceError::PrefixPinned { .. })
    ));

    // Succeeds once monotonic expiry is reached, and replays idempotently.
    let first = maint
        .prune_prefix_before_checkpoint(&tombstone, 2_000)
        .expect("prune after expiry");
    assert!(matches!(
        first,
        PruneOutcome::Pruned(ref report) if report.pruned_through_seq == 4 && report.entries_deleted == 4
    ));

    let second = maint
        .prune_prefix_before_checkpoint(&tombstone, 2_500)
        .expect("idempotent prune");
    assert!(matches!(second, PruneOutcome::AlreadyPruned(_)));
}

#[test]
fn prefix_prune_rejects_regression_behind_committed_tombstone() {
    let dir = tempdir().expect("tempdir");
    let store = GraphJournalStore::open(dir.path().join("journal.redb")).expect("open store");
    let maint = GraphJournalMaintenanceStore::new(&store);

    let writer = key_from_seed(3);
    let w0a = key_from_seed(13);
    let w0b = key_from_seed(14);
    let pol0 = policy_of(3, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, pol0.clone(), "prune-regress");
    store.put_genesis(&genesis).expect("put genesis");

    let (entries, accs) = build_chain(&store, &genesis, &writer, 7);
    let cp3 = make_checkpoint(&genesis, &writer, &entries[2], accs[2], None, &[&w0a, &w0b]);
    store.ingest_checkpoint(&cp3).expect("ingest cp3");
    let cp6 = make_checkpoint(
        &genesis,
        &writer,
        &entries[5],
        accs[5],
        Some(cp3.id),
        &[&w0a, &w0b],
    );
    store.ingest_checkpoint(&cp6).expect("ingest cp6");

    let t6 = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp6, 0, &pol0, None, None, "prune-6")
            .expect("payload 6"),
        0,
        &pol0,
        &[&w0a, &w0b],
    )
    .expect("sign t6");
    maint
        .prune_prefix_before_checkpoint(&t6, 100)
        .expect("prune through 6");

    let t3 = PrefixPruneTombstone::sign(
        PrefixPrunePayload::from_checkpoint(&cp3, 0, &pol0, None, None, "regress-3")
            .expect("payload 3"),
        0,
        &pol0,
        &[&w0a, &w0b],
    )
    .expect("sign t3");
    assert!(matches!(
        maint.prune_prefix_before_checkpoint(&t3, 200),
        Err(JournalMaintenanceError::PruneRegression {
            existing_seq: 6,
            requested_seq: 3,
        })
    ));
}

#[test]
fn witness_handover_idempotency_and_conflicting_epoch_rejection() {
    let dir = tempdir().expect("tempdir");
    let store = GraphJournalStore::open(dir.path().join("journal.redb")).expect("open store");
    let maint = GraphJournalMaintenanceStore::new(&store);

    let writer = key_from_seed(4);
    let w0a = key_from_seed(20);
    let w0b = key_from_seed(21);
    let w1a = key_from_seed(22);
    let w1b = key_from_seed(23);
    let w1c = key_from_seed(24);
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let p1_alt = policy_of(4, 2, &[&w1a, &w1c]);

    let genesis = make_genesis(&writer, p0.clone(), "handover-conflict");
    store.put_genesis(&genesis).expect("put genesis");
    let (entries, accs) = build_chain(&store, &genesis, &writer, 5);
    let cp4 = make_checkpoint(&genesis, &writer, &entries[3], accs[3], None, &[&w0a, &w0b]);
    store.ingest_checkpoint(&cp4).expect("ingest cp4");

    let h1 = WitnessHandoverCheckpoint::sign(
        WitnessHandoverPayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: genesis.id,
            from_epoch: 0,
            to_epoch: 1,
            prev_handover_id: None,
            anchor_seq: entries[3].entry.seq,
            anchor_entry_id: entries[3].id,
            anchor_chain_acc_hash: accs[3],
            anchor_checkpoint_id: Some(cp4.id),
            prev_policy_digest: policy_digest(&p0).expect("p0 digest"),
            next_policy: p1.clone(),
            reason: "rotate epoch 0 -> 1".to_owned(),
        },
        &p0,
        &[&w0a, &w0b],
        &[&w1a, &w1b],
    )
    .expect("sign h1");

    assert!(matches!(
        maint.apply_witness_handover(&h1).expect("apply h1"),
        HandoverOutcome::Applied {
            active_epoch: 1,
            ..
        }
    ));
    assert!(matches!(
        maint.apply_witness_handover(&h1).expect("replay h1"),
        HandoverOutcome::AlreadyApplied {
            active_epoch: 1,
            ..
        }
    ));

    let conflicting = WitnessHandoverCheckpoint::sign(
        WitnessHandoverPayload {
            v: JOURNAL_HANDOVER_WIRE_VERSION,
            journal_id: genesis.id,
            from_epoch: 0,
            to_epoch: 1,
            prev_handover_id: None,
            anchor_seq: entries[3].entry.seq,
            anchor_entry_id: entries[3].id,
            anchor_chain_acc_hash: accs[3],
            anchor_checkpoint_id: Some(cp4.id),
            prev_policy_digest: policy_digest(&p0).expect("p0 digest"),
            next_policy: p1_alt,
            reason: "conflicting epoch 0 -> 1".to_owned(),
        },
        &p0,
        &[&w0a, &w0b],
        &[&w1a, &w1c],
    )
    .expect("sign conflicting h1");

    assert!(matches!(
        maint.apply_witness_handover(&conflicting),
        Err(JournalMaintenanceError::Conflict(_))
    ));
}
