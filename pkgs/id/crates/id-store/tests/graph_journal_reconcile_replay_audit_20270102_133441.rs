//! Property-based audit tests for `id_store::graph_journal_maintenance::reconcile_replay`.
//!
//! Audited slice: `pkgs/id/crates/id-store/src/graph_journal_maintenance/reconcile_replay.rs`
//! Run timestamp (UTC): `2027-01-02T13:34:41Z`
//! Run timestamp (America/Chicago): `2027-01-02T07:34:41-06:00`
//! Producer: `Gemini` (generic runtime model identifier)
//!
//! Verifies ACID fork inspection, idempotent signed fork reconciliation,
//! equivocation conflict rejection, durable writer-key fencing across reopen,
//! local high-water rollback protection, `CausalDag` exclusive-cone archival,
//! strict `+1` replacement writer-set epoch enforcement, and unforked
//! fail-closed inspection.
//!
//! Refs #4405.

use std::collections::{BTreeSet, HashSet};

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::journal::{
    CheckpointTrustPolicy, JournalCheckpointPolicy, JournalEntry, JournalError, JournalGenesis,
    JournalHighWater, JournalMode, JournalPayload, JournalScope, JournalStatus, OpenedJournalEntry,
    OpenedJournalGenesis, WriterSetSpec, advance_chain_acc, genesis_chain_acc,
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
use proptest::prelude::*;
use tempfile::tempdir;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(43).wrapping_add(17);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x6B;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(
    mode: JournalMode,
    writers_list: &[&SigningKey],
    tag: &str,
) -> Result<OpenedJournalGenesis, TestCaseError> {
    let Some(first_writer) = writers_list.first().copied() else {
        return Err(TestCaseError::fail("writers_list must be non-empty"));
    };
    let writers: BTreeSet<[u8; 32]> = writers_list
        .iter()
        .map(|k| k.verifying_key().to_bytes())
        .collect();
    JournalGenesis {
        scope: JournalScope::WorldRun {
            world_id: format!("world-audit-{tag}"),
            run_id: format!("run-audit-{tag}"),
        },
        mode,
        app_module_hash: ContentId::new(HashProfile::RawBlake3_256, [0x37; 32]),
        initial_writer_set: WriterSetSpec { epoch: 0, writers },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 16,
            quorum_m: 0,
            witness_keys: BTreeSet::new(),
        },
    }
    .sign(
        LogicalGraphId::new([0x14; 32]),
        "audit/reconcile-replay/genesis",
        "owner",
        first_writer,
    )
    .map_err(|err| TestCaseError::fail(format!("genesis sign failed: {err}")))
}

fn sign_inline_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    epoch: u64,
    label: &str,
) -> Result<OpenedJournalEntry, TestCaseError> {
    let encoded = encode_canonical(&Value::Text(label.to_owned()))
        .map_err(|err| TestCaseError::fail(format!("cbor encode failed: {err}")))?;
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev: None,
        writer_set_epoch: epoch,
        payload: JournalPayload::InlineCbor(encoded),
    }
    .sign(
        LogicalGraphId::new([0x25; 32]),
        "audit/reconcile-replay/entry",
        "writer",
        writer,
    )
    .map_err(|err| TestCaseError::fail(format!("entry sign failed: {err}")))
}

