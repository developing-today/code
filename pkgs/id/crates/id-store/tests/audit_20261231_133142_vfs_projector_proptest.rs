//! Property-based tests for `id_store::vfs_projector`:
//! `ReferenceSignal` canonical JSON & outbox keys, `ScopeState::fold_with_diff`
//! vs `MaterializedRows` equivalence and drift rejection, replay idempotence,
//! `BehindCursor` rejection, `acknowledge` draining, chunked `run` + `seal_scope`
//! idempotence, and `audit` traceability (Refs #9084, #14179, #18489, #22863).

mod vfs_fixture;

use std::collections::BTreeMap;
use std::fmt;

use id_core::hash_profile::ProfileDispatch;
use id_store::location_index::TombstoneKind;
use id_store::vfs_manifest::{EpochKey, Layout, Manifest};
use id_store::vfs_projector::{
    Fold, FoldRecord, MaterializedRows, MemoryStore, ProjectError, REFERENCE_FORMAT,
    ReferenceSignal, RowChange, ScopeState, ScopeStore, SignalKind, audit, folded_records,
    publish, run, seal_scope,
};
use proptest::prelude::*;

use vfs_fixture::{NAMESPACE, Producer, SIGNER, TENANT, key, located};

fn err_case(err: impl fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

#[derive(Clone, Debug)]
enum EventStep {
    Snapshot(Vec<(usize, usize, bool)>),
    Tombstone { slot: usize, is_delete: bool },
}

fn step_strategy() -> impl Strategy<Value = EventStep> {
    prop_oneof![
        proptest::collection::vec((0usize..5usize, 0usize..3usize, any::<bool>()), 1..=3)
            .prop_map(EventStep::Snapshot),
        (0usize..5usize, any::<bool>()).prop_map(|(slot, is_delete)| EventStep::Tombstone {
            slot,
            is_delete,
        }),
    ]
}

fn build_records(steps: &[EventStep]) -> Vec<FoldRecord> {
    let mut producer = Producer::new();
    let mut records = Vec::with_capacity(steps.len());
    let mut tick = 1_700_000_000u64;
    for step in steps {
        tick = tick.saturating_add(10);
        match step {
            EventStep::Snapshot(items) => {
                let mut seen_slots = Vec::new();
                let mut locs = Vec::new();
                for &(slot, class_idx, with_obj) in items {
                    if !seen_slots.contains(&slot) {
                        seen_slots.push(slot);
                        locs.push(located(slot, class_idx, tick, with_obj));
                    }
                }
                records.push(producer.snapshot(&locs));
            }
            EventStep::Tombstone { slot, is_delete } => {
                let target = located(*slot, 0, tick, false);
                let kind = if *is_delete {
                    TombstoneKind::Delete
                } else {
                    TombstoneKind::Stale
                };
                records.push(producer.tombstone(kind, &target));
            }
        }
    }
    records
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_reference_signal_canonical_json_and_outbox_key(
        epoch_num in 1u64..10_000u64,
        seq_num in 0u64..1_000u64,
        is_snapshot in any::<bool>(),
        is_assert in any::<bool>(),
        cause_tag in "[a-z0-9]{4,12}",
    ) {
        let epoch = if is_snapshot {
            EpochKey::snapshot(epoch_num)
        } else {
            EpochKey::tombstone(epoch_num, seq_num)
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
            locator: "loc:test/0".to_owned(),
            content_id: "content/raw-blake3-256.0000".to_owned(),
            kind,
            cause: cause_tag.clone(),
        };

        prop_assert_eq!(
            signal.outbox_key(),
            (
                NAMESPACE,
                TENANT,
                epoch,
                "loc:test/0",
                "content/raw-blake3-256.0000",
            )
        );
        let json_val = signal.to_json();
        prop_assert_eq!(
            json_val.get("format").and_then(serde_json::Value::as_str),
            Some(REFERENCE_FORMAT)
        );
        prop_assert_eq!(
            json_val.get("kind").and_then(serde_json::Value::as_str),
            Some(kind.token())
        );
        prop_assert_eq!(
            json_val.get("cause").and_then(serde_json::Value::as_str),
            Some(cause_tag.as_str())
        );
        let canonical = signal.canonical();
        prop_assert!(canonical.contains(REFERENCE_FORMAT));
        prop_assert!(canonical.contains(kind.token()));
    }

    #[test]
    fn prop_fold_with_diff_materialized_rows_equivalence_and_drift_rejection(
        steps in proptest::collection::vec(step_strategy(), 1..12)
    ) {
        let records = build_records(&steps);
        let dispatch = ProfileDispatch::new();
        let mut state = ScopeState::new(NAMESPACE, TENANT).map_err(err_case)?;
        let mut materialized = MaterializedRows::new();

        for rec in &records {
            let (fold_res, diffs) = state.fold_with_diff(rec, &dispatch).map_err(err_case)?;
            prop_assert!(matches!(fold_res, Fold::Applied { .. }));
            prop_assert!(materialized.apply(&diffs));
            prop_assert_eq!(materialized.rows(), state.rows());
            prop_assert_eq!(materialized.len(), state.rows().len());

            // Re-applying any Inserted diff onto an already-updated view must fail cleanly.
            if let Some(inserted) = diffs
                .iter()
                .find(|change| matches!(change, RowChange::Inserted(_)))
            {
                let before_rows = materialized.rows();
                prop_assert!(!materialized.apply(std::slice::from_ref(inserted)));
                prop_assert_eq!(materialized.rows(), before_rows);
            }
        }
    }

    #[test]
    fn prop_replay_idempotence_behind_cursor_and_acknowledge(
        steps in proptest::collection::vec(step_strategy(), 2..8)
    ) {
        let records = build_records(&steps);
        let dispatch = ProfileDispatch::new();
        let mut state = ScopeState::new(NAMESPACE, TENANT).map_err(err_case)?;

        for rec in &records {
            let _ = state.fold(rec, &dispatch).map_err(err_case)?;
        }
        let rows_after = state.rows();
        let outbox_after = state.outbox().to_vec();

        // Replaying every folded record is a strict no-op returning AlreadyFolded.
        for rec in &records {
            let replayed = state.fold(rec, &dispatch).map_err(err_case)?;
            prop_assert_eq!(replayed, Fold::AlreadyFolded);
        }
        prop_assert_eq!(state.rows(), rows_after);
        prop_assert_eq!(state.outbox(), outbox_after.as_slice());

        // An unseen record at epoch <= cursor must be rejected as BehindCursor.
        let mut fresh_producer = Producer::new();
        let stale_rec = fresh_producer.snapshot(&[located(4, 2, 1_600_000_000, true)]);
        if state.epoch().is_some_and(|last| stale_rec.order() <= last)
            && state.folded().get(&stale_rec.order()) != stale_rec.id().ok().as_ref()
        {
            let err = state.fold(&stale_rec, &dispatch);
            prop_assert!(matches!(err, Err(ProjectError::BehindCursor { .. })));
        }

        // Acknowledging a prefix of outbox signals drains exactly those signals.
        if !outbox_after.is_empty() {
            let half = outbox_after.len().div_ceil(2);
            state.acknowledge(&outbox_after[..half]);
            prop_assert_eq!(state.outbox().len(), outbox_after.len() - half);
            state.acknowledge(&outbox_after[half..]);
            prop_assert!(state.outbox().is_empty());
        }
    }

    #[test]
    fn prop_chunked_run_seal_scope_and_audit_zero_findings(
        steps in proptest::collection::vec(step_strategy(), 1..10),
        chunk_size in 1usize..=4usize,
    ) {
        let records = build_records(&steps);
        let dispatch = ProfileDispatch::new();
        let mut store = MemoryStore::new();
        let outcome = run(
            &mut store,
            NAMESPACE,
            TENANT,
            &records,
            chunk_size,
            &dispatch,
        )
        .map_err(err_case)?;
        prop_assert_eq!(outcome.folded, records.len());
        prop_assert_eq!(outcome.rejected, None);

        let layout = Layout::new(NAMESPACE, TENANT).map_err(err_case)?;
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for rec in &records {
            publish(&mut bucket, &layout, rec).map_err(err_case)?;
        }

        let signing = key();
        let sealed = seal_scope(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            SIGNER,
            &signing,
        )
        .map_err(err_case)?
        .ok_or_else(|| err_case("expected sealed manifest"))?;

        // Re-sealing with no new unsealed records returns Ok(None).
        let reseal = seal_scope(
            &mut store,
            &mut bucket,
            NAMESPACE,
            TENANT,
            SIGNER,
            &signing,
        )
        .map_err(err_case)?;
        prop_assert_eq!(reseal, None);

        let loaded_state = store
            .load(NAMESPACE, TENANT)
            .map_err(err_case)?
            .ok_or_else(|| err_case("missing scope state"))?;
        let manifest = Manifest::from_bytes(&sealed.bytes).map_err(err_case)?;
        let folded_map = folded_records(&bucket, &[manifest]).map_err(err_case)?;
        let findings = audit(&loaded_state.rows(), &folded_map);
        prop_assert!(findings.is_empty());
    }
}
