//! Property-based audit tests for `id_store::app_graph_sync`.
//!
//! Strictly additive, file-disjoint integration suite produced during the
//! `id-store-audit-app-graph-sync-20261228-053000-v1` audit pass.
//!
//! Refs: #27712, #5874, #7849, #4405

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_core::graph::live_sub::HostConfig;
use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, MAX_RECORDS_PER_SNAPSHOT,
    ParsedTriple, ReconciledGraph, ReplicaSnapshot, app_graph_id,
    apply_reconciled_to_index_and_bridge, cross_app_vault_bookmark_join, parse_app_graph_records,
    reconcile_app_snapshots,
};
use id_store::graph_index::GraphIndex;
use id_store::graph_live_sub::GraphLiveSubBridge;
use id_store::graph_query_ir::Term;
use proptest::prelude::*;

fn app_strategy() -> impl Strategy<Value = FlagshipApp> {
    proptest::sample::select(FlagshipApp::ALL.to_vec())
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn scalar_predicate_strategy() -> impl Strategy<Value = String> {
    proptest::sample::select(vec![
        "title".to_owned(),
        "text".to_owned(),
        "done".to_owned(),
        "url".to_owned(),
        "status".to_owned(),
    ])
}

fn multi_predicate_strategy() -> impl Strategy<Value = String> {
    proptest::sample::select(vec![
        "links_to".to_owned(),
        "depends_on".to_owned(),
        "tagged".to_owned(),
    ])
}

fn json_object_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9 _.-]{1,12}".prop_map(|s| format!("\"{s}\"")),
        any::<bool>().prop_map(|b| if b {
            "true".to_owned()
        } else {
            "false".to_owned()
        }),
        (0u32..500).prop_map(|n| format!("{n}")),
        Just("null".to_owned()),
    ]
}

fn valid_triple_strategy(app: FlagshipApp) -> impl Strategy<Value = ParsedTriple> {
    let prefix = app.prefix().to_owned();
    let pred_strat = prop_oneof![scalar_predicate_strategy(), multi_predicate_strategy()];
    (0u8..4, pred_strat, json_object_strategy()).prop_map(move |(id, predicate, object_json)| {
        ParsedTriple {
            subject: format!("{prefix}item:{id}"),
            predicate,
            object_json,
        }
    })
}

fn mixed_triple_strategy(app: FlagshipApp) -> impl Strategy<Value = ParsedTriple> {
    let other_app = match app {
        FlagshipApp::Checklist => FlagshipApp::Vault,
        FlagshipApp::Vault => FlagshipApp::Notebook,
        FlagshipApp::Notebook => FlagshipApp::Bookmarks,
        FlagshipApp::Bookmarks => FlagshipApp::Issues,
        FlagshipApp::Issues => FlagshipApp::Workspace,
        FlagshipApp::Workspace => FlagshipApp::Checklist,
    };
    let own_prefix = app.prefix().to_owned();
    let foreign_prefix = other_app.prefix().to_owned();
    prop_oneof![
        4 => valid_triple_strategy(app),
        1 => (0u8..3, json_object_strategy()).prop_map(move |(id, object_json)| ParsedTriple {
            subject: format!("{foreign_prefix}foreign:{id}"),
            predicate: "title".to_owned(),
            object_json,
        }),
        1 => (0u8..3, json_object_strategy()).prop_map(move |(id, object_json)| ParsedTriple {
            subject: format!("{own_prefix}item:{id}"),
            predicate: CONFLICT_PREDICATE.to_owned(),
            object_json,
        }),
    ]
}

fn serialize_triples(triples: &[ParsedTriple]) -> String {
    let mut out = String::new();
    for t in triples {
        let _ = writeln!(out, "{}\t{}\t{}", t.subject, t.predicate, t.object_json);
    }
    out
}

fn is_multi_value(predicate: &str) -> bool {
    matches!(predicate, "links_to" | "depends_on" | "tagged")
}

#[test]
fn flagship_app_metadata_is_distinct_and_well_formed() {
    let mut slugs = BTreeSet::new();
    let mut prefixes = BTreeSet::new();
    for app in FlagshipApp::ALL {
        assert!(!app.as_str().is_empty());
        assert!(app.prefix().ends_with(':'));
        assert!(slugs.insert(app.as_str()));
        assert!(prefixes.insert(app.prefix()));
    }
    assert_eq!(slugs.len(), FlagshipApp::ALL.len());
    assert_eq!(prefixes.len(), FlagshipApp::ALL.len());
}

