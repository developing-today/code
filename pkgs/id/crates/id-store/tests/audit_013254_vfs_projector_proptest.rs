//! Property-based tests for `id_store::vfs_projector` (run `013254`, Refs #18489, Refs #14179, Refs #22863).
//!
//! Covers `ReferenceSignal` canonical JSON and outbox keys, `ScopeState::fold_with_diff`
//! equivalence with `MaterializedRows`, replay idempotence, `acknowledge` draining,
//! `project` partial-batch rejection on `BehindCursor`, and chunked `run` + `seal_scope`
//! + `audit` traceability.

mod vfs_fixture;

use std::collections::BTreeMap;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::{EpochKey, Layout, Manifest};
use id_store::vfs_projector::{
    Fold, FoldRecord, MaterializedRows, MemoryStore, ProjectError, REFERENCE_FORMAT,
    ReferenceSignal, ScopeState, ScopeStore, SignalKind, audit, folded_records, publish, run,
    seal_scope,
};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

proptest! {
    #[test]
    fn reference_signal_canonical_json_and_outbox_key(
        gen_num in 0u64..1000u64,
        seq_num in 0u64..1000u64,
        is_snapshot in any::<bool>(),
        is_assert in any::<bool>(),
    ) {
        let epoch = if is_snapshot {
            EpochKey::snapshot(gen_num)
        } else {
            EpochKey::tombstone(gen_num, seq_num)
        };
        let kind = if is_assert {
            SignalKind::Assert
        } else {
            SignalKind::Release
        };
        let signal = ReferenceSignal {
            namespace: NAMESPACE.to_owned(),
            tenant_scope: TENANT.to_owned(),
            epoch,
            locator: "r2/atlas/corpus/blobs/geordi".to_owned(),
            content_id: "content/raw-blake3-256.0000".to_owned(),
            kind,
            cause: "cause-1".to_owned(),
        };
        prop_assert_eq!(
            signal.outbox_key(),
            (
                NAMESPACE,
                TENANT,
                epoch,
                "r2/atlas/corpus/blobs/geordi",
                "content/raw-blake3-256.0000"
            )
        );
        let json = signal.to_json();
        prop_assert_eq!(json["format"].as_str(), Some(REFERENCE_FORMAT));
        prop_assert_eq!(json["kind"].as_str(), Some(kind.token()));
        let canonical = signal.canonical();
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&canonical) else {
            return Err(TestCaseError::fail("canonical signal JSON failed to parse"));
        };
        prop_assert_eq!(parsed, json);
    }

    #[test]
    fn fold_with_diff_keeps_materialized_rows_equal_and_replays_are_idempotent(
        ops in prop::collection::vec((0usize..6usize, 0usize..3usize, 0u8..3u8), 1..8),
    ) {
        let dispatch = ProfileDispatch::default();
        let mut producer = Producer::new();
        let Ok(mut state) = ScopeState::new(NAMESPACE, TENANT) else {
            return Err(TestCaseError::fail("ScopeState::new failed"));
        };
        let mut view = MaterializedRows::new();

        // Always start with a snapshot so tombstones have a valid basis.
        let first_item = located(0, 0, 1_700_000_000_000, true);
        let mut records = vec![producer.snapshot(&[first_item])];

        for (idx, (slot, class, op_kind)) in ops.into_iter().enumerate() {
            let item = located(slot, class, 1_700_000_001_000 + idx as u64, idx % 2 == 0);
            let rec = match op_kind {
                0 => producer.snapshot(&[item]),
                1 => producer.tombstone(TombstoneKind::Stale, &item),
                _ => producer.tombstone(TombstoneKind::Delete, &item),
            };
            records.push(rec);
        }

        for rec in &records {
            let Ok((fold, changes)) = state.fold_with_diff(rec, &dispatch) else {
                return Err(TestCaseError::fail("fold_with_diff failed on valid stream"));
            };
            prop_assert!(matches!(fold, Fold::Applied { .. }), "expected Fold::Applied");
            prop_assert!(view.apply(&changes));
            prop_assert_eq!(view.rows(), state.rows());
            prop_assert_eq!(view.len(), state.rows().len());

            // Immediate replay must be AlreadyFolded with zero diff and zero new signals.
            let outbox_before = state.outbox().len();
            let Ok((replay_fold, replay_changes)) = state.fold_with_diff(rec, &dispatch) else {
                return Err(TestCaseError::fail("replay fold_with_diff failed"));
            };
            prop_assert_eq!(replay_fold, Fold::AlreadyFolded);
            prop_assert!(replay_changes.is_empty());
            prop_assert_eq!(state.outbox().len(), outbox_before);
        }

        // Acknowledge half the outbox, then verify idempotence.
        let initial_outbox = state.outbox().to_vec();
        let ack_count = initial_outbox.len() / 2;
        let to_ack = initial_outbox[..ack_count].to_vec();
        state.acknowledge(&to_ack);
        prop_assert_eq!(state.outbox().len(), initial_outbox.len() - ack_count);
        let after_first_ack = state.outbox().to_vec();
        state.acknowledge(&to_ack);
        prop_assert_eq!(state.outbox(), after_first_ack.as_slice());
    }

    #[test]
    fn project_stops_at_behind_cursor_and_preserves_prefix(
        slot_a in 0usize..5usize,
        slot_b in 0usize..5usize,
    ) {
        let dispatch = ProfileDispatch::default();
        let mut producer = Producer::new();
        let item_a = located(slot_a, 0, 1_700_000_001_000, true);
        let item_b = located(slot_b, 1, 1_700_000_002_000, true);

        let s0 = producer.snapshot(&[item_a.clone()]);
        let s1 = producer.snapshot(&[item_b.clone()]);
        // An unfolded tombstone at basis 0, seq 0 is behind cursor after s1 (gen 1).
        let stale_tomb = Producer::tombstone_at(0, 0, TombstoneKind::Stale, &item_a);
        let s2 = producer.snapshot(&[item_a, item_b]);

        let Ok(mut state) = ScopeState::new(NAMESPACE, TENANT) else {
            return Err(TestCaseError::fail("ScopeState::new failed"));
        };
        let outcome = state.project(&[s0.clone(), s1, stale_tomb, s2], &dispatch);
        prop_assert_eq!(outcome.folded, 2);
        prop_assert_eq!(outcome.skipped, 0);
        prop_assert!(matches!(
            outcome.rejected,
            Some(ref rej) if matches!(rej.error, ProjectError::BehindCursor { .. })
        ), "expected Some");
        prop_assert_eq!(state.epoch(), Some(EpochKey::snapshot(1)));

        // Re-projecting s0 alone is recognized as AlreadyFolded (skipped == 1).
        let replay = state.project(&[s0], &dispatch);
        prop_assert_eq!(replay.folded, 0);
        prop_assert_eq!(replay.skipped, 1);
        prop_assert!(replay.rejected.is_none());
    }

    #[test]
    fn run_chunk_equivalence_seal_and_traceability_audit(
        chunk in 1usize..=6usize,
        steps in prop::collection::vec((0usize..5usize, 0usize..3usize, any::<bool>()), 1..6),
    ) {
        let dispatch = ProfileDispatch::default();
        let mut producer = Producer::new();
        let mut records = vec![producer.snapshot(&[located(0, 0, 1_700_000_000_000, true)])];
        for (i, (slot, class, is_snap)) in steps.into_iter().enumerate() {
            let item = located(slot, class, 1_700_000_010_000 + i as u64, true);
            if is_snap {
                records.push(producer.snapshot(&[item]));
            } else {
                records.push(producer.tombstone(TombstoneKind::Delete, &item));
            }
        }

        // Reference single-record ScopeState fold.
        let Ok(mut direct) = ScopeState::new(NAMESPACE, TENANT) else {
            return Err(TestCaseError::fail("ScopeState::new failed"));
        };
        for rec in &records {
            let Ok(_) = direct.fold(rec, &dispatch) else {
                return Err(TestCaseError::fail("direct fold failed"));
            };
        }

        // Publish all records to bucket and run projector in chunks of `chunk`.
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let layout = Layout::new(NAMESPACE, TENANT);
        for rec in &records {
            let Ok(_) = publish(&mut bucket, &layout, rec) else {
                return Err(TestCaseError::fail("publish failed"));
            };
        }
        let mut store = MemoryStore::new();
        let Ok(run_out) = run(&mut store, NAMESPACE, TENANT, &records, chunk, &dispatch) else {
            return Err(TestCaseError::fail("vfs_projector::run failed"));
        };
        prop_assert_eq!(run_out.folded, records.len());
        prop_assert!(run_out.rejected.is_none());

        let Some(loaded) = store.load() else {
            return Err(TestCaseError::fail("MemoryStore::load returned None"));
        };
        prop_assert_eq!(loaded.rows(), direct.rows());
        prop_assert_eq!(loaded.cursor(), direct.cursor());
        prop_assert_eq!(loaded.outbox(), direct.outbox());

        // Seal scope and verify traceability audit finds zero problems.
        let Ok(Some(sealed)) = seal_scope(&mut store, &mut bucket, SIGNER, &key()) else {
            return Err(TestCaseError::fail("seal_scope failed or returned None"));
        };
        let Ok(manifest) = Manifest::read(&sealed.bytes) else {
            return Err(TestCaseError::fail("Manifest::read failed on sealed bytes"));
        };
        let chain_records = folded_records(&bucket, std::slice::from_ref(&manifest), &dispatch);
        let Some(post_seal) = store.load() else {
            return Err(TestCaseError::fail("post-seal MemoryStore::load returned None"));
        };
        let problems = audit(&post_seal.rows(), &chain_records);
        prop_assert!(problems.is_empty());
    }
}
