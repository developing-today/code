//! Property-based audit suite for `id_store::vfs_projector`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime only exposes generic name `Gemini`)
//! - UTC timestamp: 2026-12-25T22:56:32Z
//! - Local timestamp: 2026-12-25T16:56:32-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-25T22:56:32Z|2026-12-25T16:56:32-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/vfs_projector.rs` (Rank #01, `11b8d6b230d1`)
//!
//! Invariants covered:
//! 1. `ScopeState::fold_with_diff` + `MaterializedRows::apply` stay strictly
//!    equal to `ScopeState::rows()` across random snapshot/tombstone streams,
//!    return empty diffs on replay, and reject drifting inserts atomically.
//! 2. `ScopeState::from_parts` round-trips persisted projector components
//!    losslessly and preserves idempotent replay recognition.
//! 3. `ScopeState::acknowledge` removes exactly the delivered outbox keys,
//!    preserves relative ordering of remaining signals, and is idempotent.
//! 4. Unfolded records behind the scope cursor return
//!    `ProjectError::BehindCursor` without mutating `ScopeState`.
//! 5. `run()` retries `StoreError::Conflict` up to `MAX_RETRIES`, returns
//!    `RunError::Contended` beyond `MAX_RETRIES`, and propagates
//!    `StoreError::Unavailable` immediately.
//! 6. `seal_scope()` returns `SealError::Divergence` when different bytes
//!    occupy the manifest key and succeeds idempotently when identical bytes
//!    are already present.

mod vfs_fixture;

use std::collections::{BTreeMap, BTreeSet};

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::{ScopeCursor, TombstoneKind};
use id_store::vfs_projector::{
    Fold, FoldRecord, MAX_RETRIES, MaterializedRows, MemoryStore, ProjectError, ReferenceSignal,
    RowChange, RunError, ScopeState, ScopeStore, SealError, StoreError, run, seal_scope,
};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn dispatch() -> ProfileDispatch {
    ProfileDispatch::default()
}

struct FlakyStore {
    inner: MemoryStore,
    conflicts_remaining: usize,
    unavailable: bool,
}

impl FlakyStore {
    fn new(conflicts_remaining: usize, unavailable: bool) -> Self {
        Self {
            inner: MemoryStore::new(),
            conflicts_remaining,
            unavailable,
        }
    }
}

impl ScopeStore for FlakyStore {
    fn load(&self) -> Option<ScopeState> {
        self.inner.load()
    }

    fn commit(
        &mut self,
        expected: Option<&ScopeCursor>,
        next: &ScopeState,
    ) -> Result<(), StoreError> {
        if self.unavailable {
            return Err(StoreError::Unavailable);
        }
        if self.conflicts_remaining > 0 {
            self.conflicts_remaining -= 1;
            return Err(StoreError::Conflict);
        }
        self.inner.commit(expected, next)
    }
}

