//! Property-based audit suite for `id_store::graph_journal_maintenance::gossip`
//! (`pkgs/id/crates/id-store/src/graph_journal_maintenance/gossip.rs`).
//!
//! Refs #27653, #4405.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T13:56:13Z,
//! local=2026-12-29T07:56:13-06:00.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalId,
    JournalMode, JournalPayload, JournalScope, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, WitnessAttestation, WriterSetSpec, advance_chain_acc,
    expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_gossip::{GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_handover::{
    HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, WitnessHandoverCheckpoint, WitnessHandoverPayload,
    policy_digest,
};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_journal_maintenance::{
    GossipApplyReport, GraphJournalMaintenanceStore, JournalMaintenanceError,
};
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::tempdir;

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(41).wrapping_add(13);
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
    tag: &str,
) -> TestResult<OpenedJournalGenesis> {
    let writers = BTreeSet::from([writer.verifying_key().to_bytes()]);
    let genesis = JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-135613-{tag}"),
            run_id: format!("run-135613-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x29; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(graph_id(3), "audit-135613/genesis", "owner", writer)?;
    Ok(genesis)
}

fn build_chain_with_skips(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    count: usize,
) -> TestResult<(Vec<OpenedJournalEntry>, Vec<[u8; DIGEST_BYTES]>)> {
    let mut entries: Vec<OpenedJournalEntry> = Vec::with_capacity(count);
    let mut accs = Vec::with_capacity(count);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    let count_u64 = u64::try_from(count)?;
    for seq in 1..=count_u64 {
        let skip_prev = match expected_skip_target(seq) {
            Some(skip_seq) => {
                let idx = usize::try_from(skip_seq.saturating_sub(1))?;
                entries.get(idx).map(|entry| (skip_seq, entry.id))
            }
            None => None,
        };
        let payload = JournalPayload::InlineCbor(encode_canonical(&Value::Text(format!(
            "entry-135613-{seq}"
        )))?);
        let opened = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev,
            writer_set_epoch: 0,
            payload,
        }
        .sign(graph_id(4), "audit-135613/entry", "writer", writer)?;
        store.ingest_entry(&opened)?;
        acc = advance_chain_acc(&acc, &opened.id);
        prev = opened.id;
        entries.push(opened);
        accs.push(acc);
    }
    Ok((entries, accs))
}

fn make_checkpoint(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    entry: &OpenedJournalEntry,
    chain_acc_hash: [u8; DIGEST_BYTES],
    prev_cp: Option<EnvelopeId>,
    witnesses: &[&SigningKey],
) -> TestResult<OpenedJournalCheckpoint> {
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
    let opened = cp.sign(graph_id(3), "audit-135613/cp", "writer", writer)?;
    Ok(opened)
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
) -> TestResult<WitnessHandoverCheckpoint> {
    let payload = WitnessHandoverPayload {
        v: JOURNAL_HANDOVER_WIRE_VERSION,
        journal_id: genesis.id,
        from_epoch,
        to_epoch: from_epoch.saturating_add(1),
        prev_handover_id,
        anchor_seq: anchor_entry.entry.seq,
        anchor_entry_id: anchor_entry.id,
        anchor_chain_acc_hash: anchor_acc,
        anchor_checkpoint_id: anchor_cp,
        prev_policy_digest: policy_digest(outgoing_policy)?,
        next_policy,
        reason: format!(
            "audit-135613 handover {from_epoch} -> {}",
            from_epoch.saturating_add(1)
        ),
    };
    let handover = WitnessHandoverCheckpoint::sign(
        payload,
        outgoing_policy,
        outgoing_signers,
        incoming_signers,
    )?;
    Ok(handover)
}

