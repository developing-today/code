//! Property-based tests for `id_store::graph_journal_maintenance::reconcile_replay`.
//!
//! Audit producer batch: `id-store-audit-reconcile-replay-20261226-113145-v1`
//! Audited module: `pkgs/id/crates/id-store/src/graph_journal_maintenance/reconcile_replay.rs`
//! (IDEA-0656, IDEA-0655)
//! Issue references: Refs #4405

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(53).wrapping_add(7);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn make_genesis(
    writer: &SigningKey,
    witness: &SigningKey,
    tag: &str,
) -> Result<OpenedJournalGenesis, String> {
    let policy = JournalCheckpointPolicy {
        max_entries: 16,
        quorum_m: 1,
        witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
    };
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
    .sign(
        LogicalGraphId::new([1; 32]),
        "test/genesis",
        "owner",
        writer,
    )
    .map_err(|err| format!("genesis sign failed: {err}"))
}

fn make_entry(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    seq: u64,
    prev: EnvelopeId,
    epoch: u64,
    label: &str,
) -> Result<OpenedJournalEntry, String> {
    let cbor = encode_canonical(&Value::Text(label.to_owned()))
        .map_err(|err| format!("encode_canonical failed: {err}"))?;
    JournalEntry {
        journal_id: genesis.id,
        seq,
        prev: vec![prev],
        skip_prev: None,
        writer_set_epoch: epoch,
        payload: JournalPayload::InlineCbor(cbor),
    }
    .sign(LogicalGraphId::new([2; 32]), "test/entry", "writer", writer)
    .map_err(|err| format!("entry sign failed: {err}"))
}

fn build_linear_prefix(
    store: &GraphJournalStore,
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    len: usize,
) -> Result<(Vec<OpenedJournalEntry>, [u8; 32]), String> {
    let mut entries = Vec::with_capacity(len);
    let mut prev = genesis.id;
    let mut acc = genesis_chain_acc(&genesis.id);
    for idx in 0..len {
        let seq =
            u64::try_from(idx.saturating_add(1)).map_err(|err| format!("seq overflow: {err}"))?;
        let entry = make_entry(genesis, writer, seq, prev, 0, &format!("prefix-{seq}"))?;
        acc = advance_chain_acc(&acc, &entry.id);
        prev = entry.id;
        entries.push(entry);
    }
    store
        .ingest_entries_batch(&entries)
        .map_err(|err| format!("ingest prefix failed: {err}"))?;
    Ok((entries, acc))
}

fn build_branch(
    genesis: &OpenedJournalGenesis,
    writer: &SigningKey,
    start_seq: u64,
    parent: EnvelopeId,
    len: usize,
    tag: &str,
) -> Result<Vec<OpenedJournalEntry>, String> {
    let mut entries = Vec::with_capacity(len);
    let mut prev = parent;
    for offset in 0..len {
        let off_u64 = u64::try_from(offset).map_err(|err| format!("offset overflow: {err}"))?;
        let seq = start_seq.saturating_add(off_u64);
        let entry = make_entry(genesis, writer, seq, prev, 0, &format!("{tag}-{seq}"))?;
        prev = entry.id;
        entries.push(entry);
    }
    Ok(entries)
}

fn sign_resolution(
    genesis: &OpenedJournalGenesis,
    insp: &StoreForkInspection,
    branch: ForkBranchSelector,
    nonce: u8,
    fenced: &SigningKey,
    replacement: Option<(&SigningKey, u64)>,
    ops: &[&SigningKey],
) -> Result<(JournalForkResolution, ForkResolutionPolicy), String> {
    let surv = insp.report.branch(branch);
    let acc = surv
        .entries
        .iter()
        .fold(insp.common_ancestor_chain_acc, |a, e| {
            advance_chain_acc(&a, &e.entry_id)
        });
    let op_keys: BTreeSet<[u8; 32]> = ops.iter().map(|k| k.verifying_key().to_bytes()).collect();
    let quorum = u16::try_from(ops.len()).map_err(|err| format!("quorum overflow: {err}"))?;
    let policy = ForkResolutionPolicy::operator_quorum(quorum, op_keys)
        .map_err(|err| format!("policy failed: {err}"))?;
    let archived_receipt = build_archived_branch_receipt(&insp.report, branch, None)
        .map_err(|err| format!("archived receipt failed: {err}"))?;
    let scope_digest = journal_scope_digest(&genesis.genesis.scope)
        .map_err(|err| format!("scope digest failed: {err}"))?;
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
            reason: "proptest reconcile".to_owned(),
        },
        ops,
        &policy,
    )
    .map_err(|err| format!("JournalForkResolution::sign failed: {err}"))?;
    Ok((res, policy))
}

