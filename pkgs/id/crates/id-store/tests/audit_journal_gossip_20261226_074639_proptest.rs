//! Property-based audit suite for `id_store::graph_journal_maintenance::gossip`
//! (`Refs #27653`, `Refs #4405`).
//!
//! Validates store-backed journal gossip seeding and handover application:
//! - Multi-epoch `seed_gossip` and `apply_gossiped_handovers` convergence and
//!   idempotence across `redb`-backed `GraphJournalStore` instances.
//! - Out-of-order `GossipLog` insertion sorting by `from_epoch` in
//!   `apply_gossiped_handovers`.
//! - `GossipLimits::max_per_journal` capacity enforcement: `published + skipped`
//!   accounting without underflow while `GossipSeed::verifier` still advances.
//! - Prune tombstone publication by `seed_gossip` paired with deliberate
//!   non-application of tombstones by `apply_gossiped_handovers`.
//! - Per-journal isolation and `GenesisNotFound` error handling.
//! - Conflicting same-epoch handover rejection into `GossipApplyReport::failed`
//!   without corrupting persisted store state.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    JournalCheckpoint, JournalCheckpointPolicy, JournalEntry, JournalGenesis, JournalMode,
    JournalPayload, JournalScope, OpenedJournalCheckpoint, OpenedJournalEntry,
    OpenedJournalGenesis, WitnessAttestation, WriterSetSpec, advance_chain_acc,
    expected_skip_target, genesis_chain_acc,
};
use id_core::graph::journal_gossip::{GossipKind, GossipLimits, GossipLog, GossipRecord};
use id_core::graph::journal_handover::{
    HandoverId, JOURNAL_HANDOVER_WIRE_VERSION, PrefixPrunePayload, PrefixPruneTombstone,
    WitnessHandoverCheckpoint, WitnessHandoverPayload, policy_digest,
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
) -> TestResult<OpenedJournalGenesis> {
    let writers = BTreeSet::from([writer.verifying_key().to_bytes()]);
    let genesis = JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-{tag}"),
            run_id: format!("run-{tag}"),
        },
        mode: JournalMode::StrictChain,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x19; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: policy,
    }
    .sign(graph_id(1), "test/genesis", "owner", writer)?;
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
            "entry-{seq}"
        )))?);
        let opened = JournalEntry {
            journal_id: genesis.id,
            seq,
            prev: vec![prev],
            skip_prev,
            writer_set_epoch: 0,
            payload,
        }
        .sign(graph_id(2), "test/entry", "writer", writer)?;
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
    let opened = cp.sign(graph_id(1), "test/cp", "writer", writer)?;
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
        reason: format!("handover {from_epoch} -> {}", from_epoch.saturating_add(1)),
    };
    let handover = WitnessHandoverCheckpoint::sign(
        payload,
        outgoing_policy,
        outgoing_signers,
        incoming_signers,
    )?;
    Ok(handover)
}

struct MultiEpochFixture {
    genesis: OpenedJournalGenesis,
    policies: Vec<JournalCheckpointPolicy>,
    witness_pairs: Vec<(SigningKey, SigningKey)>,
    checkpoints: Vec<OpenedJournalCheckpoint>,
    handovers: Vec<WitnessHandoverCheckpoint>,
}