fn sign_resolution(
    genesis: &OpenedJournalGenesis,
    insp: &StoreForkInspection,
    branch: ForkBranchSelector,
    nonce: u8,
    fenced: &SigningKey,
    replacement: Option<(&SigningKey, u64)>,
    ops: &[&SigningKey],
) -> Result<(JournalForkResolution, ForkResolutionPolicy), TestCaseError> {
    let surv = insp.report.branch(branch);
    let acc = surv
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |a, e| {
            advance_chain_acc(&a, &e.entry_id)
        });
    let op_keys: BTreeSet<[u8; 32]> = ops.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let quorum = u16::try_from(ops.len())
        .map_err(|err| TestCaseError::fail(format!("quorum conversion failed: {err}")))?;
    let policy = ForkResolutionPolicy::operator_quorum(quorum, op_keys)
        .map_err(|err| TestCaseError::fail(format!("policy build failed: {err}")))?;
    let archived_receipt = build_archived_branch_receipt(&insp.report, branch, None)
        .map_err(|err| TestCaseError::fail(format!("archived receipt failed: {err}")))?;
    let scope_digest = journal_scope_digest(&genesis.genesis.scope)
        .map_err(|err| TestCaseError::fail(format!("scope digest failed: {err}")))?;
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
            archived_branch_receipt: archived_receipt,
            writer_fence: WriterKeyFence {
                journal_id: genesis.id,
                scope_digest,
                fenced_writer_key: fenced.verifying_key().to_bytes(),
                fenced_after_seq: surv.head_seq,
            },
            replacement_writer_set: replacement.map(|(w, epoch)| WriterSetSpec {
                epoch,
                writers: BTreeSet::from([w.verifying_key().to_bytes()]),
            }),
            reintegration_plan: None,
            reason: "audit proptest reconcile".to_owned(),
        },
        ops,
        &policy,
    )
    .map_err(|err| TestCaseError::fail(format!("resolution sign failed: {err}")))?;
    Ok((resolution, policy))
}