fn populate_multi_epoch(
    stores: &[&GraphJournalStore],
    seed_base: u8,
    epochs: usize,
    tag: &str,
) -> TestResult<(OpenedJournalGenesis, Vec<WitnessHandoverCheckpoint>)> {
    let writer = signing_key(seed_base);
    let mut witness_pairs = Vec::with_capacity(epochs.saturating_add(1));
    let mut policies = Vec::with_capacity(epochs.saturating_add(1));
    for e in 0..=epochs {
        let offset = u8::try_from(e.saturating_mul(2))?;
        let wa = signing_key(seed_base.wrapping_add(10).wrapping_add(offset));
        let wb = signing_key(seed_base.wrapping_add(11).wrapping_add(offset));
        policies.push(policy_of(4, 2, &[&wa, &wb]));
        witness_pairs.push((wa, wb));
    }
    let first_policy = policies.first().ok_or("missing initial policy")?.clone();
    let genesis = make_genesis(&writer, first_policy, tag)?;
    let entry_count = epochs.saturating_mul(4).saturating_add(4);
    let mut handovers = Vec::with_capacity(epochs);

    for (store_idx, store) in stores.iter().enumerate() {
        store.put_genesis(&genesis)?;
        let (entries, accs) = build_chain_with_skips(store, &genesis, &writer, entry_count)?;
        let mut prev_cp_id: Option<EnvelopeId> = None;
        let mut prev_handover_id: Option<HandoverId> = None;

        for e in 0..epochs {
            let entry_idx = e.saturating_mul(4).saturating_add(3);
            let anchor_entry = entries.get(entry_idx).ok_or("missing anchor entry")?;
            let anchor_acc = *accs.get(entry_idx).ok_or("missing anchor acc")?;
            let (out_a, out_b) = witness_pairs.get(e).ok_or("missing outgoing witnesses")?;
            let (in_a, in_b) = witness_pairs
                .get(e.saturating_add(1))
                .ok_or("missing incoming witnesses")?;
            let out_pol = policies.get(e).ok_or("missing outgoing policy")?;
            let in_pol = policies
                .get(e.saturating_add(1))
                .ok_or("missing incoming policy")?;

            let cp = make_checkpoint(
                &genesis,
                &writer,
                anchor_entry,
                anchor_acc,
                prev_cp_id,
                &[out_a, out_b],
            )?;
            store.ingest_checkpoint(&cp)?;
            prev_cp_id = Some(cp.id);

            let handover = make_handover(
                &genesis,
                u64::try_from(e)?,
                prev_handover_id,
                anchor_entry,
                anchor_acc,
                prev_cp_id,
                out_pol,
                &[out_a, out_b],
                in_pol.clone(),
                &[in_a, in_b],
            )?;
            prev_handover_id = Some(handover.handover_id()?);
            if store_idx == 0 {
                handovers.push(handover);
            }
        }
    }
    Ok((genesis, handovers))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn prop_seed_gossip_unknown_journal_returns_genesis_not_found(
        digest in prop::array::uniform32(any::<u8>()),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store = GraphJournalStore::open(dir.path().join("unknown.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        let jid = JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest));
        let mut log = GossipLog::new(GossipLimits::default());
        let res = maint.seed_gossip(&jid, &mut log);
        prop_assert!(matches!(res, Err(JournalMaintenanceError::GenesisNotFound(id)) if id == jid));
        prop_assert!(log.ids(&jid).is_empty());
    }

    #[test]
    fn prop_seed_gossip_empty_journal_publishes_zero_and_apply_is_noop(
        seed in any::<u8>(),
        tag in "[a-z0-9]{1,8}",
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store = GraphJournalStore::open(dir.path().join("empty.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let writer = signing_key(seed);
        let wa = signing_key(seed.wrapping_add(1));
        let wb = signing_key(seed.wrapping_add(2));
        let genesis = make_genesis(&writer, policy_of(4, 2, &[&wa, &wb]), &tag)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        store
            .put_genesis(&genesis)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        let mut log = GossipLog::new(GossipLimits::default());
        let seeded = maint
            .seed_gossip(&genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seeded.published, 0);
        prop_assert_eq!(seeded.skipped, 0);
        let report = maint.apply_gossiped_handovers(&genesis.id, &log);
        prop_assert_eq!(report, GossipApplyReport::default());
    }

    #[test]
    fn prop_seed_and_apply_multi_epoch_handovers_converge_and_are_idempotent(
        seed in any::<u8>(),
        epochs in 1usize..=3,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_store = GraphJournalStore::open(dir.path().join("src.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let dst_store = GraphJournalStore::open(dir.path().join("dst.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (genesis, handovers) =
            populate_multi_epoch(&[&src_store, &dst_store], seed, epochs, "conv")
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_maint = GraphJournalMaintenanceStore::new(&src_store);
        let dst_maint = GraphJournalMaintenanceStore::new(&dst_store);

        for h in &handovers {
            src_maint
                .apply_witness_handover(h)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let mut log = GossipLog::new(GossipLimits::default());
        let seeded = src_maint
            .seed_gossip(&genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seeded.published, epochs);
        prop_assert_eq!(seeded.skipped, 0);

        let first = dst_maint.apply_gossiped_handovers(&genesis.id, &log);
        prop_assert_eq!(first.applied, epochs);
        prop_assert_eq!(first.already, 0);
        prop_assert!(first.failed.is_empty());

        let second = dst_maint.apply_gossiped_handovers(&genesis.id, &log);
        prop_assert_eq!(second.applied, 0);
        prop_assert_eq!(second.already, epochs);
        prop_assert!(second.failed.is_empty());

        let src_list = src_maint
            .list_handovers(&genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let dst_list = dst_maint
            .list_handovers(&genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(dst_list, src_list);
    }

    #[test]
    fn prop_apply_gossiped_handovers_sorts_reverse_inserted_epochs(
        seed in any::<u8>(),
        epochs in 2usize..=3,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let src_store = GraphJournalStore::open(dir.path().join("rev_src.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let dst_store = GraphJournalStore::open(dir.path().join("rev_dst.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (genesis, handovers) =
            populate_multi_epoch(&[&src_store, &dst_store], seed, epochs, "rev")
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let dst_maint = GraphJournalMaintenanceStore::new(&dst_store);

        let mut log = GossipLog::new(GossipLimits::default());
        for h in handovers.iter().rev() {
            log.publish(&GossipRecord::Handover(Box::new(h.clone())))
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let report = dst_maint.apply_gossiped_handovers(&genesis.id, &log);
        prop_assert_eq!(report.applied, epochs);
        prop_assert_eq!(report.already, 0);
        prop_assert!(report.failed.is_empty());
    }

    #[test]
    fn prop_seed_gossip_respects_max_per_journal_capacity_without_underflow(
        seed in any::<u8>(),
        cap in 0usize..=2,
    ) {
        let epochs = 3usize;
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store = GraphJournalStore::open(dir.path().join("cap.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (genesis, handovers) = populate_multi_epoch(&[&store], seed, epochs, "cap")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        for h in &handovers {
            maint
                .apply_witness_handover(h)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let mut log = GossipLog::new(GossipLimits {
            max_per_journal: cap,
            ..GossipLimits::default()
        });
        let seeded = maint
            .seed_gossip(&genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(seeded.published <= cap);
        prop_assert_eq!(seeded.published.saturating_add(seeded.skipped), epochs);
    }
}