fn arb_selector() -> impl Strategy<Value = ForkBranchSelector> {
    prop_oneof![
        Just(ForkBranchSelector::BranchA),
        Just(ForkBranchSelector::BranchB),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    /// `inspect_fork` is read-only, deterministic across repeated calls, and
    /// reports the exact common ancestor sequence, chain accumulator, fork
    /// sequence, and competing branch entry counts.
    #[test]
    fn prop_inspect_fork_reports_exact_ancestor_and_branch_counts(
        prefix_len in 1usize..=4,
        left_len in 1usize..=3,
        right_len in 1usize..=3,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let w1 = key_from_seed(1);
        let wit = key_from_seed(2);
        let genesis = make_genesis(&w1, &wit, "inspect").map_err(TestCaseError::fail)?;
        let store = GraphJournalStore::open(dir.path().join("journal.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;

        let (prefix, prefix_acc) =
            build_linear_prefix(&store, &genesis, &w1, prefix_len).map_err(TestCaseError::fail)?;
        let ancestor = prefix
            .last()
            .ok_or_else(|| TestCaseError::fail("expected non-empty prefix"))?;
        let fork_seq = ancestor.entry.seq.saturating_add(1);

        let left = build_branch(&genesis, &w1, fork_seq, ancestor.id, left_len, "left")
            .map_err(TestCaseError::fail)?;
        let right = build_branch(&genesis, &w1, fork_seq, ancestor.id, right_len, "right")
            .map_err(TestCaseError::fail)?;
        let mut all_fork = left;
        all_fork.extend(right);
        store
            .ingest_entries_batch(&all_fork)
            .map_err(|err| TestCaseError::fail(format!("ingest fork failed: {err}")))?;

        let opened = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("open_journal failed: {err}")))?;
        prop_assert!(matches!(
            opened.status,
            JournalStatus::Forked { fork_seq: found, .. } if found == fork_seq
        ), "expected the asserted condition to hold");

        let insp1 = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork 1 failed: {err}")))?;
        let insp2 = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork 2 failed: {err}")))?;

        let prefix_len_u64 = u64::try_from(prefix_len)
            .map_err(|err| TestCaseError::fail(format!("prefix_len overflow: {err}")))?;
        prop_assert_eq!(insp1.report.common_ancestor_seq, prefix_len_u64);
        prop_assert_eq!(insp1.report.common_ancestor_id, ancestor.id);
        prop_assert_eq!(insp1.common_ancestor_chain_acc, prefix_acc);
        prop_assert_eq!(insp1.report.fork_proof.seq, fork_seq);
        prop_assert_eq!(insp1.report.fork_proof_digest, insp2.report.fork_proof_digest);

        let mut actual_counts = [
            insp1.report.branch_a.entry_count,
            insp1.report.branch_b.entry_count,
        ];
        let mut expected_counts = [
            u64::try_from(left_len).unwrap_or(0),
            u64::try_from(right_len).unwrap_or(0),
        ];
        actual_counts.sort();
        expected_counts.sort();
        prop_assert_eq!(actual_counts, expected_counts);
    }

    /// Reconciling a fork atomically fences the equivocating writer, archives
    /// all losing-branch entries, records an idempotent resolution receipt,
    /// and unfreezes the journal across store reopen.
    #[test]
    fn prop_reconcile_fork_fences_archives_and_persists_across_reopen(
        prefix_len in 1usize..=3,
        left_len in 1usize..=2,
        right_len in 1usize..=2,
        selector in arb_selector(),
        nonce in any::<u8>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let db_path = dir.path().join("journal.redb");
        let w1 = key_from_seed(1);
        let w2 = key_from_seed(4);
        let wit = key_from_seed(2);
        let op1 = key_from_seed(10);
        let op2 = key_from_seed(11);

        let genesis = make_genesis(&w1, &wit, "reconcile").map_err(TestCaseError::fail)?;
        let losing_count_expected: usize;
        let expected_head_seq: u64;
        let receipt_id;

        {
            let store = GraphJournalStore::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
            store
                .put_genesis(&genesis)
                .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;
            let (prefix, _) = build_linear_prefix(&store, &genesis, &w1, prefix_len)
                .map_err(TestCaseError::fail)?;
            let ancestor = prefix
                .last()
                .ok_or_else(|| TestCaseError::fail("expected non-empty prefix"))?;
            let fork_seq = ancestor.entry.seq.saturating_add(1);
            let mut fork_entries = build_branch(&genesis, &w1, fork_seq, ancestor.id, left_len, "a")
                .map_err(TestCaseError::fail)?;
            fork_entries.extend(
                build_branch(&genesis, &w1, fork_seq, ancestor.id, right_len, "b")
                    .map_err(TestCaseError::fail)?,
            );
            store
                .ingest_entries_batch(&fork_entries)
                .map_err(|err| TestCaseError::fail(format!("ingest fork failed: {err}")))?;

            let insp = store
                .maintenance()
                .inspect_fork(&genesis.id)
                .map_err(|err| TestCaseError::fail(format!("inspect_fork failed: {err}")))?;
            let losing_branch = match selector {
                ForkBranchSelector::BranchA => &insp.report.branch_b,
                ForkBranchSelector::BranchB => &insp.report.branch_a,
            };
            losing_count_expected = usize::try_from(losing_branch.entry_count)
                .map_err(|err| TestCaseError::fail(format!("losing count overflow: {err}")))?;
            expected_head_seq = insp.report.branch(selector).head_seq;

            let (res, policy) = sign_resolution(
                &genesis,
                &insp,
                selector,
                nonce,
                &w1,
                Some((&w2, 1)),
                &[&op1, &op2],
            )
            .map_err(TestCaseError::fail)?;

            let first = store
                .maintenance()
                .reconcile_fork(&res, &policy, &[])
                .map_err(|err| TestCaseError::fail(format!("reconcile_fork failed: {err}")))?;
            let receipt = match first {
                ReconcileOutcome::Reconciled(r) => r,
                ReconcileOutcome::AlreadyReconciled(_) => {
                    return Err(TestCaseError::fail("expected Reconciled on first call"));
                }
            };
            receipt_id = receipt.resolution_id;

            // Idempotent replay returns AlreadyReconciled with matching receipt.
            let replay = store
                .maintenance()
                .reconcile_fork(&res, &policy, &[])
                .map_err(|err| TestCaseError::fail(format!("reconcile replay failed: {err}")))?;
            prop_assert!(matches!(
                replay,
                ReconcileOutcome::AlreadyReconciled(ref r) if r.resolution_id == receipt_id
            ));
        }

        // Reopen and verify all durable maintenance state survived.
        let reopened = GraphJournalStore::open(&db_path)
            .map_err(|err| TestCaseError::fail(format!("reopen failed: {err}")))?;
        let maint = reopened.maintenance();
        prop_assert_eq!(
            maint
                .is_writer_fenced(&genesis.id, &w1.verifying_key().to_bytes())
                .map_err(|err| TestCaseError::fail(format!("is_writer_fenced failed: {err}")))?,
            true
        );
        prop_assert_eq!(
            maint
                .is_writer_fenced(&genesis.id, &w2.verifying_key().to_bytes())
                .map_err(|err| TestCaseError::fail(format!("is_writer_fenced w2 failed: {err}")))?,
            false
        );

        let fences = maint
            .list_writer_fences(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("list_writer_fences failed: {err}")))?;
        prop_assert_eq!(fences.len(), 1);

        let archived = maint
            .list_archived_fork_entries(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("list_archived failed: {err}")))?;
        prop_assert_eq!(archived.len(), losing_count_expected);

        let receipts = maint
            .list_fork_resolutions(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("list_resolutions failed: {err}")))?;
        prop_assert_eq!(receipts.len(), 1);
        prop_assert_eq!(
            receipts.first().map(|r| r.resolution_id),
            Some(receipt_id)
        );

        let replay_res = reopened
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("open_journal after reopen failed: {err}")))?;
        prop_assert!(matches!(replay_res.status, JournalStatus::Clean { head_seq, .. } if head_seq == expected_head_seq), "replay status is Clean at the expected head_seq");
    }

    /// After reconciliation with a replacement writer set, the successor writer
    /// advances the unfrozen journal cleanly while the fenced writer cannot
    /// advance the head.
    #[test]
    fn prop_successor_writer_advances_while_fenced_writer_is_blocked(
        prefix_len in 1usize..=2,
        selector in arb_selector(),
        extra_steps in 1usize..=3,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let w1 = key_from_seed(1);
        let w2 = key_from_seed(5);
        let wit = key_from_seed(2);
        let op1 = key_from_seed(10);

        let genesis = make_genesis(&w1, &wit, "successor").map_err(TestCaseError::fail)?;
        let store = GraphJournalStore::open(dir.path().join("journal.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;
        let (prefix, _) =
            build_linear_prefix(&store, &genesis, &w1, prefix_len).map_err(TestCaseError::fail)?;
        let ancestor = prefix
            .last()
            .ok_or_else(|| TestCaseError::fail("expected non-empty prefix"))?;
        let fork_seq = ancestor.entry.seq.saturating_add(1);
        let fork_a = make_entry(&genesis, &w1, fork_seq, ancestor.id, 0, "fork-a")
            .map_err(TestCaseError::fail)?;
        let fork_b = make_entry(&genesis, &w1, fork_seq, ancestor.id, 0, "fork-b")
            .map_err(TestCaseError::fail)?;
        store
            .ingest_entries_batch(&[fork_a, fork_b])
            .map_err(|err| TestCaseError::fail(format!("ingest fork failed: {err}")))?;

        let insp = store
            .maintenance()
            .inspect_fork(&genesis.id)
            .map_err(|err| TestCaseError::fail(format!("inspect_fork failed: {err}")))?;
        let surviving = insp.report.branch(selector);
        let (res, policy) = sign_resolution(
            &genesis,
            &insp,
            selector,
            7,
            &w1,
            Some((&w2, 1)),
            &[&op1],
        )
        .map_err(TestCaseError::fail)?;
        store
            .maintenance()
            .reconcile_fork(&res, &policy, &[])
            .map_err(|err| TestCaseError::fail(format!("reconcile_fork failed: {err}")))?;

        // Advance with successor writer w2 at epoch 1.
        let mut prev_id = surviving.head_entry_id;
        let mut head_seq = surviving.head_seq;
        for step in 0..extra_steps {
            head_seq = head_seq.saturating_add(1);
            let next = make_entry(
                &genesis,
                &w2,
                head_seq,
                prev_id,
                1,
                &format!("succ-{step}"),
            )
            .map_err(TestCaseError::fail)?;
            prev_id = next.id;
            store
                .ingest_entries_batch(&[next])
                .map_err(|err| TestCaseError::fail(format!("ingest successor failed: {err}")))?;
        }

        // Attempt to ingest a post-fence entry from w1; it must not advance the journal.
        let fenced_attempt = make_entry(
            &genesis,
            &w1,
            head_seq.saturating_add(1),
            prev_id,
            1,
            "fenced-rogue",
        )
        .map_err(TestCaseError::fail)?;
        let _ = store.ingest_entries_batch(&[fenced_attempt]);

        let opened = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("open_journal failed: {err}")))?;
        prop_assert!(matches!(opened.status, JournalStatus::Clean { head_seq: hs, .. } if hs == head_seq), "opened status is Clean at the expected head_seq");
    }

    /// An unforked linear `StrictChain` journal rejects `inspect_fork` with a
    /// typed error and replays every committed entry cleanly via `open_journal`.
    #[test]
    fn prop_unforked_journal_inspect_fork_fails_closed(
        prefix_len in 1usize..=6,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let w1 = key_from_seed(1);
        let wit = key_from_seed(2);
        let genesis = make_genesis(&w1, &wit, "linear").map_err(TestCaseError::fail)?;
        let store = GraphJournalStore::open(dir.path().join("journal.redb"))
            .map_err(|err| TestCaseError::fail(format!("open failed: {err}")))?;
        store
            .put_genesis(&genesis)
            .map_err(|err| TestCaseError::fail(format!("put_genesis failed: {err}")))?;
        let (_, _) =
            build_linear_prefix(&store, &genesis, &w1, prefix_len).map_err(TestCaseError::fail)?;

        let insp_res = store.maintenance().inspect_fork(&genesis.id);
        prop_assert!(matches!(insp_res, Err(JournalMaintenanceError::JournalNotForked(_))));

        let opened = store
            .open_journal(&genesis.id, None, CheckpointTrustPolicy::FullChainOnly)
            .map_err(|err| TestCaseError::fail(format!("open_journal failed: {err}")))?;
        prop_assert!(matches!(opened.status, JournalStatus::Clean { .. }), "opened status is Clean");
        let expected_head = u64::try_from(prefix_len)
            .map_err(|err| TestCaseError::fail(format!("prefix_len overflow: {err}")))?;
        prop_assert!(matches!(opened.status, JournalStatus::Clean { head_seq, .. } if head_seq == expected_head), "opened status is Clean at the expected head");
    }
}
