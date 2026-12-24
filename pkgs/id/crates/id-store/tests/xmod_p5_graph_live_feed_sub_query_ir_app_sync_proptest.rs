//! Cross-module property-based integration tests for `graph_live_feed`,
//! `graph_live_sub`, `graph_query_ir`, and `app_graph_sync` (Phase 5, Run 32).
//!
//! Refs #4405

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::app_graph_sync::{
    AppGraphSyncError, FlagshipApp, MAX_LINE_BYTES, ParsedTriple, ReplicaSnapshot, app_graph_id,
    parse_app_graph_records, reconcile_app_snapshots,
};
use id_store::graph_query_ir::{DEFAULT_MAX_INTERMEDIATE_ROWS, HARD_MAX_INTERMEDIATE_ROWS};
use proptest::prelude::*;

fn flagship_app_strategy() -> impl Strategy<Value = FlagshipApp> {
    prop::sample::select(FlagshipApp::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn app_graph_id_is_deterministic_and_app_separated(
        namespace in "[a-z0-9._-]{1,24}",
    ) {
        for app in FlagshipApp::ALL {
            let id1 = app_graph_id(app, &namespace);
            let id2 = app_graph_id(app, &namespace);
            prop_assert_eq!(id1, id2);
        }
        let ids: Vec<_> = FlagshipApp::ALL
            .iter()
            .map(|&app| app_graph_id(app, &namespace))
            .collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                prop_assert_ne!(ids[i], ids[j]);
            }
        }
        prop_assert!(DEFAULT_MAX_INTERMEDIATE_ROWS <= HARD_MAX_INTERMEDIATE_ROWS, "assertion failed");
    }

    #[test]
    fn parse_app_graph_records_validates_namespace_json_and_line_bounds(
        app in flagship_app_strategy(),
        item_id in "[a-z0-9_-]{1,16}",
        pred in "[a-z_]{1,12}",
        val in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let valid_line = format!(
            "{}{}\t{}\t\"{}\"",
            app.prefix(),
            item_id,
            pred,
            val
        );
        let parsed = parse_app_graph_records(app, &valid_line)?;
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(&parsed[0].subject, &format!("{}{}", app.prefix(), item_id));
        prop_assert_eq!(&parsed[0].predicate, &pred);

        let wrong_ns = format!("id.other/v1:{item_id}\t{pred}\t\"{val}\"");
        let err = parse_app_graph_records(app, &wrong_ns);
        prop_assert!(matches!(err, Err(AppGraphSyncError::NamespaceMismatch { .. })), "assertion failed");

        let bad_json = format!("{}{}\t{}\t{{not-json", app.prefix(), item_id, pred);
        let err_json = parse_app_graph_records(app, &bad_json);
        prop_assert!(matches!(err_json, Err(AppGraphSyncError::InvalidJson { .. })), "assertion failed");

        let huge = format!("{}{}\t{}\t\"{}\"", app.prefix(), item_id, pred, "a".repeat(MAX_LINE_BYTES));
        let err_len = parse_app_graph_records(app, &huge);
        prop_assert!(matches!(err_len, Err(AppGraphSyncError::LineTooLong { .. })), "assertion failed");
    }

    #[test]
    fn reconcile_app_snapshots_is_commutative_and_deterministic(
        app in flagship_app_strategy(),
        item_id in "[a-z0-9_-]{1,12}",
        clock_a in any::<u64>(),
        clock_b in any::<u64>(),
        val_a in "[a-z]{1,12}",
        val_b in "[a-z]{1,12}",
        tag_a in "[a-z]{1,10}",
        tag_b in "[a-z]{1,10}",
    ) {
        let subject = format!("{}{}", app.prefix(), item_id);
        let snap_a = ReplicaSnapshot {
            replica_id: "replica-a".to_owned(),
            logical_clock: clock_a,
            triples: vec![
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "title".to_owned(),
                    object_json: format!("\"{val_a}\""),
                },
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: format!("\"{tag_a}\""),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clock_b,
            triples: vec![
                ParsedTriple {
                    subject,
                    predicate: "title".to_owned(),
                    object_json: format!("\"{val_b}\""),
                },
                ParsedTriple {
                    subject: format!("{}{}", app.prefix(), item_id),
                    predicate: "tagged".to_owned(),
                    object_json: format!("\"{tag_b}\""),
                },
            ],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(ab.triples, ba.triples);
        prop_assert_eq!(&ab.conflicts, &ba.conflicts);
        if val_a == val_b {
            prop_assert!(ab.conflicts.is_empty(), "assertion failed");
        } else {
            prop_assert_eq!(ab.conflicts.len(), 1);
        }
    }
}
