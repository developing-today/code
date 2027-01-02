#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit suite for `id_store::app_graph_sync`.
//!
//! Verifies deterministic `app_graph_id` derivation, canonical triple parsing
//! and error rejection, commutative and add-wins offline snapshot reconciliation,
//! and cross-app join clause construction.

use std::collections::BTreeSet;

use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, ParsedTriple, ReplicaSnapshot,
    app_graph_id, cross_app_vault_bookmark_join, legacy_obsidian_graph_id, parse_app_graph_records,
    reconcile_app_snapshots,
};
use proptest::prelude::*;

fn arb_app() -> impl Strategy<Value = FlagshipApp> {
    (0..FlagshipApp::ALL.len()).prop_map(|idx| FlagshipApp::ALL[idx])
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn arb_predicate() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("links_to".to_owned()),
        Just("depends_on".to_owned()),
        Just("tagged".to_owned()),
        Just("text".to_owned()),
        Just("done".to_owned()),
        Just("title".to_owned()),
    ]
}

fn is_multi(pred: &str) -> bool {
    matches!(pred, "links_to" | "depends_on" | "tagged")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn app_graph_id_is_deterministic_and_distinct_across_apps(namespace in arb_slug()) {
        let mut ids = BTreeSet::new();
        for app in FlagshipApp::ALL {
            let first = app_graph_id(app, &namespace);
            let second = app_graph_id(app, &namespace);
            prop_assert_eq!(first, second);
            ids.insert(*first.as_bytes());
        }
        prop_assert_eq!(ids.len(), FlagshipApp::ALL.len());
    }

    #[test]
    fn parse_app_graph_records_canonicalizes_sorts_and_deduplicates(
        app in arb_app(),
        rows in prop::collection::vec((arb_slug(), arb_predicate(), any::<i64>()), 0..=16),
        duplicate_first in any::<bool>(),
    ) {
        let mut lines = Vec::new();
        let mut expected = BTreeSet::new();
        for (suffix, pred, val) in &rows {
            let subject = format!("{}{suffix}", app.prefix());
            let obj = val.to_string();
            lines.push(format!("{subject}\t{pred}\t{obj}"));
            expected.insert(ParsedTriple {
                subject,
                predicate: pred.clone(),
                object_json: obj,
            });
        }
        if duplicate_first && !lines.is_empty() {
            let dup = lines[0].clone();
            lines.push(dup);
        }
        let raw = lines.join("\n");
        let parsed = parse_app_graph_records(app, &raw).unwrap();
        let expected_vec: Vec<ParsedTriple> = expected.into_iter().collect();
        prop_assert_eq!(&parsed, &expected_vec);
        for triple in &parsed {
            prop_assert!(triple.subject.starts_with(app.prefix()));
        }
    }

    #[test]
    fn parse_app_graph_records_rejects_malformed_inputs(
        app_idx in 0..FlagshipApp::ALL.len(),
        suffix in arb_slug(),
        pred in arb_slug(),
    ) {
        let app = FlagshipApp::ALL[app_idx];
        let other_app = FlagshipApp::ALL[(app_idx + 1) % FlagshipApp::ALL.len()];

        // Empty sentinel and blank input succeed with empty vec.
        prop_assert!(parse_app_graph_records(app, "").unwrap().is_empty());
        prop_assert!(parse_app_graph_records(app, "GRAPH_EXPORT empty").unwrap().is_empty());

        // Namespace mismatch.
        let wrong_ns = format!("{}{suffix}\t{pred}\t1", other_app.prefix());
        prop_assert!(
            matches!(
                parse_app_graph_records(app, &wrong_ns),
                Err(AppGraphSyncError::NamespaceMismatch { .. })
            ),
            "expected NamespaceMismatch"
        );

        // Bad field count.
        let bad_fields = format!("{}{suffix}\t{pred}", app.prefix());
        prop_assert!(
            matches!(
                parse_app_graph_records(app, &bad_fields),
                Err(AppGraphSyncError::BadFieldCount { line: 1 })
            ),
            "expected BadFieldCount"
        );

        // Empty field.
        let empty_field = format!("{}{suffix}\t\t1", app.prefix());
        prop_assert!(
            matches!(
                parse_app_graph_records(app, &empty_field),
                Err(AppGraphSyncError::EmptyField { line: 1 })
            ),
            "expected EmptyField"
        );

        // Disallowed control character.
        let ctrl_line = format!("{}{suffix}\x07\t{pred}\t1", app.prefix());
        prop_assert!(
            matches!(
                parse_app_graph_records(app, &ctrl_line),
                Err(AppGraphSyncError::ControlChar { line: 1 })
            ),
            "expected ControlChar"
        );

        // Invalid JSON.
        let bad_json = format!("{}{suffix}\t{pred}\t{{not-json", app.prefix());
        prop_assert!(
            matches!(
                parse_app_graph_records(app, &bad_json),
                Err(AppGraphSyncError::InvalidJson { line: 1, .. })
            ),
            "expected InvalidJson"
        );
    }

    #[test]
    fn reconcile_app_snapshots_is_commutative_idempotent_and_add_wins(
        app in arb_app(),
        clock_a in any::<u64>(),
        clock_b in any::<u64>(),
        rows_a in prop::collection::vec((arb_slug(), arb_predicate(), any::<i16>()), 0..=10),
        rows_b in prop::collection::vec((arb_slug(), arb_predicate(), any::<i16>()), 0..=10),
    ) {
        let to_triples = |rows: &[(String, String, i16)]| -> Vec<ParsedTriple> {
            rows.iter()
                .map(|(s, p, v)| ParsedTriple {
                    subject: format!("{}{s}", app.prefix()),
                    predicate: p.clone(),
                    object_json: v.to_string(),
                })
                .collect()
        };

        let snap_a = ReplicaSnapshot {
            replica_id: "replica-a".to_owned(),
            logical_clock: clock_a,
            triples: to_triples(&rows_a),
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "replica-b".to_owned(),
            logical_clock: clock_b,
            triples: to_triples(&rows_b),
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(&ab, &ba);

        let aa = reconcile_app_snapshots(app, &snap_a, &snap_a);
        prop_assert!(aa.conflicts.is_empty());

        // Multi-value predicates merge add-wins and never produce conflict records.
        let ab_set: BTreeSet<&ParsedTriple> = ab.triples.iter().collect();
        for t in snap_a.triples.iter().chain(snap_b.triples.iter()) {
            if is_multi(&t.predicate) {
                prop_assert!(ab_set.contains(t));
            }
        }
        for c in &ab.conflicts {
            prop_assert!(!is_multi(&c.predicate));
            prop_assert_ne!(&c.winning_value, &c.losing_value);
        }

        // Every conflict record has a corresponding conflict marker triple.
        let marker_count = ab
            .triples
            .iter()
            .filter(|t| t.predicate == CONFLICT_PREDICATE)
            .count();
        prop_assert_eq!(marker_count, ab.conflicts.len());
    }

    #[test]
    fn cross_app_vault_bookmark_join_binds_expected_graphs(
        ns_vault in arb_slug(),
        ns_bm in arb_slug(),
    ) {
        let g_vault = app_graph_id(FlagshipApp::Vault, &ns_vault);
        let g_bm = app_graph_id(FlagshipApp::Bookmarks, &ns_bm);
        let clauses = cross_app_vault_bookmark_join(g_vault, g_bm);
        prop_assert_eq!(clauses.len(), 2);
        prop_assert_eq!(clauses[0].graph, *g_vault.as_bytes());
        prop_assert_eq!(clauses[1].graph, *g_bm.as_bytes());
    }

    #[test]
    fn vault_accepts_legacy_obsidian_subjects_and_legacy_graph_id_is_distinct(
        namespace in arb_slug(),
        suffix in arb_slug(),
        pred in arb_predicate(),
        val in any::<i64>(),
    ) {
        let legacy_subject = format!("id.obsidian/v1:{suffix}");
        prop_assert!(FlagshipApp::Vault.accepts_subject(&legacy_subject));
        prop_assert_eq!(FlagshipApp::from_subject(&legacy_subject), Some(FlagshipApp::Vault));

        let line = format!("{legacy_subject}\t{pred}\t{val}");
        let parsed = parse_app_graph_records(FlagshipApp::Vault, &line).unwrap();
        prop_assert_eq!(parsed.len(), 1);
        prop_assert_eq!(&parsed[0].subject, &legacy_subject);

        let legacy_gid = legacy_obsidian_graph_id(&namespace);
        prop_assert_eq!(legacy_gid, legacy_obsidian_graph_id(&namespace));
        prop_assert_ne!(legacy_gid, app_graph_id(FlagshipApp::Vault, &namespace));
    }
}