proptest! {
    #[test]
    fn fold_with_diff_and_materialized_rows_match_full_projection(
        slots_s0 in prop::collection::btree_set(0usize..10usize, 1..=5),
        slots_s1 in prop::collection::btree_set(0usize..10usize, 1..=5),
        tomb_slot in 0usize..10usize,
        tomb_delete in any::<bool>(),
        with_obj in any::<bool>(),
    ) {
        let mut producer = Producer::new();
        let loc0: Vec<_> = slots_s0
            .iter()
            .map(|&s| located(s, s % 3, 1_700_000_010, with_obj))
            .collect();
        let loc1: Vec<_> = slots_s1
            .iter()
            .map(|&s| located(s, (s + 1) % 3, 1_700_000_020, !with_obj))
            .collect();
        let tomb_target = located(tomb_slot, 0, 1_700_000_030, false);
        let tomb_kind = if tomb_delete {
            TombstoneKind::Delete
        } else {
            TombstoneKind::Stale
        };

        let records = vec![
            producer.snapshot(&loc0),
            producer.snapshot(&loc1),
            producer.tombstone(tomb_kind, &tomb_target),
        ];

        let mut state = ScopeState::new(NAMESPACE, TENANT)
            .map_err(|err| TestCaseError::fail(format!("ScopeState::new failed: {err}")))?;
        let mut mat = MaterializedRows::new();
        let d = dispatch();

        for record in &records {
            let (fold, changes) = state
                .fold_with_diff(record, &d)
                .map_err(|err| TestCaseError::fail(format!("fold_with_diff failed: {err}")))?;
            prop_assert!(matches!(fold, Fold::Applied { .. }), "expected Fold::Applied");
            prop_assert!(mat.apply(&changes));
            prop_assert_eq!(mat.rows(), state.rows());
            prop_assert_eq!(mat.len(), state.rows().len());

            // Replay must be recognized as AlreadyFolded with an empty diff.
            let (replay_fold, replay_changes) = state
                .fold_with_diff(record, &d)
                .map_err(|err| TestCaseError::fail(format!("replay fold_with_diff failed: {err}")))?;
            prop_assert_eq!(replay_fold, Fold::AlreadyFolded);
            prop_assert!(replay_changes.is_empty());
            prop_assert_eq!(mat.rows(), state.rows());
        }

        // Inserting an already-present row into MaterializedRows must fail atomically.
        if let Some(existing) = mat.rows().first().cloned() {
            let snapshot_before = mat.rows();
            prop_assert!(!mat.apply(&[RowChange::Inserted(existing)]));
            prop_assert_eq!(mat.rows(), snapshot_before);
        }
    }

    #[test]
    fn scope_state_from_parts_round_trip_preserves_state_and_replay(
        slots in prop::collection::btree_set(0usize..10usize, 1..=6),
        with_obj in any::<bool>(),
    ) {
        let mut producer = Producer::new();
        let loc: Vec<_> = slots
            .iter()
            .map(|&s| located(s, s % 3, 1_700_000_100, with_obj))
            .collect();
        let rec = producer.snapshot(&loc);

        let mut state = ScopeState::new(NAMESPACE, TENANT)
            .map_err(|err| TestCaseError::fail(format!("ScopeState::new failed: {err}")))?;
        let d = dispatch();
        state
            .fold(&rec, &d)
            .map_err(|err| TestCaseError::fail(format!("fold failed: {err}")))?;

        let mut rebuilt = ScopeState::from_parts(
            state.index().clone(),
            state.presentations().clone(),
            state.folded().clone(),
            state.unsealed().to_vec(),
            state.outbox().to_vec(),
            state.previous().cloned(),
        );
        prop_assert_eq!(&rebuilt, &state);
        prop_assert_eq!(rebuilt.rows(), state.rows());
        prop_assert_eq!(rebuilt.epoch(), state.epoch());

        let replay = rebuilt
            .fold(&rec, &d)
            .map_err(|err| TestCaseError::fail(format!("replay failed: {err}")))?;
        prop_assert_eq!(replay, Fold::AlreadyFolded);
    }

    #[test]
    fn outbox_acknowledge_drops_delivered_keys_and_preserves_order(
        slots in prop::collection::btree_set(0usize..10usize, 2..=6),
        ack_mask in any::<u8>(),
    ) {
        let mut producer = Producer::new();
        let loc: Vec<_> = slots
            .iter()
            .map(|&s| located(s, s % 3, 1_700_000_200, true))
            .collect();
        let rec = producer.snapshot(&loc);

        let mut state = ScopeState::new(NAMESPACE, TENANT)
            .map_err(|err| TestCaseError::fail(format!("ScopeState::new failed: {err}")))?;
        state
            .fold(&rec, &dispatch())
            .map_err(|err| TestCaseError::fail(format!("fold failed: {err}")))?;

        let initial: Vec<ReferenceSignal> = state.outbox().to_vec();
        let mut delivered = Vec::new();
        let mut expected_remaining = Vec::new();
        for (idx, sig) in initial.iter().enumerate() {
            let bit = 1u8.checked_shl(u32::try_from(idx).unwrap_or(0)).unwrap_or(0);
            if (ack_mask & bit) != 0 {
                delivered.push(sig.clone());
            } else {
                expected_remaining.push(sig.clone());
            }
        }

        state.acknowledge(&delivered);
        prop_assert_eq!(state.outbox(), expected_remaining.as_slice());

        // Second acknowledge of the same slice is a no-op.
        state.acknowledge(&delivered);
        prop_assert_eq!(state.outbox(), expected_remaining.as_slice());
    }

    #[test]
    fn unfolded_record_behind_cursor_is_rejected_without_mutating_state(
        slot_a in 0usize..10usize,
        slot_b in 0usize..10usize,
        tomb_seq in 0u64..100u64,
    ) {
        let mut producer = Producer::new();
        let s0 = producer.snapshot(&[located(slot_a, 0, 1_700_000_300, true)]);
        let s1 = producer.snapshot(&[located(slot_b, 1, 1_700_000_400, true)]);
        // Unfolded tombstone against generation 0 is strictly behind generation 1.
        let stale_tomb = Producer::tombstone_at(
            0,
            tomb_seq,
            TombstoneKind::Stale,
            &located(slot_a, 0, 1_700_000_350, false),
        );
        let expected_order = stale_tomb.order();

        let mut state = ScopeState::new(NAMESPACE, TENANT)
            .map_err(|err| TestCaseError::fail(format!("ScopeState::new failed: {err}")))?;
        let d = dispatch();
        let outcome = state.project(&[s0, s1], &d);
        prop_assert_eq!(outcome.folded, 2);
        prop_assert!(outcome.rejected.is_none());

        let before = state.clone();
        let err = state.fold(&stale_tomb, &d);
        prop_assert_eq!(err, Err(ProjectError::BehindCursor { order: expected_order }));
        prop_assert_eq!(&state, &before);
    }

    #[test]
    fn run_retries_conflicts_up_to_max_retries_and_propagates_unavailable(
        slot in 0usize..10usize,
        conflicts in 0usize..=(MAX_RETRIES + 2),
        unavailable in any::<bool>(),
    ) {
        let mut producer = Producer::new();
        let rec = producer.snapshot(&[located(slot, 0, 1_700_000_500, true)]);
        let records = [rec];

        let mut store = FlakyStore::new(conflicts, unavailable);
        let res = run(&mut store, NAMESPACE, TENANT, &records, 1, &dispatch());

        if unavailable {
            prop_assert_eq!(res, Err(RunError::Store(StoreError::Unavailable)));
            prop_assert!(store.load().is_none());
        } else if conflicts <= MAX_RETRIES {
            let Ok(outcome) = res else {
                return Err(TestCaseError::fail("expected run() to succeed within MAX_RETRIES"));
            };
            prop_assert_eq!(outcome.folded, 1);
            prop_assert_eq!(outcome.commits, 1);
            prop_assert_eq!(outcome.retries, conflicts);
            prop_assert!(store.load().is_some());
        } else {
            prop_assert_eq!(res, Err(RunError::Contended));
            prop_assert!(store.load().is_none());
        }
    }

    #[test]
    fn seal_scope_detects_divergence_and_allows_idempotent_manifest_retry(
        slots in prop::collection::btree_set(0usize..10usize, 1..=4),
        inject_divergence in any::<bool>(),
    ) {
        let mut producer = Producer::new();
        let loc: Vec<_> = slots
            .iter()
            .map(|&s| located(s, s % 3, 1_700_000_600, true))
            .collect();
        let rec: FoldRecord = producer.snapshot(&loc);

        let mut store = MemoryStore::new();
        let outcome = run(&mut store, NAMESPACE, TENANT, &[rec], 1, &dispatch())
            .map_err(|err| TestCaseError::fail(format!("run failed: {err}")))?;
        prop_assert_eq!(outcome.folded, 1);

        let Some(mut preview_state) = store.load() else {
            return Err(TestCaseError::fail("store unexpectedly empty"));
        };
        let Ok(Some(expected_sealed)) = preview_state.seal(SIGNER, &key()) else {
            return Err(TestCaseError::fail("preview seal returned None or Err"));
        };

        let mut bucket = BTreeMap::<String, Vec<u8>>::new();
        if inject_divergence {
            bucket.insert(expected_sealed.key.clone(), b"corrupted-manifest".to_vec());
            let err = seal_scope(&mut store, &mut bucket, SIGNER, &key());
            prop_assert_eq!(
                err,
                Err(SealError::Divergence {
                    key: expected_sealed.key
                })
            );
            // Store state remains unsealed on divergence.
            let Some(after) = store.load() else {
                return Err(TestCaseError::fail("store unexpectedly empty after divergence"));
            };
            prop_assert!(!after.unsealed().is_empty());
            prop_assert!(after.previous().is_none());
        } else {
            // Pre-populate identical bytes to simulate retry after crash before commit.
            bucket.insert(expected_sealed.key.clone(), expected_sealed.bytes.clone());
            let Ok(Some(sealed)) = seal_scope(&mut store, &mut bucket, SIGNER, &key()) else {
                return Err(TestCaseError::fail("idempotent seal_scope failed"));
            };
            prop_assert_eq!(sealed.clone(), expected_sealed);
            let Some(after) = store.load() else {
                return Err(TestCaseError::fail("store unexpectedly empty after seal"));
            };
            prop_assert!(after.unsealed().is_empty());
            let prev_ids: BTreeSet<String> = after
                .previous()
                .map(|p| p.manifest_id.clone())
                .into_iter()
                .collect();
            prop_assert!(prev_ids.contains(&sealed.manifest_id));
        }
    }
}
