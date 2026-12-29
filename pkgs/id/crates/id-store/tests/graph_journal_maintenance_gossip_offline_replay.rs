//! Defensive offline-replay verification tests for `id_store::graph_journal_maintenance::gossip`.
//!
//! Covers multi-epoch handover seeding and epoch-ordered application from out-of-order
//! gossip logs, idempotent repeat apply, unknown-genesis fail-closed (`GenesisNotFound`),
//! forged/unanchored handover failure isolation, and non-destructive prune tombstone
//! handling (`IDEA-0686`, `#27653`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use tempfile::tempdir;

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, WitnessAttestation, WriterSetSpec, advance_chain_acc, genesis_chain_acc,
};
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_handover::{
    HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

use id_store::graph_journal_maintenance::JournalMaintenanceError;
use id_store::graph_journal_store::GraphJournalStore;

/// Mirror of `id_core::graph::journal`'s `pub(crate)` `witness_preimage`:
/// the witness attestation domain separator followed by the checkpoint digest.
/// Production verification recomputes this preimage, so a drift here fails tests.
fn witness_preimage(checkpoint_digest: &[u8; DIGEST_BYTES]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"id/journal-witness/v1\0");
    out.extend_from_slice(checkpoint_digest);
    out
}

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(37).wrapping_add(1);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x5A;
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
    scope_tag: &str,
) -> OpenedJournalGenesis {
    let mut writers = BTreeSet::new();
    writers.insert(writer.verifying_key().to_bytes());
    let genesis = JournalGenesis {
        scope: JournalScope::Session {
            session_id: scope_tag.to_owned(),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x42; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    };
    genesis
        .sign(graph_id(1), "test/genesis", "writer-0", writer)
        .unwrap()
}

fn populate_chain(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    len: usize,
) -> (Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>) {
    let mut entries = Vec::with_capacity(len);
    let mut accs = Vec::with_capacity(len);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for seq in 1..=(len as u64) {
        let payload_bytes = encode_canonical(&Value::Map(vec![(
            Value::Text("seq".to_owned()),
            Value::UInt(seq),
        )]))
        .unwrap();
        let entry = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: JournalPayload::InlineCbor(payload_bytes),
        };
        let opened = entry
            .sign(graph_id(1), "test/entry", "writer-0", writer)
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
    witnesses: &[&SigningKey],
) -> OpenedJournalCheckpoint {
    let mut cp = JournalCheckpoint {
        journal_id: genesis.id,
        checkpoint_seq: entry.entry.seq,
        entry_id: entry.id,
        prev_checkpoint_id: None,
        chain_acc_hash,
        state_snapshot: None,
        witness_sigs: Vec::new(),
    };
    let preimage = witness_preimage(&cp.attestation_digest());
    let mut atts: Vec<WitnessAttestation> = witnesses
        .iter()
        .map(|w| WitnessAttestation {
            key: w.verifying_key().to_bytes(),
            signature: w.sign(&preimage).to_bytes(),
        })
        .collect();
    atts.sort_by_key(|a| a.key);
    cp.witness_sigs = atts;
    cp.sign(graph_id(1), "test/cp", "writer-0", writer).unwrap()
}

#[allow(clippy::too_many_arguments)]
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
        reason: format!("rotate-{from_epoch}-to-{}", from_epoch + 1),
    };
    WitnessHandoverCheckpoint::sign(payload, outgoing_policy, outgoing_signers, incoming_signers)
        .unwrap()
}

#[test]
fn offline_replay_seed_gossip_fails_closed_for_unknown_genesis() {
    let dir = tempdir().unwrap();
    let store = GraphJournalStore::open(dir.path().join("unknown.redb")).unwrap();
    let unknown =
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [0x99; 32]));
    let mut log = GossipLog::new(GossipLimits::default());

    let err = store
        .maintenance()
        .seed_gossip(&unknown, &mut log)
        .unwrap_err();
    assert!(matches!(err, JournalMaintenanceError::GenesisNotFound(_)));
    assert_eq!(log.summary(&unknown).count, 0);
}

#[test]
fn offline_replay_apply_gossiped_handovers_sorts_out_of_order_epochs() {
    let dir = tempdir().unwrap();
    let (writer, w0a, w0b, w1a, w1b, w2a, w2b) = (
        key_from_seed(1),
        key_from_seed(10),
        key_from_seed(11),
        key_from_seed(20),
        key_from_seed(21),
        key_from_seed(30),
        key_from_seed(31),
    );
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let p2 = policy_of(4, 2, &[&w2a, &w2b]);

    let genesis = make_genesis(&writer, p0.clone(), "out-of-order");
    let target = GraphJournalStore::open(dir.path().join("target.redb")).unwrap();
    target.put_genesis(&genesis).unwrap();
    let (entries, accs) = populate_chain(&target, &genesis, &writer, 8);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[5],
        accs[5],
        None,
        &p1,
        &[&w1a, &w1b],
        p2,
        &[&w2a, &w2b],
    );

    // Publish epoch 1->2 BEFORE epoch 0->1 into the gossip log.
    let mut log = GossipLog::new(GossipLimits::default());
    log.publish(&GossipRecord::Handover(Box::new(h12.clone())))
        .unwrap();
    log.publish(&GossipRecord::Handover(Box::new(h01.clone())))
        .unwrap();

    let report = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((report.applied, report.already), (2, 0));
    assert!(report.failed.is_empty());
    assert_eq!(
        target.maintenance().list_handovers(&genesis.id).unwrap(),
        vec![h01, h12]
    );
}