fn open_temp_store(
    name: &str,
) -> Result<(tempfile::TempDir, std::path::PathBuf, GraphJournalStore), TestCaseError> {
    let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
    let db_path = dir.path().join(name);
    let store = GraphJournalStore::open(&db_path)
        .map_err(|err| TestCaseError::fail(format!("store open failed: {err}")))?;
    Ok((dir, db_path, store))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn strict_chain_reconcile_preserves_winner_archives_loser_and_fences_equivocator(
        prefix_len in 0usize..=3,
        tail_a_len in 1usize..=3,
        tail_b_len in 1usize..=3,
        select_branch_b in any::<bool>(),
        seed_base in 1u8..=200u8,
        nonce in any::<u8>(),
    ) {
        let (_dir, db_path, store) = open_temp_store("strict_reconcile.redb")?;
        let w1 = key_from_seed(seed_base);
        let w2 = key_from_seed(seed_base.wrapping_add(1));
        let op = key_from_seed(seed_base.wrapping_add(2));

        let genesis = make_genesis(JournalMode::StrictChain, &[&w1], "strict-prop")?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let mut prefix_entries = Vec::with_capacity(prefix_len);
        let mut prev_id = genesis.id;
        for idx in 0..prefix_len {
            let seq = u64::try_from(idx.saturating_add(1))
                .map_err(|err| TestCaseError::fail(format!("seq conv failed: {err}")))?;
            let entry = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                prev_id,
                0,
                &format!("prefix-{seed_base}-{seq}"),
            )?;
            prev_id = entry.id;
            prefix_entries.push(entry);
        }

        let fork_seq = u64::try_from(prefix_len.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("fork_seq conv failed: {err}")))?;
        let cand_one = sign_inline_entry(
            &genesis,
            &w1,
            fork_seq,
            prev_id,
            0,
            &format!("fork-alpha-{seed_base}-{nonce}"),
        )?;
        let cand_two = sign_inline_entry(
            &genesis,
            &w1,
            fork_seq,
            prev_id,
            0,
            &format!("fork-beta-{seed_base}-{nonce}"),
        )?;
        let (root_a, root_b) = if cand_one.id.content_id().digest()
            <= cand_two.id.content_id().digest()
        {
            (cand_one, cand_two)
        } else {
            (cand_two, cand_one)
        };

        let mut branch_a = vec![root_a];
        for step in 1..tail_a_len {
            let Some(last) = branch_a.last() else {
                return Err(TestCaseError::fail("branch_a empty"));
            };
            let seq = fork_seq.saturating_add(
                u64::try_from(step)
                    .map_err(|err| TestCaseError::fail(format!("step conv failed: {err}")))?,
            );
            let next = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                last.id,
                0,
                &format!("tail-a-{seed_base}-{seq}"),
            )?;
            branch_a.push(next);
        }

        let mut branch_b = vec![root_b];
        for step in 1..tail_b_len {
            let Some(last) = branch_b.last() else {
                return Err(TestCaseError::fail("branch_b empty"));
            };
            let seq = fork_seq.saturating_add(
                u64::try_from(step)
                    .map_err(|err| TestCaseError::fail(format!("step conv failed: {err}")))?,
            );
            let next = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                last.id,
                0,
                &format!("tail-b-{seed_base}-{seq}"),
            )?;
            branch_b.push(next);
        }

        let mut all_entries = Vec::with_capacity(
            prefix_entries
                .len()
                .saturating_add(branch_a.len())
                .saturating_add(branch_b.len()),
        );
        all_entries.extend(prefix_entries.iter().cloned());
        all_entries.extend(branch_a.iter().cloned());
        all_entries.extend(branch_b.iter().cloned());
        store
            .ingest_entries_batch(&all_entries)
            .map_err(|err| TestCaseError::fail(format!("ingest batch failed: {err}")))?;

        let insp = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork failed: {err}")))?;
        let prefix_len_u64 = u64::try_from(prefix_len)
            .map_err(|err| TestCaseError::fail(format!("prefix_len conv failed: {err}")))?;
        prop_assert_eq!(insp.report.common_ancestor_seq, prefix_len_u64);
        prop_assert!(insp.branch_a_compatible_with_hw);
        prop_assert!(insp.branch_b_compatible_with_hw);
        let fences_empty = store
            .maintenance()
            .list_writer_fences(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("list_writer_fences failed: {err}")))?
            .is_empty();
        prop_assert!(fences_empty);

        let chosen_branch = if select_branch_b {
            ForkBranchSelector::BranchB
        } else {
            ForkBranchSelector::BranchA
        };
        let other_branch = if select_branch_b {
            ForkBranchSelector::BranchA
        } else {
            ForkBranchSelector::BranchB
        };
        let (winning_branch, losing_branch) = if select_branch_b {
            (&branch_b, &branch_a)
        } else {
            (&branch_a, &branch_b)
        };

        let (res, pol) = sign_resolution(
            &genesis,
            &insp,
            chosen_branch,
            nonce,
            &w1,
            Some((&w2, 1)),
            &[&op],
        )?;
        let first = store
            .maintenance()
            .reconcile_fork(&res, &pol, &[])
            .map_err(|err| TestCaseError::fail(format!("reconcile_fork failed: {err}")))?;
        let ReconcileOutcome::Reconciled(receipt) = first else {
            return Err(TestCaseError::fail("expected ReconcileOutcome::Reconciled"));
        };
        prop_assert_eq!(receipt.archived_entry_ids.len(), losing_branch.len());
        prop_assert_eq!(receipt.successor_epoch, 1);

        let second = store
            .maintenance()
            .reconcile_fork(&res, &pol, &[])
            .map_err(|err| TestCaseError::fail(format!("idempotent reconcile failed: {err}")))?;
        prop_assert_eq!(second, ReconcileOutcome::AlreadyReconciled(receipt));

        let (conflict_res, conflict_pol) = sign_resolution(
            &genesis,
            &insp,
            other_branch,
            nonce.wrapping_add(1),
            &w1,
            Some((&w2, 1)),
            &[&op],
        )?;
        let conflict_err = store
            .maintenance()
            .reconcile_fork(&conflict_res, &conflict_pol, &[]);
        prop_assert!(matches!(conflict_err, Err(JournalMaintenanceError::Conflict(_))));

        drop(store);
        let reopened = GraphJournalStore::open(&db_path)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        let writer_fenced = reopened
            .maintenance()
            .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
            .map_err(|err| TestCaseError::fail(format!("is_writer_fenced failed: {err}")))?;
        prop_assert!(writer_fenced);

        let archived = reopened
            .maintenance()
            .list_archived_fork_entries(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("list_archived failed: {err}")))?;
        let archived_ids: HashSet<EnvelopeId> = archived.iter().map(|a| a.entry_id).collect();
        let expected_lost_ids: HashSet<EnvelopeId> = losing_branch.iter().map(|e| e.id).collect();
        prop_assert_eq!(archived_ids, expected_lost_ids);

        let mut expected_acc = genesis_chain_acc(&genesis.id);
        for e in prefix_entries.iter().chain(winning_branch.iter()) {
            expected_acc = advance_chain_acc(&expected_acc, &e.id);
        }
        let expected_head_seq = u64::try_from(prefix_entries.len().saturating_add(winning_branch.len()))
            .map_err(|err| TestCaseError::fail(format!("head_seq conv failed: {err}")))?;

        let replay = reopened
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("verify_integrity failed: {err}")))?;
        prop_assert_eq!(
            replay.applied_entries.len(),
            prefix_entries.len().saturating_add(winning_branch.len())
        );
        let replay_clean = matches!(
            replay.status,
            JournalStatus::Clean { head_seq, chain_acc_hash, .. }
                if head_seq == expected_head_seq && chain_acc_hash == expected_acc
        );
        prop_assert!(replay_clean);

        let Some(winning_head) = winning_branch.last() else {
            return Err(TestCaseError::fail("winning_branch empty"));
        };
        let next_seq = expected_head_seq.saturating_add(1);
        let fenced_attempt = sign_inline_entry(
            &genesis,
            &w1,
            next_seq,
            winning_head.id,
            0,
            "fenced-writer-post-reconcile",
        )?;
        let fenced_res = reopened.ingest_entry(&fenced_attempt);
        let fenced_refused = matches!(
            fenced_res,
            Err(GraphJournalStoreError::WriterKeyFenced { .. })
        );
        prop_assert!(fenced_refused);

        let successor_entry = sign_inline_entry(
            &genesis,
            &w2,
            next_seq,
            winning_head.id,
            1,
            "successor-writer-post-reconcile",
        )?;
        reopened
            .ingest_entry(&successor_entry)
            .map_err(|err| TestCaseError::fail(format!("successor ingest failed: {err}")))?;
        let post_replay = reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("post open_journal failed: {err}")))?;
        let post_replay_clean = matches!(
            post_replay.status,
            JournalStatus::Clean { head_seq, .. } if head_seq == next_seq
        );
        prop_assert!(post_replay_clean);
    }

    #[test]
    fn strict_chain_high_water_pin_blocks_rollback_reconciliation(
        prefix_len in 0usize..=2,
        pin_branch_b in any::<bool>(),
        seed_base in 1u8..=200u8,
    ) {
        let (_dir, _db_path, store) = open_temp_store("strict_hw_rollback.redb")?;
        let w1 = key_from_seed(seed_base);
        let w2 = key_from_seed(seed_base.wrapping_add(1));
        let op = key_from_seed(seed_base.wrapping_add(2));

        let genesis = make_genesis(JournalMode::StrictChain, &[&w1], "hw-rollback")?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let mut prev_id = genesis.id;
        let mut prefix_acc = genesis_chain_acc(&genesis.id);
        for idx in 0..prefix_len {
            let seq = u64::try_from(idx.saturating_add(1))
                .map_err(|err| TestCaseError::fail(format!("seq conv failed: {err}")))?;
            let entry = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                prev_id,
                0,
                &format!("hw-prefix-{seed_base}-{seq}"),
            )?;
            prefix_acc = advance_chain_acc(&prefix_acc, &entry.id);
            prev_id = entry.id;
            store
                .ingest_entry(&entry)
                .map_err(|err| TestCaseError::fail(format!("ingest prefix failed: {err}")))?;
        }

        let fork_seq = u64::try_from(prefix_len.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("fork_seq conv failed: {err}")))?;
        let cand_one = sign_inline_entry(
            &genesis,
            &w1,
            fork_seq,
            prev_id,
            0,
            &format!("hw-fork-a-{seed_base}"),
        )?;
        let cand_two = sign_inline_entry(
            &genesis,
            &w1,
            fork_seq,
            prev_id,
            0,
            &format!("hw-fork-b-{seed_base}"),
        )?;
        let (entry_a, entry_b) = if cand_one.id.content_id().digest()
            <= cand_two.id.content_id().digest()
        {
            (cand_one, cand_two)
        } else {
            (cand_two, cand_one)
        };
        store
            .ingest_entries_batch(&[entry_a.clone(), entry_b.clone()])
            .map_err(|err| TestCaseError::fail(format!("ingest fork failed: {err}")))?;

        let pinned_entry = if pin_branch_b { &entry_b } else { &entry_a };
        let pinned_acc = advance_chain_acc(&prefix_acc, &pinned_entry.id);
        store
            .pin_high_water(
                &genesis.id,
                JournalHighWater {
                    seq: fork_seq,
                    entry_id: pinned_entry.id,
                    chain_acc_hash: pinned_acc,
                },
            )
            .map_err(|err| TestCaseError::fail(format!("pin_high_water failed: {err}")))?;

        let insp = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork failed: {err}")))?;
        prop_assert_eq!(insp.branch_a_compatible_with_hw, !pin_branch_b);
        prop_assert_eq!(insp.branch_b_compatible_with_hw, pin_branch_b);

        let incompatible_branch = if pin_branch_b {
            ForkBranchSelector::BranchA
        } else {
            ForkBranchSelector::BranchB
        };
        let (res, pol) = sign_resolution(
            &genesis,
            &insp,
            incompatible_branch,
            0x44,
            &w1,
            Some((&w2, 1)),
            &[&op],
        )?;
        let err = store.maintenance().reconcile_fork(&res, &pol, &[]);
        let rollback_refused = matches!(
            err,
            Err(JournalMaintenanceError::Journal(
                JournalError::RollbackDetected { .. }
            ))
        );
        prop_assert!(rollback_refused);
        let resolutions_empty = store
            .maintenance()
            .list_fork_resolutions(&genesis.id)
            .map_err(|e| TestCaseError::fail(format!("list_fork_resolutions failed: {e}")))?
            .is_empty();
        prop_assert!(resolutions_empty);
        let fences_empty = store
            .maintenance()
            .list_writer_fences(&genesis.id)
            .map_err(|e| TestCaseError::fail(format!("list_writer_fences failed: {e}")))?
            .is_empty();
        prop_assert!(fences_empty);
    }

    #[test]
    fn causal_dag_fork_reconcile_archives_exclusive_cone_and_unfreezes(
        cone_a_extra in 0usize..=2,
        cone_b_extra in 0usize..=2,
        select_branch_b in any::<bool>(),
        seed_base in 1u8..=200u8,
    ) {
        let (_dir, _db_path, store) = open_temp_store("causal_dag_reconcile.redb")?;
        let w1 = key_from_seed(seed_base);
        let w2 = key_from_seed(seed_base.wrapping_add(1));
        let op = key_from_seed(seed_base.wrapping_add(2));

        let genesis = make_genesis(JournalMode::CausalDag, &[&w1], "causal-dag-prop")?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let cand_one = sign_inline_entry(
            &genesis,
            &w1,
            1,
            genesis.id,
            0,
            &format!("dag-root-a-{seed_base}"),
        )?;
        let cand_two = sign_inline_entry(
            &genesis,
            &w1,
            1,
            genesis.id,
            0,
            &format!("dag-root-b-{seed_base}"),
        )?;
        let (root_a, root_b) = if cand_one.id.content_id().digest()
            <= cand_two.id.content_id().digest()
        {
            (cand_one, cand_two)
        } else {
            (cand_two, cand_one)
        };

        let mut cone_a = vec![root_a];
        for step in 0..cone_a_extra {
            let Some(last) = cone_a.last() else {
                return Err(TestCaseError::fail("cone_a empty"));
            };
            let seq = u64::try_from(step.saturating_add(2))
                .map_err(|err| TestCaseError::fail(format!("seq conv failed: {err}")))?;
            let next = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                last.id,
                0,
                &format!("dag-a-ext-{seed_base}-{seq}"),
            )?;
            cone_a.push(next);
        }

        let mut cone_b = vec![root_b];
        for step in 0..cone_b_extra {
            let Some(last) = cone_b.last() else {
                return Err(TestCaseError::fail("cone_b empty"));
            };
            // Use distinct seq numbers from cone_a so only seq=1 equivocates.
            let seq = u64::try_from(step.saturating_add(10))
                .map_err(|err| TestCaseError::fail(format!("seq conv failed: {err}")))?;
            let next = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                last.id,
                0,
                &format!("dag-b-ext-{seed_base}-{seq}"),
            )?;
            cone_b.push(next);
        }

        let mut batch = Vec::with_capacity(cone_a.len().saturating_add(cone_b.len()));
        batch.extend(cone_a.iter().cloned());
        batch.extend(cone_b.iter().cloned());
        store
            .ingest_entries_batch(&batch)
            .map_err(|err| TestCaseError::fail(format!("dag ingest failed: {err}")))?;

        let insp = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("dag inspect_fork failed: {err}")))?;
        let chosen = if select_branch_b {
            ForkBranchSelector::BranchB
        } else {
            ForkBranchSelector::BranchA
        };
        let (winning_cone, losing_cone) = if select_branch_b {
            (&cone_b, &cone_a)
        } else {
            (&cone_a, &cone_b)
        };

        let (res, pol) = sign_resolution(
            &genesis,
            &insp,
            chosen,
            0x71,
            &w1,
            Some((&w2, 1)),
            &[&op],
        )?;
        let out = store
            .maintenance()
            .reconcile_fork(&res, &pol, &[])
            .map_err(|err| TestCaseError::fail(format!("dag reconcile_fork failed: {err}")))?;
        let ReconcileOutcome::Reconciled(receipt) = out else {
            return Err(TestCaseError::fail("expected Reconciled outcome"));
        };
        prop_assert_eq!(receipt.archived_entry_ids.len(), losing_cone.len());

        let replay = store
            .verify_integrity(&genesis.id, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("dag verify_integrity failed: {err}")))?;
        prop_assert_eq!(replay.applied_entries.len(), winning_cone.len());
        let replay_clean = matches!(replay.status, JournalStatus::Clean { .. });
        prop_assert!(replay_clean);
    }

    #[test]
    fn replacement_writer_epoch_must_be_exact_plus_one(
        bad_epoch in prop_oneof![Just(0u64), 2u64..=100u64],
        seed_base in 1u8..=200u8,
    ) {
        let (_dir, _db_path, store) = open_temp_store("bad_epoch.redb")?;
        let w1 = key_from_seed(seed_base);
        let w2 = key_from_seed(seed_base.wrapping_add(1));
        let op = key_from_seed(seed_base.wrapping_add(2));

        let genesis = make_genesis(JournalMode::StrictChain, &[&w1], "bad-epoch")?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let a = sign_inline_entry(&genesis, &w1, 1, genesis.id, 0, &format!("ep-a-{seed_base}"))?;
        let b = sign_inline_entry(&genesis, &w1, 1, genesis.id, 0, &format!("ep-b-{seed_base}"))?;
        store
            .ingest_entries_batch(&[a, b])
            .map_err(|err| TestCaseError::fail(format!("ingest failed: {err}")))?;

        let insp = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork failed: {err}")))?;
        let (res, pol) = sign_resolution(
            &genesis,
            &insp,
            ForkBranchSelector::BranchA,
            0x82,
            &w1,
            Some((&w2, bad_epoch)),
            &[&op],
        )?;

        let err = store.maintenance().reconcile_fork(&res, &pol, &[]);
        prop_assert!(matches!(err, Err(JournalMaintenanceError::Reconcile(_))));
        let resolutions_empty = store
            .maintenance()
            .list_fork_resolutions(&genesis.id)
            .map_err(|e| TestCaseError::fail(format!("list_fork_resolutions failed: {e}")))?
            .is_empty();
        prop_assert!(resolutions_empty);
    }

    #[test]
    fn clean_unforked_journal_inspect_fork_fails_closed(
        entry_count in 0usize..=4,
        use_causal_dag in any::<bool>(),
        seed_base in 1u8..=200u8,
    ) {
        let (_dir, _db_path, store) = open_temp_store("unforked_inspect.redb")?;
        let w1 = key_from_seed(seed_base);
        let mode = if use_causal_dag {
            JournalMode::CausalDag
        } else {
            JournalMode::StrictChain
        };
        let genesis = make_genesis(mode, &[&w1], "unforked")?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let mut prev_id = genesis.id;
        for idx in 0..entry_count {
            let seq = u64::try_from(idx.saturating_add(1))
                .map_err(|err| TestCaseError::fail(format!("seq conv failed: {err}")))?;
            let entry = sign_inline_entry(
                &genesis,
                &w1,
                seq,
                prev_id,
                0,
                &format!("clean-{seed_base}-{seq}"),
            )?;
            prev_id = entry.id;
            store
                .ingest_entry(&entry)
                .map_err(|err| TestCaseError::fail(format!("ingest failed: {err}")))?;
        }

        let err = store.maintenance().inspect_fork(&genesis.id);
        prop_assert!(matches!(
            err,
            Err(JournalMaintenanceError::JournalNotForked(id)) if id == genesis.id
        ));
    }
}
