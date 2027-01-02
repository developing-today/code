//! Pass-4 property-based audit tests for `id_store::app_graph_sync`.
//!
//! Covers:
//! - `app_graph_id` determinism and pairwise separation across all 6 `FlagshipApp`
//!   variants and distinct namespaces.
//! - `parse_app_graph_records` canonical JSON normalization, deduplication,
//!   empty/sentinel handling, and strict rejection of cross-namespace subjects,
//!   bad field counts, control characters, oversize lines, and invalid JSON.
//! - `reconcile_app_snapshots` commutativity (`reconcile(A, B) == reconcile(B, A)`),
//!   self-reconciliation idempotence without false conflicts, add-wins union for
//!   multi-value predicates (`links_to`, `depends_on`, `tagged`), and conflict
//!   marker emission when distinct scalar values compete.
//!
//! Refs #27712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, ParsedTriple,
    ReplicaSnapshot, app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use proptest::prelude::*;

fn arb_app() -> impl Strategy<Value = FlagshipApp> {
    prop_oneof![
        Just(FlagshipApp::Checklist),
        Just(FlagshipApp::Vault),
        Just(FlagshipApp::Notebook),
        Just(FlagshipApp::Bookmarks),
        Just(FlagshipApp::Issues),
        Just(FlagshipApp::Workspace),
    ]
}

fn arb_token() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::char::range('a', 'z'), 1..12)
        .prop_map(|chars| chars.into_iter().collect())
}

fn arb_predicate() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("links_to".to_string()),
        Just("depends_on".to_string()),
        Just("tagged".to_string()),
        Just("title".to_string()),
        Just("done".to_string()),
        Just("priority".to_string()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn app_graph_id_separates_all_flagship_apps_and_distinct_namespaces(
        ns_a in arb_token(),
        ns_b in arb_token(),
    ) {
        prop_assume!(ns_a != ns_b);
        let ids_a: Vec<_> = FlagshipApp::ALL
            .iter()
            .map(|app| app_graph_id(*app, &ns_a))
            .collect();
        for i in 0..ids_a.len() {
            for j in (i + 1)..ids_a.len() {
                prop_assert_ne!(ids_a[i], ids_a[j]);
            }
            prop_assert_ne!(ids_a[i], app_graph_id(FlagshipApp::ALL[i], &ns_b));
        }
    }

    #[test]
    fn parse_app_graph_records_validates_and_canonicalizes_triples(
        app in arb_app(),
        item_id in arb_token(),
        pred in arb_predicate(),
        val in any::<i64>(),
    ) {
        // Empty and sentinel export strings parse cleanly to empty vec.
        prop_assert!(parse_app_graph_records(app, "").unwrap().is_empty());
        prop_assert!(parse_app_graph_records(app, "  GRAPH_EXPORT empty \n").unwrap().is_empty());

        let subj = format!("{}{item_id}", app.prefix());
        let line_a = format!("{subj}\t{pred}\t  {val}  ");
        let line_b = format!("{subj}\t{pred}\t{val}");
        let raw = format!("{line_a}\n\n{line_b}\n");
        let parsed = parse_app_graph_records(app, &raw).unwrap();
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(parsed[0].subject.as_str(), subj.as_str());
        prop_assert_eq!(parsed[0].predicate.as_str(), pred.as_str());
        let val_text = val.to_string();
        prop_assert_eq!(parsed[0].object_json.as_str(), val_text.as_str());

        // Cross-namespace subject must fail with NamespaceMismatch.
        let other_app = match app {
            FlagshipApp::Checklist => FlagshipApp::Vault,
            FlagshipApp::Vault => FlagshipApp::Notebook,
            FlagshipApp::Notebook => FlagshipApp::Bookmarks,
            FlagshipApp::Bookmarks => FlagshipApp::Issues,
            FlagshipApp::Issues => FlagshipApp::Workspace,
            FlagshipApp::Workspace => FlagshipApp::Checklist,
        };
        let wrong_raw = format!("{}{item_id}\t{pred}\t{val}", other_app.prefix());
        let matched = matches!(
            parse_app_graph_records(app, &wrong_raw),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        );
        prop_assert!(matched);

        // Bad field count, control char, invalid JSON, and oversize line fail closed.
        let matched = matches!(
            parse_app_graph_records(app, &format!("{subj}\t{pred}")),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        );
        prop_assert!(matched);
        let matched = matches!(
            parse_app_graph_records(app, &format!("{subj}\x07\t{pred}\t{val}")),
            Err(AppGraphSyncError::ControlChar { line: 1 })
        );
        prop_assert!(matched);
        let matched = matches!(
            parse_app_graph_records(app, &format!("{subj}\t{pred}\t{{not-json")),
            Err(AppGraphSyncError::InvalidJson { line: 1, .. })
        );
        prop_assert!(matched);
        let oversize = format!("{subj}\t{pred}\t\"{}\"", "a".repeat(MAX_LINE_BYTES));
        let matched = matches!(
            parse_app_graph_records(app, &oversize),
            Err(AppGraphSyncError::LineTooLong { line: 1 })
        );
        prop_assert!(matched);
    }

    #[test]
    fn reconcile_app_snapshots_is_commutative_and_handles_scalar_vs_multivalue(
        app in arb_app(),
        clock_a in any::<u64>(),
        clock_b in any::<u64>(),
        rep_a in arb_token(),
        rep_b in arb_token(),
        scalar_a in arb_token(),
        scalar_b in arb_token(),
        tag_a in arb_token(),
        tag_b in arb_token(),
    ) {
        prop_assume!(rep_a != rep_b);
        let subj = format!("{}item:1", app.prefix());

        let snap_a = ReplicaSnapshot {
            replica_id: rep_a,
            logical_clock: clock_a,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_string(),
                    object_json: format!("\"{scalar_a}\""),
                },
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "tagged".to_string(),
                    object_json: format!("\"{tag_a}\""),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: rep_b,
            logical_clock: clock_b,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_string(),
                    object_json: format!("\"{scalar_b}\""),
                },
                ParsedTriple {
                    subject: subj,
                    predicate: "tagged".to_string(),
                    object_json: format!("\"{tag_b}\""),
                },
            ],
        };

        // Commutativity: reconcile(A, B) == reconcile(B, A).
        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(ab.clone(), ba);

        // Self-reconciliation produces zero conflicts.
        let aa = reconcile_app_snapshots(app, &snap_a, &snap_a);
        prop_assert!(aa.conflicts.is_empty());

        // Multi-value `tagged` merges as add-wins union without raising conflicts.
        let tag_count = ab.triples.iter().filter(|t| t.predicate == "tagged").count();
        prop_assert_eq!(tag_count, if tag_a == tag_b { 1 } else { 2 });

        // Distinct scalar values must emit exactly one ConflictRecord and one conflict marker triple.
        if scalar_a != scalar_b {
            prop_assert_eq!(ab.conflicts.len(), 1);
            prop_assert_eq!(
                ab.triples.iter().filter(|t| t.predicate == CONFLICT_PREDICATE).count(),
                1
            );
        } else {
            prop_assert!(ab.conflicts.is_empty());
        }
    }
}
