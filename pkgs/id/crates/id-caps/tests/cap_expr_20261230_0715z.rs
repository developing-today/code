//! Integration tests for `id_caps::cap_expr` monotonic capability-requirement
//! AST metrics, structural validation, and fail-closed evaluation (Refs #5999).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, EvalOutcome, MAX_EXPR_DEPTH, MAX_OPTIONAL_CLAUSES, OptionalClause, ParamVal,
    ShortfallNode, ShortfallReason, collect_referenced_caps, evaluate_requirements,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn param_val_accessors_and_type_names_match_variants() {
    let s = ParamVal::Str(String::from("https://example.com"));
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

    let list = ParamVal::StrList(vec![String::from("a"), String::from("b")]);
    assert_eq!(list.as_str_list().map(<[String]>::len), Some(2));
    assert_eq!(list.type_name(), "string_list");
}

#[test]
fn cap_expr_ast_depth_node_count_trivial_and_referenced_caps() {
    let trivial = CapExpr::AllOf(Vec::new());
    assert!(trivial.is_trivial());
    assert!(!trivial.is_atom());
    assert_eq!(trivial.depth(), 1);
    assert_eq!(trivial.node_count(), 1);
    assert!(trivial.referenced_caps().is_empty());

    let leaf = CapExpr::atom("ChatRead");
    assert!(leaf.is_atom());
    assert!(!leaf.is_trivial());
    assert_eq!(leaf.depth(), 1);
    assert_eq!(leaf.node_count(), 1);

    let tree = CapExpr::AllOf(vec![
        CapExpr::atom("WorldStorage"),
        CapExpr::Prefer(vec![
            CapExpr::atom("ChatWrite"),
            CapExpr::AnyOf(vec![
                CapExpr::atom("ChatRead"),
                CapExpr::atom("WorldStorage"),
            ]),
        ]),
    ]);
    assert_eq!(tree.depth(), 4);
    assert_eq!(tree.node_count(), 7);

    let refs = tree.referenced_caps();
    let expected: BTreeSet<&str> = ["ChatRead", "ChatWrite", "WorldStorage"]
        .into_iter()
        .collect();
    assert_eq!(refs, expected);

    let owned_refs = collect_referenced_caps(&tree);
    assert_eq!(owned_refs.len(), 3);
    assert!(owned_refs.contains("ChatRead"));
}

#[test]
fn validate_requirements_doc_rejects_bad_schema_duplicate_optional_and_bounds() {
    let bad_schema = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    assert_eq!(
        validate_requirements_doc(&bad_schema),
        Err(CapExprParseError::UnsupportedSchemaVersion(
            CAP_EXPR_SCHEMA_VERSION + 1,
        ))
    );

    let dup_optional = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![
            OptionalClause {
                id: String::from("opt-audio"),
                expr: CapExpr::AllOf(Vec::new()),
                degrade_note: None,
            },
            OptionalClause {
                id: String::from("opt-audio"),
                expr: CapExpr::AllOf(Vec::new()),
                degrade_note: Some(String::from("muted")),
            },
        ],
    };
    assert_eq!(
        validate_requirements_doc(&dup_optional),
        Err(CapExprParseError::DuplicateOptionalId(String::from(
            "opt-audio"
        )))
    );

    let too_many_optional = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: (0..=MAX_OPTIONAL_CLAUSES)
            .map(|i| OptionalClause {
                id: format!("opt-{i}"),
                expr: CapExpr::AllOf(Vec::new()),
                degrade_note: None,
            })
            .collect(),
    };
    assert_eq!(
        validate_requirements_doc(&too_many_optional),
        Err(CapExprParseError::TooManyOptionalClauses {
            count: MAX_OPTIONAL_CLAUSES + 1,
            max: MAX_OPTIONAL_CLAUSES,
        })
    );

    let mut deep = CapExpr::atom("ChatRead");
    for _ in 0..MAX_EXPR_DEPTH {
        deep = CapExpr::AllOf(vec![deep]);
    }
    let deep_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: deep,
        optional: Vec::new(),
    };
    assert_eq!(
        validate_requirements_doc(&deep_doc),
        Err(CapExprParseError::DepthLimitExceeded {
            depth: MAX_EXPR_DEPTH + 1,
            max: MAX_EXPR_DEPTH,
        })
    );
}

#[test]
fn evaluate_requirements_fails_closed_on_empty_choices_and_unknown_or_probe_caps() {
    let empty_offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest: "sha256:lane-a-0715z",
    };

    for expr in [CapExpr::AnyOf(Vec::new()), CapExpr::Prefer(Vec::new())] {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        assert!(!outcome.is_satisfied());
        assert_eq!(outcome.agreement_digest_hex(), None);
        assert!(!outcome.is_degraded());
        assert!(matches!(
            outcome,
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::EmptyChoice,
                    ..
                }
            }
        ));
    }

    for forbidden in ["*", "<unknown>", "RegistryProbe", "NoSuchCap20261230"] {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(forbidden),
            optional: Vec::new(),
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        assert!(matches!(
            outcome,
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::UnknownCapability,
                    ..
                }
            }
        ));
    }
}

#[test]
fn evaluate_requirements_handles_trivial_pure_app_and_optional_degradation() {
    let empty_offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest: "sha256:pure-roc-app",
    };

    let pure_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    let pure_outcome = evaluate_requirements(&pure_doc, &ctx);
    assert!(pure_outcome.is_satisfied());
    assert!(!pure_outcome.is_degraded());
    assert_eq!(
        pure_outcome.agreement_digest_hex().map(|h| h.len()),
        Some(64)
    );

    let degraded_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![OptionalClause {
            id: String::from("optional-probe"),
            expr: CapExpr::atom_with_params("RegistryProbe", BTreeMap::new()),
            degrade_note: Some(String::from("falls back to offline mode")),
        }],
    };
    let degraded_outcome = evaluate_requirements(&degraded_doc, &ctx);
    assert!(degraded_outcome.is_satisfied());
    assert!(degraded_outcome.is_degraded());
}
