//! Cross-module property-based tests for `graph_live_feed`, `graph_live_sub`,
//! and `app_graph_sync` (Phase 9 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::live_sub::{HostConfig, SubId, VisKey};
use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, ParsedTriple,
    ReplicaSnapshot, app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use id_store::graph_live_feed::GraphIndexLiveAdapter;
use id_store::graph_live_sub::GraphLiveSubBridge;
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
    fn prop_app_graph_id_determinism_and_parse_validation(
        app in app_strategy(),
        ns in "[a-z][a-z0-9/_-]{1,24}",
        item_id in "[a-z0-9_-]{1,16}",
        pred in "[a-z][a-z0-9_]{1,12}",
        val in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        // Deterministic LogicalGraphId per (app, namespace), distinct across apps.
        let id1 = app_graph_id(app, &ns);
        let id2 = app_graph_id(app, &ns);
        prop_assert_eq!(id1, id2);
        for other in FlagshipApp::ALL {
            if other != app {
                prop_assert_ne!(app_graph_id(other, &ns), id1);
            }
        }

        // Empty and sentinel exports parse to empty vec.
        prop_assert!(parse_app_graph_records(app, "").unwrap().is_empty(), "assertion failed");
        prop_assert!(parse_app_graph_records(app, "GRAPH_EXPORT empty").unwrap().is_empty(), "assertion failed");

        // Valid tab-separated triple with matching prefix parses cleanly.
        let subj = format!("{}{}", app.prefix(), item_id);
        let obj_json = serde_json::to_string(&val).unwrap();
        let line = format!("{subj}\t{pred}\t{obj_json}");
        let parsed = parse_app_graph_records(app, &line).unwrap();
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(&parsed[0].subject, &subj);
        prop_assert_eq!(&parsed[0].predicate, &pred);
        prop_assert_eq!(&parsed[0].object_json, &obj_json);

        // Wrong namespace prefix is rejected with NamespaceMismatch.
        let bad_line = format!("foreign/v1:{item_id}\t{pred}\t{obj_json}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &bad_line),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        ), "assertion failed");

        // Bad field count is rejected with BadFieldCount.
        prop_assert!(matches!(
            parse_app_graph_records(app, &format!("{subj}\t{pred}")),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        ), "assertion failed");

        // Overlong line is rejected with LineTooLong.
        let too_long = format!("{subj}\t{pred}\t\"{}\"", "a".repeat(MAX_LINE_BYTES));
        prop_assert!(matches!(
            parse_app_graph_records(app, &too_long),
            Err(AppGraphSyncError::LineTooLong { line: 1 })
        ), "assertion failed");
    }

    #[test]
    fn prop_reconcile_app_snapshots_is_commutative_and_records_conflicts(
        app in app_strategy(),
        item_id in "[a-z0-9_-]{1,12}",
        val_a in "[a-z]{1,12}",
        val_b in "[a-z]{1,12}",
        clk_a in 1u64..=1_000,
        clk_b in 1u64..=1_000,
    ) {
        let subj = format!("{}{}", app.prefix(), item_id);
        let snap_a = ReplicaSnapshot {
            replica_id: "replica-a".to_owned(),
            logical_clock: clk_a,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_owned(),
                    object_json: serde_json::to_string(&val_a).unwrap(),
                },
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: "\"alpha\"".to_owned(),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clk_b,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_owned(),
                    object_json: serde_json::to_string(&val_b).unwrap(),
                },
                ParsedTriple {
                    subject: subj,
                    predicate: "tagged".to_owned(),
                    object_json: "\"beta\"".to_owned(),
                },
            ],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(&ab, &ba);

        if val_a != val_b {
            prop_assert_eq!(ab.conflicts.len(), 1);
            prop_assert!(ab.triples.iter().any(|t| t.predicate == CONFLICT_PREDICATE), "assertion failed");
        } else {
            prop_assert!(ab.conflicts.is_empty(), "assertion failed");
            prop_assert!(!ab.triples.iter().any(|t| t.predicate == CONFLICT_PREDICATE), "assertion failed");
        }
    }

    #[test]
    fn prop_live_feed_adapter_and_bridge_session_lifecycle(
        vis_bytes in any::<[u8; 32]>(),
        session_count in 1usize..=8,
        unknown_sub in 10_000u64..=99_999,
    ) {
        let vis_key = VisKey::from(vis_bytes);
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig::default());
        let mut handles = Vec::with_capacity(session_count);
        for _ in 0..session_count {
            let h = adapter.open_session();
            prop_assert!(!handles.contains(&h), "assertion failed");
            handles.push(h);
        }
        let initial_head = adapter.head(&vis_key);
        prop_assert_eq!(adapter.head(&vis_key), initial_head);
        for h in handles {
            prop_assert!(adapter.close_session(h), "assertion failed");
            prop_assert!(!adapter.close_session(h), "assertion failed");
        }

        let mut bridge = GraphLiveSubBridge::new(HostConfig::default());
        let b_head = bridge.head(&vis_key);
        prop_assert_eq!(bridge.head(&vis_key), b_head);
        bridge.bump_policy_epoch(&vis_key);
        prop_assert!(!bridge.release(SubId::from(unknown_sub)), "assertion failed");
    }
}