#[test]
fn offline_replay_apply_gossiped_handovers_is_idempotent_on_repeat() {
    let dir = tempdir().unwrap();
    let (writer, w0a, w0b, w1a, w1b) = (
        key_from_seed(2),
        key_from_seed(12),
        key_from_seed(13),
        key_from_seed(22),
        key_from_seed(23),
    );
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let genesis = make_genesis(&writer, p0.clone(), "idempotent-gossip");

    let source = GraphJournalStore::open(dir.path().join("source.redb")).unwrap();
    let target = GraphJournalStore::open(dir.path().join("target.redb")).unwrap();
    source.put_genesis(&genesis).unwrap();
    target.put_genesis(&genesis).unwrap();
    let (entries, accs) = populate_chain(&source, &genesis, &writer, 6);
    for e in &entries {
        target.ingest_entry(e).unwrap();
    }

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[3],
        accs[3],
        None,
        &p0,
        &[&w0a, &w0b],
        p1,
        &[&w1a, &w1b],
    );
    source.maintenance().apply_witness_handover(&h01).unwrap();

    let mut log = GossipLog::new(GossipLimits::default());
    let seed = source
        .maintenance()
        .seed_gossip(&genesis.id, &mut log)
        .unwrap();
    assert_eq!((seed.published, seed.skipped), (1, 0));

    let first = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((first.applied, first.already), (1, 0));
    assert!(first.failed.is_empty());

    let second = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((second.applied, second.already), (0, 1));
    assert!(second.failed.is_empty());
}

#[test]
fn offline_replay_apply_gossiped_handovers_records_failure_for_epoch_gap() {
    let dir = tempdir().unwrap();
    let (writer, w0a, w0b, w1a, w1b, w2a, w2b) = (
        key_from_seed(3),
        key_from_seed(14),
        key_from_seed(15),
        key_from_seed(24),
        key_from_seed(25),
        key_from_seed(34),
        key_from_seed(35),
    );
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let p1 = policy_of(4, 2, &[&w1a, &w1b]);
    let p2 = policy_of(4, 2, &[&w2a, &w2b]);
    let genesis = make_genesis(&writer, p0.clone(), "epoch-gap-gossip");

    let target = GraphJournalStore::open(dir.path().join("gap.redb")).unwrap();
    target.put_genesis(&genesis).unwrap();
    let (entries, accs) = populate_chain(&target, &genesis, &writer, 7);

    let h01 = make_handover(
        &genesis,
        0,
        None,
        &entries[2],
        accs[2],
        None,
        &p0,
        &[&w0a, &w0b],
        p1.clone(),
        &[&w1a, &w1b],
    );
    let h12 = make_handover(
        &genesis,
        1,
        Some(h01.handover_id().unwrap()),
        &entries[5],
        accs[5],
        None,
        &p1,
        &[&w1a, &w1b],
        p2,
        &[&w2a, &w2b],
    );

    // Publish only h12 (missing epoch 0->1): store must reject and record in report.failed.
    let mut log = GossipLog::new(GossipLimits::default());
    log.publish(&GossipRecord::Handover(Box::new(h12))).unwrap();

    let report = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((report.applied, report.already), (0, 0));
    assert_eq!(report.failed.len(), 1);
    assert!(
        target
            .maintenance()
            .list_handovers(&genesis.id)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn offline_replay_apply_gossiped_handovers_ignores_tombstones_non_destructively() {
    let dir = tempdir().unwrap();
    let (writer, w0a, w0b) = (key_from_seed(4), key_from_seed(16), key_from_seed(17));
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, p0.clone(), "non-destructive-tombstone");

    let target = GraphJournalStore::open(dir.path().join("keep.redb")).unwrap();
    target.put_genesis(&genesis).unwrap();
    let (entries, accs) = populate_chain(&target, &genesis, &writer, 6);

    let cp3 = make_checkpoint(&genesis, &writer, &entries[2], accs[2], &[&w0a, &w0b]);
    let prune_payload =
        PrefixPrunePayload::from_checkpoint(&cp3, 0, &p0, None, None, "prune-through-3").unwrap();
    let tombstone = PrefixPruneTombstone::sign(prune_payload, 0, &p0, &[&w0a, &w0b]).unwrap();

    let mut log = GossipLog::new(GossipLimits::default());
    log.publish(&GossipRecord::Prune(Box::new(tombstone)))
        .unwrap();

    // Applying gossiped handovers must never auto-apply destructive prune tombstones.
    let report = target
        .maintenance()
        .apply_gossiped_handovers(&genesis.id, &log);
    assert_eq!((report.applied, report.already), (0, 0));
    assert!(report.failed.is_empty());
    assert!(
        target
            .maintenance()
            .get_prune_tombstone(&genesis.id)
            .unwrap()
            .is_none()
    );
}

#[test]
fn offline_replay_seed_gossip_on_empty_maintenance_state_publishes_zero_records() {
    let dir = tempdir().unwrap();
    let (writer, w0a, w0b) = (key_from_seed(5), key_from_seed(18), key_from_seed(19));
    let p0 = policy_of(4, 2, &[&w0a, &w0b]);
    let genesis = make_genesis(&writer, p0, "empty-maintenance");

    let store = GraphJournalStore::open(dir.path().join("empty.redb")).unwrap();
    store.put_genesis(&genesis).unwrap();
    let _ = populate_chain(&store, &genesis, &writer, 3);

    let mut log = GossipLog::new(GossipLimits::default());
    let seed = store
        .maintenance()
        .seed_gossip(&genesis.id, &mut log)
        .unwrap();
    assert_eq!((seed.published, seed.skipped), (0, 0));
    assert_eq!(seed.verifier.chain().active_epoch, 0);
    assert_eq!(log.summary(&genesis.id).count, 0);
}