fn build_multi_epoch_fixture(
    stores: &[&GraphJournalStore],
    seed_base: u8,
    epochs: usize,
    tag: &str,
) -> TestResult<MultiEpochFixture> {
    let writer = key_from_seed(seed_base);
    let mut witness_pairs = Vec::with_capacity(epochs.saturating_add(1));
    let mut policies = Vec::with_capacity(epochs.saturating_add(1));
    for e in 0..=epochs {
        let offset = u8::try_from(e.saturating_mul(2))?;
        let wa = key_from_seed(seed_base.wrapping_add(10).wrapping_add(offset));
        let wb = key_from_seed(seed_base.wrapping_add(11).wrapping_add(offset));
        policies.push(policy_of(4, 2, &[&wa, &wb]));
        witness_pairs.push((wa, wb));
    }

    let first_policy = policies
        .first()
        .ok_or("missing initial policy")?
        .clone();
    let genesis = make_genesis(&writer, first_policy, tag)?;
    let entry_count = epochs.saturating_mul(4).saturating_add(4);

    let mut checkpoints = Vec::with_capacity(epochs);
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
                Some(cp.id),
                out_pol,
                &[out_a, out_b],
                in_pol.clone(),
                &[in_a, in_b],
            )?;
            prev_handover_id = Some(handover.handover_id()?);

            if store_idx == 0 {
                checkpoints.push(cp);
                handovers.push(handover);
            }
        }
    }

    Ok(MultiEpochFixture {
        genesis,
        policies,
        witness_pairs,
        checkpoints,
        handovers,
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_seed_and_apply_multi_epoch_handovers_converge_and_are_idempotent(
        epochs in 1usize..=3,
        seed_base in 1u8..=40,
        tag_num in 0u32..10_000,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let source = GraphJournalStore::open(dir.path().join("source.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let target = GraphJournalStore::open(dir.path().join("target.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let fixture = build_multi_epoch_fixture(
            &[&source, &target],
            seed_base,
            epochs,
            &format!("conv-{tag_num}"),
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let src_maint = GraphJournalMaintenanceStore::new(&source);
        let dst_maint = GraphJournalMaintenanceStore::new(&target);

        for handover in &fixture.handovers {
            src_maint
                .apply_witness_handover(handover)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let epochs_u64 = u64::try_from(epochs)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut log = GossipLog::new(GossipLimits::default());

        let seed = src_maint
            .seed_gossip(&fixture.genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seed.published, epochs);
        prop_assert_eq!(seed.skipped, 0);
        prop_assert_eq!(seed.verifier.chain().active_epoch, epochs_u64);
        let first_summary = log.summary(&fixture.genesis.id);
        prop_assert_eq!(first_summary.count, epochs_u64);

        // Re-seeding the same log is idempotent.
        let seed_again = src_maint
            .seed_gossip(&fixture.genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seed_again.published, epochs);
        prop_assert_eq!(seed_again.skipped, 0);
        prop_assert_eq!(log.summary(&fixture.genesis.id), first_summary);

        // Applying gossiped handovers converges target store to identical handovers and epoch.
        let report = dst_maint.apply_gossiped_handovers(&fixture.genesis.id, &log);
        prop_assert_eq!(report.applied, epochs);
        prop_assert_eq!(report.already, 0);
        prop_assert!(report.failed.is_empty());

        let dst_handovers = dst_maint
            .list_handovers(&fixture.genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(dst_handovers, fixture.handovers);

        let (active_epoch, _) = dst_maint
            .active_checkpoint_policy(&fixture.genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(active_epoch, epochs_u64);

        // Re-applying the same log is idempotent.
        let again = dst_maint.apply_gossiped_handovers(&fixture.genesis.id, &log);
        prop_assert_eq!(again.applied, 0);
        prop_assert_eq!(again.already, epochs);
        prop_assert!(again.failed.is_empty());
    }

    #[test]
    fn prop_apply_gossiped_handovers_sorts_out_of_order_insertion(
        epochs in 2usize..=3,
        reverse_publish in any::<bool>(),
        seed_base in 41u8..=80,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let target = GraphJournalStore::open(dir.path().join("target.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let fixture = build_multi_epoch_fixture(&[&target], seed_base, epochs, "order")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut log = GossipLog::new(GossipLimits::default());
        if reverse_publish {
            for handover in fixture.handovers.iter().rev() {
                log.publish(&GossipRecord::Handover(Box::new(handover.clone())))
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
        } else {
            for handover in &fixture.handovers {
                log.publish(&GossipRecord::Handover(Box::new(handover.clone())))
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
        }

        let dst_maint = GraphJournalMaintenanceStore::new(&target);
        let report = dst_maint.apply_gossiped_handovers(&fixture.genesis.id, &log);
        prop_assert_eq!(report.applied, epochs);
        prop_assert_eq!(report.already, 0);
        prop_assert!(report.failed.is_empty());

        let persisted = dst_maint
            .list_handovers(&fixture.genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(persisted, fixture.handovers);
    }

    #[test]
    fn prop_seed_gossip_respects_log_capacity_and_advances_verifier(
        epochs in 1usize..=3,
        cap in 0usize..=3,
        seed_base in 81u8..=120,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let source = GraphJournalStore::open(dir.path().join("source.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let fixture = build_multi_epoch_fixture(&[&source], seed_base, epochs, "cap")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let src_maint = GraphJournalMaintenanceStore::new(&source);
        for handover in &fixture.handovers {
            src_maint
                .apply_witness_handover(handover)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let mut log = GossipLog::new(GossipLimits {
            max_per_journal: cap,
            max_record_bytes: 256 * 1024,
        });
        let seed = src_maint
            .seed_gossip(&fixture.genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let expected_published = epochs.min(cap);
        let expected_skipped = epochs.saturating_sub(cap);
        let expected_count_u64 = u64::try_from(expected_published)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let epochs_u64 = u64::try_from(epochs)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        prop_assert_eq!(seed.published, expected_published);
        prop_assert_eq!(seed.skipped, expected_skipped);
        prop_assert_eq!(seed.published.saturating_add(seed.skipped), epochs);
        prop_assert_eq!(log.summary(&fixture.genesis.id).count, expected_count_u64);
        prop_assert_eq!(seed.verifier.chain().active_epoch, epochs_u64);
    }

    #[test]
    fn prop_seed_gossip_publishes_prune_tombstone_while_apply_leaves_it_untouched(
        seed_base in 121u8..=160,
        reason_idx in 0usize..=3,
    ) {
        let reasons = ["compact-a", "compact-b", "gc-window", "operator-prune"];
        let reason = reasons.get(reason_idx).copied().unwrap_or("compact");

        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let source = GraphJournalStore::open(dir.path().join("source.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let target = GraphJournalStore::open(dir.path().join("target.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let fixture = build_multi_epoch_fixture(&[&source, &target], seed_base, 1, "prune")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let src_maint = GraphJournalMaintenanceStore::new(&source);
        let dst_maint = GraphJournalMaintenanceStore::new(&target);

        let h01 = fixture
            .handovers
            .first()
            .ok_or_else(|| TestCaseError::fail("missing handover".to_owned()))?;
        src_maint
            .apply_witness_handover(h01)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let cp4 = fixture
            .checkpoints
            .first()
            .ok_or_else(|| TestCaseError::fail("missing checkpoint".to_owned()))?;
        let p0 = fixture
            .policies
            .first()
            .ok_or_else(|| TestCaseError::fail("missing epoch 0 policy".to_owned()))?;
        let (w0a, w0b) = fixture
            .witness_pairs
            .first()
            .ok_or_else(|| TestCaseError::fail("missing epoch 0 witnesses".to_owned()))?;

        let tomb_payload = PrefixPrunePayload::from_checkpoint(cp4, 0, p0, None, None, reason)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let tombstone = PrefixPruneTombstone::sign(tomb_payload, 0, p0, &[w0a, w0b])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        src_maint
            .prune_prefix_before_checkpoint(&tombstone, 1_000)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut log = GossipLog::new(GossipLimits::default());
        let seed = src_maint
            .seed_gossip(&fixture.genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seed.published, 2);
        prop_assert_eq!(seed.skipped, 0);
        prop_assert_eq!(log.summary(&fixture.genesis.id).count, 2);

        let kinds: Vec<GossipKind> = log
            .kinds(&fixture.genesis.id)
            .into_iter()
            .map(|(_, kind)| kind)
            .collect();
        prop_assert!(kinds.contains(&GossipKind::Handover));
        prop_assert!(kinds.contains(&GossipKind::Prune));

        // apply_gossiped_handovers applies only the handover and leaves the tombstone untouched.
        let report = dst_maint.apply_gossiped_handovers(&fixture.genesis.id, &log);
        prop_assert_eq!(report.applied, 1);
        prop_assert_eq!(report.already, 0);
        prop_assert!(report.failed.is_empty());

        let dst_tombstone = dst_maint
            .get_prune_tombstone(&fixture.genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(dst_tombstone.is_none());
    }

    #[test]
    fn prop_journal_isolation_and_unknown_genesis_error_handling(
        seed_a in 161u8..=190,
        seed_b in 191u8..=220,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store_a = GraphJournalStore::open(dir.path().join("a.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let store_b = GraphJournalStore::open(dir.path().join("b.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let fix_a = build_multi_epoch_fixture(&[&store_a], seed_a, 1, "iso-a")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let fix_b = build_multi_epoch_fixture(&[&store_b], seed_b, 1, "iso-b")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let maint_a = GraphJournalMaintenanceStore::new(&store_a);
        let maint_b = GraphJournalMaintenanceStore::new(&store_b);
        for handover in &fix_a.handovers {
            maint_a
                .apply_witness_handover(handover)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let mut log = GossipLog::new(GossipLimits::default());
        let seed = maint_a
            .seed_gossip(&fix_a.genesis.id, &mut log)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(seed.published, 1);

        // Seeding an unknown journal fails with GenesisNotFound.
        let unknown_res = maint_b.seed_gossip(&fix_a.genesis.id, &mut log);
        prop_assert!(matches!(
            unknown_res,
            Err(JournalMaintenanceError::GenesisNotFound(id)) if id == fix_a.genesis.id
        ));

        // Applying handovers for journal A against store B (which lacks genesis A) records failure.
        let fail_report = maint_b.apply_gossiped_handovers(&fix_a.genesis.id, &log);
        prop_assert_eq!(fail_report.applied, 0);
        prop_assert_eq!(fail_report.already, 0);
        prop_assert_eq!(fail_report.failed.len(), 1);

        // Journal B has no records in log, so applying for B is a clean no-op.
        let empty_report = maint_b.apply_gossiped_handovers(&fix_b.genesis.id, &log);
        prop_assert_eq!(empty_report, GossipApplyReport::default());
    }

    #[test]
    fn prop_conflicting_same_epoch_handovers_record_failure_without_corrupting_store(
        seed_base in 221u8..=245,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let target = GraphJournalStore::open(dir.path().join("target.redb"))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let writer = key_from_seed(seed_base);
        let w0a = key_from_seed(seed_base.wrapping_add(1));
        let w0b = key_from_seed(seed_base.wrapping_add(2));
        let w1a = key_from_seed(seed_base.wrapping_add(3));
        let w1b = key_from_seed(seed_base.wrapping_add(4));
        let w2a = key_from_seed(seed_base.wrapping_add(5));
        let w2b = key_from_seed(seed_base.wrapping_add(6));

        let p0 = policy_of(4, 2, &[&w0a, &w0b]);
        let p1_a = policy_of(4, 2, &[&w1a, &w1b]);
        let p1_b = policy_of(4, 2, &[&w2a, &w2b]);

        let genesis = make_genesis(&writer, p0.clone(), "conflict")
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        target
            .put_genesis(&genesis)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let (entries, accs) = build_chain_with_skips(&target, &genesis, &writer, 8)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let anchor_entry = entries
            .get(3)
            .ok_or_else(|| TestCaseError::fail("missing anchor".to_owned()))?;
        let anchor_acc = *accs
            .get(3)
            .ok_or_else(|| TestCaseError::fail("missing acc".to_owned()))?;
        let cp4 = make_checkpoint(&genesis, &writer, anchor_entry, anchor_acc, None, &[&w0a, &w0b])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        target
            .ingest_checkpoint(&cp4)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let h01_a = make_handover(
            &genesis,
            0,
            None,
            anchor_entry,
            anchor_acc,
            Some(cp4.id),
            &p0,
            &[&w0a, &w0b],
            p1_a,
            &[&w1a, &w1b],
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let h01_b = make_handover(
            &genesis,
            0,
            None,
            anchor_entry,
            anchor_acc,
            Some(cp4.id),
            &p0,
            &[&w0a, &w0b],
            p1_b,
            &[&w2a, &w2b],
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let mut log = GossipLog::new(GossipLimits::default());
        log.publish(&GossipRecord::Handover(Box::new(h01_a)))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        log.publish(&GossipRecord::Handover(Box::new(h01_b)))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let dst_maint = GraphJournalMaintenanceStore::new(&target);
        let report = dst_maint.apply_gossiped_handovers(&genesis.id, &log);
        prop_assert_eq!(report.applied, 1);
        prop_assert_eq!(report.already, 0);
        prop_assert_eq!(report.failed.len(), 1);

        let persisted = dst_maint
            .list_handovers(&genesis.id)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(persisted.len(), 1);
    }
}
