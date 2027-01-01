//! Integration tests for `id_caps::cap_expr` (IDEA-0446 / IDEA-0534).
//!
//! Verifies `ParamVal` accessors, `CapExpr` tree metrics, `CapOfferSet`
//! construction, `validate_requirements_doc` bounds, fail-closed evaluation
//! outcomes, optional-clause degradation, and deterministic agreement digests.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, EvalOutcome, MAX_EXPR_DEPTH, OptionalClause, ParamVal, ShortfallNode,
    ShortfallReason, collect_referenced_caps, evaluate_requirements, validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required,
        optional,
    }
}

#[test]
fn param_val_accessors_and_type_names() {
    let s = ParamVal::Str("https://example.com".to_string());
    assert_eq!(s.as_str(), Some("https://example.com"));
    assert_eq!(s.as_i64(), None);
    assert_eq!(s.as_bool(), None);
    assert_eq!(s.as_str_list(), None);
    assert_eq!(s.type_name(), "string");

    let n = ParamVal::Int(42);
    assert_eq!(n.as_i64(), Some(42));
    assert_eq!(n.as_str(), None);
    assert_eq!(n.type_name(), "integer");

    let b = ParamVal::Bool(true);
    assert_eq!(b.as_bool(), Some(true));
    assert_eq!(b.type_name(), "boolean");

    let list = ParamVal::StrList(vec!["a".to_string(), "b".to_string()]);
    assert_eq!(
        list.as_str_list(),
        Some(&["a".to_string(), "b".to_string()][..])
    );
    assert_eq!(list.type_name(), "string_list");
}

#[test]
fn cap_expr_tree_metrics_and_referenced_caps() {
    let empty_all = CapExpr::AllOf(Vec::new());
    assert!(empty_all.is_trivial());
    assert!(!empty_all.is_atom());
    assert_eq!(empty_all.depth(), 1);
    assert_eq!(empty_all.node_count(), 1);
    assert!(empty_all.referenced_caps().is_empty());

    let atom = CapExpr::atom("RocCap");
    assert!(atom.is_atom());
    assert!(!atom.is_trivial());
    assert_eq!(atom.depth(), 1);
    assert_eq!(atom.node_count(), 1);

    let tree = CapExpr::AllOf(vec![
        CapExpr::atom("records.read"),
        CapExpr::Prefer(vec![CapExpr::atom("RocCap"), CapExpr::atom("records.read")]),
    ]);
    assert_eq!(tree.depth(), 3);
    assert_eq!(tree.node_count(), 5);
    assert_eq!(
        tree.referenced_caps(),
        BTreeSet::from(["RocCap", "records.read"])
    );
    assert_eq!(
        collect_referenced_caps(&tree),
        BTreeSet::from(["RocCap".to_string(), "records.read".to_string()])
    );
}

#[test]
fn cap_offer_set_insertion_and_param_ceilings() {
    let mut offers = CapOfferSet::from_names(["RocCap"]);
    offers.insert("records.read");
    let offers = offers.with_param("records.read", "limit", ParamVal::Int(100));

    assert!(offers.contains("RocCap"));
    assert!(offers.contains("records.read"));
    assert!(!offers.contains("nonexistent"));
    assert_eq!(
        offers
            .params_for("records.read")
            .and_then(|m| m.get("limit")),
        Some(&ParamVal::Int(100))
    );
}

#[test]
fn validate_requirements_doc_rejects_bad_version_duplicate_ids_and_deep_trees() {
    let bad_ver = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    assert_eq!(
        validate_requirements_doc(&bad_ver),
        Err(CapExprParseError::UnsupportedSchemaVersion(
            CAP_EXPR_SCHEMA_VERSION + 1
        ))
    );

    let dup_opt = doc(
        CapExpr::AllOf(Vec::new()),
        vec![
            OptionalClause {
                id: "sync".to_string(),
                expr: CapExpr::atom("records.read"),
                degrade_note: None,
            },
            OptionalClause {
                id: "sync".to_string(),
                expr: CapExpr::atom("RocCap"),
                degrade_note: None,
            },
        ],
    );
    assert_eq!(
        validate_requirements_doc(&dup_opt),
        Err(CapExprParseError::DuplicateOptionalId("sync".to_string()))
    );

    // Build a chain exceeding MAX_EXPR_DEPTH.
    let mut deep = CapExpr::atom("RocCap");
    for _ in 0..MAX_EXPR_DEPTH {
        deep = CapExpr::AllOf(vec![deep]);
    }
    let deep_doc = doc(deep, Vec::new());
    assert!(matches!(
        validate_requirements_doc(&deep_doc),
        Err(CapExprParseError::DepthLimitExceeded { max, .. }) if max == MAX_EXPR_DEPTH
    ));
}

