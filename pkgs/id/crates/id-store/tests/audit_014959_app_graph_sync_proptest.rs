#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::app_graph_sync` (`app_graph_id`,
//! `parse_app_graph_records`, and `reconcile_app_snapshots`).

use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, ParsedTriple, ReplicaSnapshot,
    app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use proptest::prelude::*;

fn app_strategy() -> impl Strategy<Value = FlagshipApp> {
    prop_oneof![
        Just(FlagshipApp::Checklist),
        Just(FlagshipApp::Obsidian),
        Just(FlagshipApp::Notebook),
        Just(FlagshipApp::Bookmarks),
    ]
}

proptest! {
    #[test]
    fn app_graph_id_is_deterministic_and_distinct_across_apps(
        namespace in "[a-z0-9_-]{1,24}",
    ) {
        let ids: Vec<_> = FlagshipApp::ALL
            .iter()
            .map(|app| app_graph_id(*app, &namespace))
            .collect();
        for (i, a) in ids.iter().enumerate() {
            prop_assert_eq!(*a, app_graph_id(FlagshipApp::ALL[i], &namespace));
            for b in &ids[i + 1..] {
                prop_assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn parse_app_graph_records_round_trips_valid_rows_and_canonicalizes(
        app in app_strategy(),
        item_ids in prop::collection::vec("[a-z0-9]{2,8}", 1..10),
        val in any::<i64>(),
    ) {
        let lines: Vec<String> = item_ids
            .iter()
            .map(|id| format!("{}item:{id}\ttitle\t{val}", app.prefix()))
            .collect();
        let raw = lines.join("\n");
        let parsed = parse_app_graph_records(app, &raw).unwrap();
        prop_assert!(!parsed.is_empty());
        for t in &parsed {
            prop_assert!(t.subject.starts_with(app.prefix()));
            prop_assert_eq!(t.predicate.as_str(), "title");
            prop_assert_eq!(t.object_json.clone(), val.to_string());
        }
    }

    #[test]
    fn parse_app_graph_records_rejects_wrong_namespace_and_bad_json(
        app in app_strategy(),
        suffix in "[a-z]{3,8}",
    ) {
        let wrong_prefix = match app {
            FlagshipApp::Checklist => FlagshipApp::Obsidian.prefix(),
            _ => FlagshipApp::Checklist.prefix(),
        };
        let wrong_ns = format!("{wrong_prefix}{suffix}\ttitle\t\"ok\"");
        prop_assert!(matches!(
            parse_app_graph_records(app, &wrong_ns),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        ), "expected the asserted condition to hold");

        let bad_json = format!("{}{suffix}\ttitle\t{{not_json", app.prefix());
        prop_assert!(matches!(
            parse_app_graph_records(app, &bad_json),
            Err(AppGraphSyncError::InvalidJson { .. })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn reconcile_app_snapshots_is_commutative_and_emits_conflict_markers(
        app in app_strategy(),
        clock_a in 1u64..100u64,
        clock_b in 1u64..100u64,
        val_a in "[a-z]{2,8}",
        val_b in "[a-z]{2,8}",
    ) {
        let subject = format!("{}doc:1", app.prefix());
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
                    object_json: "\"alpha\"".to_owned(),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clock_b,
            triples: vec![
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "title".to_owned(),
                    object_json: format!("\"{val_b}\""),
                },
                ParsedTriple {
                    subject: subject.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: "\"beta\"".to_owned(),
                },
            ],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(&ab, &ba);

        // Multi-value predicate `tagged` unions both replicas.
        let tagged_count = ab.triples.iter().filter(|t| t.predicate == "tagged").count();
        prop_assert_eq!(tagged_count, 2);

        if val_a == val_b {
            prop_assert!(ab.conflicts.is_empty());
            prop_assert!(!ab.triples.iter().any(|t| t.predicate == CONFLICT_PREDICATE));
        } else {
            prop_assert_eq!(ab.conflicts.len(), 1);
            prop_assert!(ab.triples.iter().any(|t| t.predicate == CONFLICT_PREDICATE));
        }
    }
}
