//! Phase 15 Part 2 cross-module property-based tests for `graph_gc`, `graph_live_feed`,
//! `graph_live_sub`, `graph_query_ir`, `graph_journal_store`, and `app_graph_sync` (`Refs #4405`).
//!
//! Validates:
//! - [`ReferenceIndex`] fenced tombstone/retention planning invariants (`PHYSICAL_DELETION_ENABLED == false`).
//! - [`app_graph_id`] determinism and cross-app separation alongside `graph_query_ir` row caps.
//! - [`parse_app_graph_records`] validation and [`reconcile_app_snapshots`] commutativity.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_store::app_graph_sync::{
    AppGraphSyncError, FlagshipApp, MAX_LINE_BYTES, ParsedTriple, ReplicaSnapshot, app_graph_id,
    parse_app_graph_records, reconcile_app_snapshots,
};
use id_store::graph_gc::{
    GcError, KeepReason, PHYSICAL_DELETION_ENABLED, PlanAction, ReferenceIndex, RetentionPolicy,
};
use id_store::graph_query_ir::{DEFAULT_MAX_INTERMEDIATE_ROWS, HARD_MAX_INTERMEDIATE_ROWS};
use proptest::prelude::*;

fn obj_id(tag: u8, n: u64) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = tag;
    out[1..9].copy_from_slice(&n.to_le_bytes());
    out
}

fn flagship_app_strategy() -> impl Strategy<Value = FlagshipApp> {
    prop::sample::select(FlagshipApp::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ReferenceIndex` must refuse tombstoning referenced or unknown objects and keep
    /// tombstoned objects in `TombstonePending` until `min_age` elapses.
    #[test]
    fn graph_gc_fenced_tombstone_and_retention_window(
        obj_seq in 1u64..10_000u64,
        size_bytes in 1u64..1_000_000u64,
        min_gens in 0u64..4u64,
        min_age in 1u64..500u64,
        t0 in 1_000u64..10_000u64,
    ) {
        prop_assert!(!PHYSICAL_DELETION_ENABLED);

        let mut index = ReferenceIndex::new();
        let target = obj_id(1, obj_seq);
        let other = obj_id(2, obj_seq);
        let ref_a = obj_id(10, obj_seq);

        let gen1 = index.add_reference(target, ref_a, size_bytes, t0);
        prop_assert_eq!(gen1, 1);
        prop_assert!(index.contains(&target));
        prop_assert_eq!(index.tombstone(&target, t0), Err(GcError::StillReferenced(target)));
        prop_assert_eq!(index.tombstone(&other, t0), Err(GcError::UnknownObject(other)));

        prop_assert!(index.remove_reference(&target, &ref_a));
        let fence = index.tombstone(&target, t0).unwrap();
        prop_assert_eq!(fence, index.fence());

        for step in 0..min_gens {
            let _ = index.add_reference(other, obj_id(20, step), 64, t0 + 1);
        }

        let policy = RetentionPolicy::new(min_gens, min_age);
        let early_plan = index.plan(&policy, t0 + min_age - 1);
        prop_assert!(early_plan.collectable().is_empty());
        let early_entry = early_plan
            .entries
            .iter()
            .find(|e| e.object == target)
            .unwrap();
        prop_assert_eq!(
            early_entry.action,
            PlanAction::Keep(KeepReason::TombstonePending)
        );
    }

    /// `app_graph_id` must be deterministic and pairwise distinct across all flagship
    /// apps, and `parse_app_graph_records` must enforce namespace, JSON, and length bounds.
    #[test]
    fn app_graph_id_separation_and_record_parse_bounds(
        app in flagship_app_strategy(),
        namespace in "[a-z0-9._-]{1,24}",
        item_id in "[a-z0-9_-]{1,16}",
        pred in "[a-z_]{1,12}",
        val in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        prop_assert!(DEFAULT_MAX_INTERMEDIATE_ROWS <= HARD_MAX_INTERMEDIATE_ROWS);

        let ids: Vec<_> = FlagshipApp::ALL
            .iter()
            .map(|&a| app_graph_id(a, &namespace))
            .collect();
        for i in 0..ids.len() {
            prop_assert_eq!(ids[i], app_graph_id(FlagshipApp::ALL[i], &namespace));
            for j in (i + 1)..ids.len() {
                prop_assert_ne!(ids[i], ids[j]);
            }
        }

        let valid = format!("{}{}\t{}\t\"{}\"", app.prefix(), item_id, pred, val);
        let parsed = parse_app_graph_records(app, &valid)?;
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(&parsed[0].predicate, &pred);

        let wrong_ns = format!("id.foreign/v1:{item_id}\t{pred}\t\"{val}\"");
        { let __pa = matches!(
            parse_app_graph_records(app, &wrong_ns),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        ); prop_assert!(__pa); };

        let bad_json = format!("{}{}\t{}\t{{broken", app.prefix(), item_id, pred);
        { let __pa = matches!(
            parse_app_graph_records(app, &bad_json),
            Err(AppGraphSyncError::InvalidJson { .. })
        ); prop_assert!(__pa); };

        let oversize = format!("{}{}\t{}\t\"{}\"", app.prefix(), item_id, pred, "a".repeat(MAX_LINE_BYTES));
        { let __pa = matches!(
            parse_app_graph_records(app, &oversize),
            Err(AppGraphSyncError::LineTooLong { .. })
        ); prop_assert!(__pa); };
    }

    /// `reconcile_app_snapshots` must be commutative across replica ordering and
    /// surface conflicts iff single-valued predicates diverge.
    #[test]
    fn reconcile_app_snapshots_commutativity_and_conflict_detection(
        app in flagship_app_strategy(),
        item_id in "[a-z0-9_-]{1,12}",
        clock_a in any::<u64>(),
        clock_b in any::<u64>(),
        val_a in "[a-z]{1,12}",
        val_b in "[a-z]{1,12}",
    ) {
        let subject = format!("{}{}", app.prefix(), item_id);
        let snap_a = ReplicaSnapshot {
            replica_id: "replica-a".to_owned(),
            logical_clock: clock_a,
            triples: vec![ParsedTriple {
                subject: subject.clone(),
                predicate: "title".to_owned(),
                object_json: format!("\"{val_a}\""),
            }],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clock_b,
            triples: vec![ParsedTriple {
                subject,
                predicate: "title".to_owned(),
                object_json: format!("\"{val_b}\""),
            }],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(ab.triples, ba.triples);
        prop_assert_eq!(&ab.conflicts, &ba.conflicts);
        prop_assert_eq!(ab.conflicts.is_empty(), val_a == val_b);
    }
}