#[test]
fn evaluate_fail_closed_unknown_wildcard_probe_and_empty_choices() {
    let offers = CapOfferSet::from_names(["*", "<unknown>", "RegistryProbe", "NoSuchCap"]);
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:test-release",
    };

    for bad_name in ["*", "<unknown>", "RegistryProbe", "NoSuchCap"] {
        let outcome = evaluate_requirements(&doc(CapExpr::atom(bad_name), Vec::new()), &ctx);
        assert!(
            matches!(
                outcome,
                EvalOutcome::Unsatisfied {
                    shortfall: ShortfallNode::Atom {
                        reason: ShortfallReason::UnknownCapability,
                        ..
                    }
                }
            ),
            "expected UnknownCapability for {bad_name}, got {outcome:?}"
        );
    }

    let empty_any = evaluate_requirements(&doc(CapExpr::AnyOf(Vec::new()), Vec::new()), &ctx);
    assert!(!empty_any.is_satisfied());

    let empty_prefer = evaluate_requirements(&doc(CapExpr::Prefer(Vec::new()), Vec::new()), &ctx);
    assert!(!empty_prefer.is_satisfied());
}

#[test]
fn evaluate_host_client_user_denial_and_prefer_fallback() {
    let host = CapOfferSet::from_names(["RocCap", "records.read"]);
    let client_only_roc = CapOfferSet::from_names(["RocCap"]);
    let empty_denied = BTreeSet::new();

    // Missing from client fails with NotOfferedByClient.
    let ctx_client_missing = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &host,
        client_offers: &client_only_roc,
        user_denied: &empty_denied,
        release_digest: "sha256:r1",
    };
    let res = evaluate_requirements(
        &doc(CapExpr::atom("records.read"), Vec::new()),
        &ctx_client_missing,
    );
    assert!(matches!(
        res,
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::NotOfferedByClient,
                ..
            }
        }
    ));

    // Missing from host fails with NotOfferedByHost.
    let ctx_host_missing = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &client_only_roc,
        client_offers: &host,
        user_denied: &empty_denied,
        release_digest: "sha256:r1",
    };
    let res = evaluate_requirements(
        &doc(CapExpr::atom("records.read"), Vec::new()),
        &ctx_host_missing,
    );
    assert!(matches!(
        res,
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::NotOfferedByHost,
                ..
            }
        }
    ));

    // Explicit user denial causes Prefer to fall back to the second branch.
    let user_denied = BTreeSet::from(["records.read".to_string()]);
    let ctx_denied = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &host,
        client_offers: &host,
        user_denied: &user_denied,
        release_digest: "sha256:r1",
    };
    let denied_direct =
        evaluate_requirements(&doc(CapExpr::atom("records.read"), Vec::new()), &ctx_denied);
    assert!(matches!(
        denied_direct,
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::DeniedByUser,
                ..
            }
        }
    ));

    let prefer_doc = doc(
        CapExpr::Prefer(vec![CapExpr::atom("records.read"), CapExpr::atom("RocCap")]),
        Vec::new(),
    );
    match evaluate_requirements(&prefer_doc, &ctx_denied) {
        EvalOutcome::Satisfied { granted, .. } => {
            assert!(granted.contains_key("RocCap"));
            assert!(!granted.contains_key("records.read"));
        }
        other => {
            assert!(false, "expected Prefer fallback to RocCap, got {other:?}");
        }
    }
}

#[test]
fn optional_clause_degradation_and_deterministic_agreement_digest() {
    let host = CapOfferSet::from_names(["RocCap", "records.read"]);
    let client = CapOfferSet::from_names(["RocCap"]);
    let denied = BTreeSet::new();

    let req_doc = doc(
        CapExpr::AllOf(vec![CapExpr::atom("RocCap")]),
        vec![OptionalClause {
            id: "read-history".to_string(),
            expr: CapExpr::atom_with_params("records.read", BTreeMap::new()),
            degrade_note: Some("History view disabled".to_string()),
        }],
    );

    let ctx_a = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &host,
        client_offers: &client,
        user_denied: &denied,
        release_digest: "sha256:release-v1",
    };
    let ctx_b = EvalContext {
        release_digest: "sha256:release-v2",
        ..ctx_a.clone()
    };

    let out_1 = evaluate_requirements(&req_doc, &ctx_a);
    let out_2 = evaluate_requirements(&req_doc, &ctx_a);
    let out_diff = evaluate_requirements(&req_doc, &ctx_b);

    match (out_1, out_2, out_diff) {
        (
            EvalOutcome::Satisfied {
                granted: g1,
                optional_status: opt1,
                agreement_digest: d1,
            },
            EvalOutcome::Satisfied {
                agreement_digest: d2,
                ..
            },
            EvalOutcome::Satisfied {
                agreement_digest: d3,
                ..
            },
        ) => {
            assert!(g1.contains_key("RocCap"));
            assert!(!g1.contains_key("records.read"));
            assert_eq!(opt1.len(), 1);
            assert_eq!(opt1[0].id, "read-history");
            assert!(!opt1[0].granted);
            assert!(opt1[0].shortfall.is_some());
            assert_eq!(
                opt1[0].degrade_note.as_deref(),
                Some("History view disabled")
            );
            assert_eq!(d1, d2);
            assert_ne!(d1, d3);
        }
        other => {
            assert!(false, "expected Satisfied outcomes, got {other:?}");
        }
    }
}