#[test]
fn parse_rejects_oversize_line_and_snapshot_record_cap() {
    let app = FlagshipApp::Checklist;
    let oversized_val = "a".repeat(MAX_LINE_BYTES);
    let oversized_line = format!("{}item:1\ttext\t\"{oversized_val}\"", app.prefix());
    assert!(matches!(
        parse_app_graph_records(app, &oversized_line),
        Err(AppGraphSyncError::LineTooLong { line: 1 })
    ));

    let mut too_many = String::new();
    for i in 0..=MAX_RECORDS_PER_SNAPSHOT {
        let _ = writeln!(too_many, "{}item:{i}\ttitle\t\"x\"", app.prefix());
    }
    assert!(matches!(
        parse_app_graph_records(app, &too_many),
        Err(AppGraphSyncError::TooManyRecords)
    ));
}

proptest! {
    #[test]
    fn app_graph_id_is_deterministic_and_domain_separated(
        app_a in app_strategy(),
        app_b in app_strategy(),
        ns_a in token_strategy(),
        ns_b in token_strategy(),
    ) {
        prop_assert_eq!(app_graph_id(app_a, &ns_a), app_graph_id(app_a, &ns_a));
        if app_a != app_b {
            prop_assert_ne!(app_graph_id(app_a, &ns_a), app_graph_id(app_b, &ns_a));
        }
        if ns_a != ns_b {
            prop_assert_ne!(app_graph_id(app_a, &ns_a), app_graph_id(app_a, &ns_b));
        }
    }

    #[test]
    fn parse_round_trips_canonically_and_ignores_blank_or_duplicate_lines(
        app in app_strategy(),
        triples in prop::collection::vec(
            (0u8..5, scalar_predicate_strategy(), json_object_strategy()),
            0..16,
        ),
        pad_newlines in 0usize..3,
    ) {
        let prefix = app.prefix();
        let mut raw = String::new();
        for _ in 0..pad_newlines {
            raw.push('\n');
        }
        for (id, pred, obj) in &triples {
            let _ = writeln!(raw, "{prefix}item:{id}\t{pred}\t{obj}");
            raw.push('\n');
            // Duplicate line should collapse in canonical output.
            let _ = writeln!(raw, "{prefix}item:{id}\t{pred}\t{obj}");
        }

        let Ok(parsed) = parse_app_graph_records(app, &raw) else {
            return Err(TestCaseError::fail("expected valid snapshot to parse"));
        };

        // Strictly sorted and deduplicated.
        for pair in parsed.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // Round-trip idempotence.
        let serialized = serialize_triples(&parsed);
        let Ok(reparsed) = parse_app_graph_records(app, &serialized) else {
            return Err(TestCaseError::fail("expected re-serialized snapshot to parse"));
        };
        prop_assert_eq!(parsed, reparsed);
    }

    #[test]
    fn parse_accepts_empty_and_marker_inputs(
        app in app_strategy(),
        leading_spaces in 0usize..4,
        trailing_spaces in 0usize..4,
        use_marker in any::<bool>(),
    ) {
        let body = if use_marker { "GRAPH_EXPORT empty" } else { "" };
        let raw = format!(
            "{}{body}{}",
            " ".repeat(leading_spaces),
            " ".repeat(trailing_spaces)
        );
        let Ok(parsed) = parse_app_graph_records(app, &raw) else {
            return Err(TestCaseError::fail("expected empty/marker export to succeed"));
        };
        prop_assert!(parsed.is_empty());
    }

    #[test]
    fn parse_rejects_cross_namespace_subjects(
        app_a in app_strategy(),
        app_b in app_strategy(),
        item_id in token_strategy(),
        pred in scalar_predicate_strategy(),
        obj in json_object_strategy(),
    ) {
        prop_assume!(app_a != app_b);
        let raw = format!("{}{item_id}\t{pred}\t{obj}", app_b.prefix());
        let res = parse_app_graph_records(app_a, &raw);
        prop_assert!(matches!(
            res,
            Err(AppGraphSyncError::NamespaceMismatch { expected, .. }) if expected == app_a.prefix()
        ), "expected Err");
    }

    #[test]
    fn parse_rejects_bad_field_count_empty_field_and_control_chars(
        app in app_strategy(),
        item_id in token_strategy(),
        pred in scalar_predicate_strategy(),
        obj in json_object_strategy(),
        ctrl_byte in prop_oneof![
            0x00u8..=0x08u8,
            0x0Bu8..=0x1Fu8,
            Just(0x7Fu8),
        ],
    ) {
        let subj = format!("{}{item_id}", app.prefix());

        let two_fields = format!("{subj}\t{pred}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &two_fields),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        ), "expected the asserted condition to hold");

        let four_fields = format!("{subj}\t{pred}\t{obj}\textra");
        prop_assert!(matches!(
            parse_app_graph_records(app, &four_fields),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        ), "expected the asserted condition to hold");

        let empty_pred = format!("{subj}\t\t{obj}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &empty_pred),
            Err(AppGraphSyncError::EmptyField { line: 1 })
        ), "expected the asserted condition to hold");

        let ctrl_char = char::from(ctrl_byte);
        let with_ctrl = format!("{subj}\t{pred}{ctrl_char}\t{obj}");
        prop_assert!(matches!(
            parse_app_graph_records(app, &with_ctrl),
            Err(AppGraphSyncError::ControlChar { line: 1 })
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn reconcile_invariants_hold_across_all_apps(
        app in app_strategy(),
        clock_a in 0u64..8,
        clock_b in 0u64..8,
        replica_a in token_strategy(),
        replica_b in token_strategy(),
        seed_a in prop::collection::vec(0u8..4, 0..10),
        seed_b in prop::collection::vec(0u8..4, 0..10),
    ) {
        // Build deterministic mixed triples from seeds so we can parameterize `app` dynamically.
        let other_app = match app {
            FlagshipApp::Checklist => FlagshipApp::Vault,
            FlagshipApp::Vault => FlagshipApp::Notebook,
            FlagshipApp::Notebook => FlagshipApp::Bookmarks,
            FlagshipApp::Bookmarks => FlagshipApp::Issues,
            FlagshipApp::Issues => FlagshipApp::Workspace,
            FlagshipApp::Workspace => FlagshipApp::Checklist,
        };
        let preds = ["title", "done", "links_to", "depends_on", "tagged", CONFLICT_PREDICATE];
        let build_triples = |seeds: &[u8], tag: &str| -> Vec<ParsedTriple> {
            seeds
                .iter()
                .enumerate()
                .map(|(i, &b)| {
                    let pred = preds[usize::from(b) % preds.len()];
                    let subj = if i % 5 == 4 {
                        format!("{}foreign:{b}", other_app.prefix())
                    } else {
                        format!("{}item:{}", app.prefix(), b % 3)
                    };
                    ParsedTriple {
                        subject: subj,
                        predicate: pred.to_owned(),
                        object_json: format!("\"{tag}-{b}\""),
                    }
                })
                .collect()
        };

        let snap_a = ReplicaSnapshot {
            replica_id: replica_a,
            logical_clock: clock_a,
            triples: build_triples(&seed_a, "a"),
        };
        let snap_b = ReplicaSnapshot {
            replica_id: replica_b,
            logical_clock: clock_b,
            triples: build_triples(&seed_b, "b"),
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);

        // 1. Strict commutativity.
        prop_assert_eq!(&ab, &ba);

        // 2. Idempotence & zero self-conflicts.
        let aa = reconcile_app_snapshots(app, &snap_a, &snap_a);
        prop_assert!(aa.conflicts.is_empty());
        prop_assert!(aa.triples.iter().all(|t| t.predicate != CONFLICT_PREDICATE));

        // 3. Namespace boundary & canonical sorted uniqueness.
        for t in &ab.triples {
            prop_assert!(t.subject.starts_with(app.prefix()));
        }
        for pair in ab.triples.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
        for pair in ab.conflicts.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }

        // 4. Exact conflict-marker bijection & winner presence.
        let conflict_markers = ab
            .triples
            .iter()
            .filter(|t| t.predicate == CONFLICT_PREDICATE)
            .count();
        prop_assert_eq!(conflict_markers, ab.conflicts.len());

        for c in &ab.conflicts {
            prop_assert_ne!(&c.winning_value, &c.losing_value);
            prop_assert!(!is_multi_value(&c.predicate));
            prop_assert!(ab.triples.iter().any(|t| {
                t.subject == c.subject
                    && t.predicate == c.predicate
                    && t.object_json == c.winning_value
            }), "expected the asserted condition to hold");
        }

        // 5. Add-wins union for multi-value predicates.
        let expected_multi: BTreeSet<ParsedTriple> = snap_a
            .triples
            .iter()
            .chain(snap_b.triples.iter())
            .filter(|t| t.subject.starts_with(app.prefix()) && is_multi_value(&t.predicate))
            .cloned()
            .collect();
        let actual_multi: BTreeSet<ParsedTriple> = ab
            .triples
            .iter()
            .filter(|t| is_multi_value(&t.predicate))
            .cloned()
            .collect();
        prop_assert_eq!(actual_multi, expected_multi);
    }

    #[test]
    fn reconcile_mixed_triples_for_checklist_satisfies_commutativity_and_filtering(
        clock_a in 0u64..4,
        clock_b in 0u64..4,
        triples_a in prop::collection::vec(mixed_triple_strategy(FlagshipApp::Checklist), 0..10),
        triples_b in prop::collection::vec(mixed_triple_strategy(FlagshipApp::Checklist), 0..10),
    ) {
        let a = ReplicaSnapshot {
            replica_id: "r1".to_owned(),
            logical_clock: clock_a,
            triples: triples_a,
        };
        let b = ReplicaSnapshot {
            replica_id: "r2".to_owned(),
            logical_clock: clock_b,
            triples: triples_b,
        };
        let ab = reconcile_app_snapshots(FlagshipApp::Checklist, &a, &b);
        let ba = reconcile_app_snapshots(FlagshipApp::Checklist, &b, &a);
        prop_assert_eq!(&ab, &ba);
        prop_assert!(
            ab.triples
                .iter()
                .all(|t| t.subject.starts_with(FlagshipApp::Checklist.prefix()))
        );
    }

    #[test]
    fn cross_app_vault_bookmark_join_binds_expected_clauses(
        ns_vault in token_strategy(),
        ns_bm in token_strategy(),
    ) {
        let vault_gid = app_graph_id(FlagshipApp::Vault, &ns_vault);
        let bm_gid = app_graph_id(FlagshipApp::Bookmarks, &ns_bm);
        let clauses = cross_app_vault_bookmark_join(vault_gid, bm_gid);

        prop_assert_eq!(clauses.len(), 2);
        prop_assert_eq!(clauses[0].graph, *vault_gid.as_bytes());
        prop_assert_eq!(&clauses[0].predicate, &Term::Const(b"links_to".to_vec()));
        prop_assert_eq!(&clauses[0].object, &Term::Var("topic".to_owned()));

        prop_assert_eq!(clauses[1].graph, *bm_gid.as_bytes());
        prop_assert_eq!(&clauses[1].predicate, &Term::Const(b"tagged".to_vec()));
        prop_assert_eq!(&clauses[1].object, &Term::Var("topic".to_owned()));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn apply_reconciled_accounts_exact_insertions_retractions_and_noop_replay(
        triples_v1 in prop::collection::vec(valid_triple_strategy(FlagshipApp::Notebook), 0..8),
        triples_v2 in prop::collection::vec(valid_triple_strategy(FlagshipApp::Notebook), 0..8),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create temp dir"));
        };
        let db_path = dir.path().join("app-graph-sync-audit.redb");
        let Ok(index) = GraphIndex::open(&db_path) else {
            return Err(TestCaseError::fail("failed to open temp GraphIndex"));
        };
        if index.rebuild(std::iter::empty()).is_err() {
            return Err(TestCaseError::fail("failed to initialize GraphIndex"));
        }

        let mut bridge = GraphLiveSubBridge::new(HostConfig {
            store_epoch: 1,
            retention: 64,
            ring_cap: 16,
        });
        let gid = app_graph_id(FlagshipApp::Notebook, "audit");
        let vis_key = [0x5Au8; 32];

        let set_v1: BTreeSet<ParsedTriple> = triples_v1.into_iter().collect();
        let set_v2: BTreeSet<ParsedTriple> = triples_v2.into_iter().collect();

        let rec_v1 = ReconciledGraph {
            triples: set_v1.iter().cloned().collect(),
            conflicts: Vec::new(),
        };
        let rec_v2 = ReconciledGraph {
            triples: set_v2.iter().cloned().collect(),
            conflicts: Vec::new(),
        };

        let Ok(r1) = apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            vis_key,
            gid,
            1,
            &[],
            &rec_v1,
        ) else {
            return Err(TestCaseError::fail("apply v1 failed"));
        };
        prop_assert_eq!(r1.retracted_count, 0);
        prop_assert_eq!(r1.asserted_count, set_v1.len());
        prop_assert_eq!(r1.indexed.len(), set_v1.len());

        // Re-applying identical state is a zero-delta no-op.
        let Ok(r1_dup) = apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            vis_key,
            gid,
            2,
            &r1.indexed,
            &rec_v1,
        ) else {
            return Err(TestCaseError::fail("replay v1 failed"));
        };
        prop_assert_eq!(r1_dup.retracted_count, 0);
        prop_assert_eq!(r1_dup.asserted_count, 0);
        prop_assert_eq!(r1_dup.indexed.len(), set_v1.len());

        // Transitioning v1 -> v2 retracts exact difference (v1 \ v2) and asserts (v2 \ v1).
        let expected_retracted = set_v1.difference(&set_v2).count();
        let expected_asserted = set_v2.difference(&set_v1).count();
        let Ok(r2) = apply_reconciled_to_index_and_bridge(
            &index,
            &mut bridge,
            vis_key,
            gid,
            3,
            &r1_dup.indexed,
            &rec_v2,
        ) else {
            return Err(TestCaseError::fail("apply v2 failed"));
        };
        prop_assert_eq!(r2.retracted_count, expected_retracted);
        prop_assert_eq!(r2.asserted_count, expected_asserted);
        prop_assert_eq!(r2.indexed.len(), set_v2.len());
    }
}
