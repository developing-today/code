//! Pass 7 property-based integration tests for `id_store::app_graph_sync`
//! (`app_graph_id`, `parse_app_graph_records`, `reconcile_app_snapshots`
//! commutativity, multi-value add-wins union, scalar conflict emission, and
//! validation error paths).

use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, ParsedTriple,
    ReplicaSnapshot, app_graph_id, parse_app_graph_records, reconcile_app_snapshots,
};
use proptest::prelude::*;

fn arb_app() -> impl Strategy<Value = FlagshipApp> {
    prop::sample::select(FlagshipApp::ALL.to_vec())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `app_graph_id` is deterministic and injective across distinct
    /// `(FlagshipApp, namespace)` pairs.
    #[test]
    fn prop_app_graph_id_deterministic_and_distinct(
        ns_a in "[a-z0-9_-]{1,20}",
        ns_b in "[a-z0-9_-]{1,20}",
    ) {
        for app in FlagshipApp::ALL {
            prop_assert_eq!(app_graph_id(app, &ns_a), app_graph_id(app, &ns_a));
            if ns_a != ns_b {
                prop_assert_ne!(app_graph_id(app, &ns_a), app_graph_id(app, &ns_b));
            }
        }
        // Distinct apps in the same namespace produce distinct LogicalGraphIds.
        for (i, &app_a) in FlagshipApp::ALL.iter().enumerate() {
            for &app_b in FlagshipApp::ALL.iter().skip(i + 1) {
                prop_assert_ne!(app_graph_id(app_a, &ns_a), app_graph_id(app_b, &ns_a));
            }
        }
    }

    /// `parse_app_graph_records` canonicalizes valid TSV lines (sorted,
    /// deduplicated, canonical JSON) and is invariant to input line permutation
    /// and empty/marker inputs.
    #[test]
    fn prop_parse_records_canonical_and_order_invariant(
        app in arb_app(),
        items in proptest::collection::vec(
            ("[a-z0-9:_-]{1,12}", "[a-z_]{1,10}", any::<i32>()),
            1..=8,
        ),
    ) {
        prop_assert_eq!(
            parse_app_graph_records(app, "")
                .map_err(|e| TestCaseError::fail(format!("empty: {e}")))?,
            Vec::new()
        );
        prop_assert_eq!(
            parse_app_graph_records(app, "  GRAPH_EXPORT empty \n")
                .map_err(|e| TestCaseError::fail(format!("marker: {e}")))?,
            Vec::new()
        );

        let prefix = app.prefix();
        let lines: Vec<String> = items
            .iter()
            .map(|(s, p, v)| format!("{prefix}{s}\t{p}\t{v}"))
            .collect();
        let forward = lines.join("\n");
        let mut rev = lines;
        rev.reverse();
        let backward = rev.join("\n");

        let parsed_fwd = parse_app_graph_records(app, &forward)
            .map_err(|e| TestCaseError::fail(format!("parse fwd: {e}")))?;
        let parsed_bwd = parse_app_graph_records(app, &backward)
            .map_err(|e| TestCaseError::fail(format!("parse bwd: {e}")))?;
        prop_assert_eq!(parsed_fwd.clone(), parsed_bwd);

        // Canonical output is strictly sorted and deduplicated.
        for pair in parsed_fwd.windows(2) {
            prop_assert!(pair[0] < pair[1]);
        }
    }

    /// `parse_app_graph_records` rejects wrong-prefix subjects, bad field counts,
    /// empty fields, control characters, invalid JSON, and over-long lines.
    #[test]
    fn prop_parse_records_validation_errors(
        app in arb_app(),
        suffix in "[a-z0-9]{1,8}",
    ) {
        let prefix = app.prefix();

        let bad_fields = format!("{prefix}{suffix}\tonly_two");
        let bad_fields_is_bad_count = matches!(
            parse_app_graph_records(app, &bad_fields),
            Err(AppGraphSyncError::BadFieldCount { line: 1 })
        );
        prop_assert!(bad_fields_is_bad_count);

        let empty_pred = format!("{prefix}{suffix}\t\t1");
        let empty_pred_is_empty_field = matches!(
            parse_app_graph_records(app, &empty_pred),
            Err(AppGraphSyncError::EmptyField { line: 1 })
        );
        prop_assert!(empty_pred_is_empty_field);

        let ctrl = format!("{prefix}{suffix}\tp\t\"\x07\"");
        let ctrl_is_control_char = matches!(
            parse_app_graph_records(app, &ctrl),
            Err(AppGraphSyncError::ControlChar { line: 1 })
        );
        prop_assert!(ctrl_is_control_char);

        let wrong_ns = format!("id.other/v1:{suffix}\tp\t1");
        let wrong_ns_is_mismatch = matches!(
            parse_app_graph_records(app, &wrong_ns),
            Err(AppGraphSyncError::NamespaceMismatch { .. })
        );
        prop_assert!(wrong_ns_is_mismatch);

        let bad_json = format!("{prefix}{suffix}\tp\t{{not_json");
        let bad_json_is_invalid = matches!(
            parse_app_graph_records(app, &bad_json),
            Err(AppGraphSyncError::InvalidJson { line: 1, .. })
        );
        prop_assert!(bad_json_is_invalid);

        let huge_val = "x".repeat(MAX_LINE_BYTES + 1);
        let too_long = format!("{prefix}{suffix}\tp\t\"{huge_val}\"");
        let too_long_is_line_too_long = matches!(
            parse_app_graph_records(app, &too_long),
            Err(AppGraphSyncError::LineTooLong { line: 1 })
        );
        prop_assert!(too_long_is_line_too_long);
    }

    /// `reconcile_app_snapshots` is commutative (`reconcile(A, B) == reconcile(B, A)`),
    /// merges multi-value predicates (`tagged`, `links_to`, `depends_on`) without
    /// conflicts, and emits a `ConflictRecord` + `CONFLICT_PREDICATE` triple when
    /// two replicas write distinct scalar values to the same `(subject, predicate)`.
    #[test]
    fn prop_reconcile_commutativity_multivalue_and_scalar_conflict(
        app in arb_app(),
        clock_a in 1u64..=100u64,
        clock_b in 1u64..=100u64,
        val_a in 0i32..=50i32,
        val_b in 51i32..=100i32,
        tag_a in "[a-z]{1,6}",
        tag_b in "[a-z]{1,6}",
    ) {
        let prefix = app.prefix();
        let subj = format!("{prefix}item:1");

        let snap_a = ReplicaSnapshot {
            replica_id: "dev-a".to_owned(),
            logical_clock: clock_a,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_owned(),
                    object_json: val_a.to_string(),
                },
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: format!("\"{tag_a}\""),
                },
            ],
        };
        let snap_b = ReplicaSnapshot {
            replica_id: "dev-b".to_owned(),
            logical_clock: clock_b,
            triples: vec![
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "title".to_owned(),
                    object_json: val_b.to_string(),
                },
                ParsedTriple {
                    subject: subj.clone(),
                    predicate: "tagged".to_owned(),
                    object_json: format!("\"{tag_b}\""),
                },
            ],
        };

        let ab = reconcile_app_snapshots(app, &snap_a, &snap_b);
        let ba = reconcile_app_snapshots(app, &snap_b, &snap_a);
        prop_assert_eq!(ab.clone(), ba);

        // Distinct scalar values must emit exactly one conflict record + conflict triple.
        prop_assert_eq!(ab.conflicts.len(), 1);
        prop_assert!(
            ab.triples
                .iter()
                .any(|t| t.predicate == CONFLICT_PREDICATE)
        );
        // Both multi-value tags survive add-wins merge.
        let tag_a_json = format!("\"{tag_a}\"");
        let tag_b_json = format!("\"{tag_b}\"");
        prop_assert!(
            ab.triples
                .iter()
                .any(|t| t.predicate == "tagged" && t.object_json == tag_a_json)
        );
        prop_assert!(
            ab.triples
                .iter()
                .any(|t| t.predicate == "tagged" && t.object_json == tag_b_json)
        );
    }
}
