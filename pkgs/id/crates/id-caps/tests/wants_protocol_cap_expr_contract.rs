//! Wire-contract integration and property tests for `id_caps::cap_expr`
//! (`WANTS_PROTOCOL.md` / `cap_expr.rs` expression parser, bounds & evaluator).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, EvalOutcome, MAX_EXPR_DEPTH, MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES, OptionalClause,
    ParamVal, ShortfallNode, ShortfallReason, evaluate_requirements, parse_requirements_toml,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn eval(
    doc: &CapRequirementsDoc,
    host: &CapOfferSet,
    client: &CapOfferSet,
    denied: &BTreeSet<String>,
) -> EvalOutcome {
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: host,
        client_offers: client,
        user_denied: denied,
        release_digest: "sha256:wants-protocol-cap-expr-contract",
    };
    evaluate_requirements(doc, &ctx)
}

#[test]
fn parse_requirements_toml_wrapped_standalone_and_fail_closed_errors() {
    let wrapped = r#"
[capabilities.requirements]
schema_version = 1
required = { op = "all_of", items = [{ cap = "time.now" }] }
"#;
    let standalone = r#"
schema_version = 1
required = { op = "all_of", items = [{ cap = "time.now" }] }
"#;
    assert_eq!(
        parse_requirements_toml(wrapped),
        parse_requirements_toml(standalone)
    );

    // Unsupported schema version.
    assert_eq!(
        parse_requirements_toml(
            r#"
schema_version = 2
required = { cap = "time.now" }
"#
        ),
        Err(CapExprParseError::UnsupportedSchemaVersion(2))
    );

    // Unknown operator (no `not` operator by monotonicity design).
    assert_eq!(
        parse_requirements_toml(
            r#"
schema_version = 1
required = { op = "not", items = [{ cap = "time.now" }] }
"#
        ),
        Err(CapExprParseError::UnknownOperator("not".to_owned()))
    );

    // Malformed nodes: both cap & op, neither, items on cap, params on op, op without items.
    for bad in [
        r#"schema_version = 1
required = { cap = "time.now", op = "all_of", items = [] }"#,
        r#"schema_version = 1
required = {}"#,
        r#"schema_version = 1
required = { cap = "time.now", items = [] }"#,
        r#"schema_version = 1
required = { op = "all_of", items = [], params = { a = 1 } }"#,
        r#"schema_version = 1
required = { op = "all_of" }"#,
    ] {
        assert!(matches!(
            parse_requirements_toml(bad),
            Err(CapExprParseError::MalformedNode(_))
        ));
    }

    // Unknown top-level key rejected by serde(deny_unknown_fields).
    assert!(matches!(
        parse_requirements_toml(
            r#"
schema_version = 1
required = { cap = "time.now" }
extra_key = true
"#
        ),
        Err(CapExprParseError::TomlParse(_))
    ));

    // TooManyOptionalClauses (> MAX_OPTIONAL_CLAUSES).
    let too_many_opts: Vec<OptionalClause> = (0..=MAX_OPTIONAL_CLAUSES)
        .map(|i| OptionalClause {
            id: format!("opt-{i}"),
            expr: CapExpr::atom("time.now"),
            degrade_note: None,
        })
        .collect();
    let doc_opts = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: too_many_opts,
    };
    assert_eq!(
        validate_requirements_doc(&doc_opts),
        Err(CapExprParseError::TooManyOptionalClauses {
            count: MAX_OPTIONAL_CLAUSES + 1,
            max: MAX_OPTIONAL_CLAUSES,
        })
    );

    // NodeLimitExceeded (> MAX_EXPR_NODES).
    let wide_items: Vec<CapExpr> = (0..MAX_EXPR_NODES)
        .map(|_| CapExpr::atom("time.now"))
        .collect();
    let doc_nodes = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(wide_items),
        optional: vec![],
    };
    assert_eq!(
        validate_requirements_doc(&doc_nodes),
        Err(CapExprParseError::NodeLimitExceeded {
            nodes: MAX_EXPR_NODES + 1,
            max: MAX_EXPR_NODES,
        })
    );
}

#[test]
fn fail_closed_special_names_and_empty_combinators() {
    let offers = CapOfferSet::from_names(["*", "<unknown>", "RegistryProbe", "fs.scoped"]);
    let denied = BTreeSet::new();

    for name in [
        "*",
        "<unknown>",
        "RegistryProbe",
        "fs.scoped",
        "no.such.cap",
    ] {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(name),
            optional: vec![],
        };
        assert!(matches!(
            eval(&doc, &offers, &offers, &denied),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::UnknownCapability,
                    ..
                }
            }
        ));
    }

    for empty_choice in [CapExpr::AnyOf(vec![]), CapExpr::Prefer(vec![])] {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: empty_choice,
            optional: vec![],
        };
        assert!(matches!(
            eval(&doc, &offers, &offers, &denied),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::EmptyChoice,
                    ..
                }
            }
        ));
    }
}

#[test]
fn any_of_selects_lowest_disclosure_and_prefer_selects_leftmost() {
    let both = CapOfferSet::from_names(["http.fetch", "Screen"]);
    let screen_only = CapOfferSet::from_names(["Screen"]);
    let denied = BTreeSet::new();

    // AnyOf picks pure `Screen` over high-disclosure `http.fetch` regardless of order.
    let any_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AnyOf(vec![CapExpr::atom("http.fetch"), CapExpr::atom("Screen")]),
        optional: vec![],
    };
    let any_out = eval(&any_doc, &both, &both, &denied);
    assert!(matches!(
        any_out,
        EvalOutcome::Satisfied { ref granted, .. }
            if granted.contains_key("Screen") && !granted.contains_key("http.fetch")
    ));

    // Prefer picks leftmost satisfiable (`http.fetch`), falling back to `Screen` when absent.
    let pref_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::Prefer(vec![CapExpr::atom("http.fetch"), CapExpr::atom("Screen")]),
        optional: vec![],
    };
    let pref_first = eval(&pref_doc, &both, &both, &denied);
    assert!(matches!(
        pref_first,
        EvalOutcome::Satisfied { ref granted, .. }
            if granted.contains_key("http.fetch") && !granted.contains_key("Screen")
    ));
    let pref_fallback = eval(&pref_doc, &screen_only, &both, &denied);
    assert!(matches!(
        pref_fallback,
        EvalOutcome::Satisfied { ref granted, .. }
            if granted.contains_key("Screen") && !granted.contains_key("http.fetch")
    ));
}

#[test]
fn parameter_narrowing_bounds_and_unknown_parameter_fail_closed() {
    let denied = BTreeSet::new();

    // time.tick.min_interval_ms: lower requested interval than ceiling fails closed.
    let tick_ceiling =
        CapOfferSet::new().with_param("time.tick", "min_interval_ms", ParamVal::Int(100));
    let fast_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom_with_params(
            "time.tick",
            BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(50))]),
        ),
        optional: vec![],
    };
    assert!(matches!(
        eval(&fast_doc, &tick_ceiling, &tick_ceiling, &denied),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::ParamNarrowingViolation,
                ..
            }
        }
    ));

    let slow_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom_with_params(
            "time.tick",
            BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(250))]),
        ),
        optional: vec![],
    };
    assert!(matches!(
        eval(&slow_doc, &tick_ceiling, &tick_ceiling, &denied),
        EvalOutcome::Satisfied { ref granted, .. }
            if granted
                .get("time.tick")
                .and_then(|g| g.params.get("min_interval_ms"))
                == Some(&ParamVal::Int(250))
    ));

    // http.fetch.allow: host outside ceiling fails closed; host inside ceiling succeeds.
    let http_ceiling = CapOfferSet::new().with_param(
        "http.fetch",
        "allow",
        ParamVal::StrList(vec!["api.example.com:443".to_owned()]),
    );
    let bad_host_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom_with_params(
            "http.fetch",
            BTreeMap::from([(
                "allow".to_owned(),
                ParamVal::StrList(vec!["evil.example.net:443".to_owned()]),
            )]),
        ),
        optional: vec![],
    };
    assert!(matches!(
        eval(&bad_host_doc, &http_ceiling, &http_ceiling, &denied),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::ParamNarrowingViolation,
                ..
            }
        }
    ));

    // Unknown parameter on chat.say fails closed with UnknownParameter.
    let chat_offers = CapOfferSet::from_names(["chat.say"]);
    let bad_param_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom_with_params(
            "chat.say",
            BTreeMap::from([("unknown_key".to_owned(), ParamVal::Bool(true))]),
        ),
        optional: vec![],
    };
    assert!(matches!(
        eval(&bad_param_doc, &chat_offers, &chat_offers, &denied),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::UnknownParameter,
                ..
            }
        }
    ));
}

#[test]
fn optional_degradation_and_agreement_digest_sensitivity() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("time.now"),
        optional: vec![OptionalClause {
            id: "opt-kv".to_owned(),
            expr: CapExpr::atom("kv.get"),
            degrade_note: Some("Stateless mode.".to_owned()),
        }],
    };
    let denied = BTreeSet::new();
    let minimal = CapOfferSet::from_names(["time.now"]);
    let full = CapOfferSet::from_names(["time.now", "kv.get"]);

    let degraded = eval(&doc, &minimal, &minimal, &denied);
    let undegraded = eval(&doc, &full, &full, &denied);

    assert!(degraded.is_satisfied());
    assert!(degraded.is_degraded());
    assert!(undegraded.is_satisfied());
    assert!(!undegraded.is_degraded());
    assert_ne!(
        degraded.agreement_digest_hex(),
        undegraded.agreement_digest_hex()
    );
}

const SAMPLE_CAPS: [&str; 5] = ["Screen", "Key", "time.now", "chat.say", "kv.get"];

fn offers_from_mask(mask: u8) -> CapOfferSet {
    let mut set = CapOfferSet::new();
    for (idx, cap) in SAMPLE_CAPS.iter().enumerate() {
        if (mask & (1_u8 << idx)) != 0 {
            set.insert(*cap);
        }
    }
    set
}

proptest! {
    #[test]
    fn prop_monotonicity_widening_offers_preserves_satisfaction(
        base_mask in 0_u8..32,
        extra_mask in 0_u8..32,
        req_a in 0_usize..5,
        req_b in 0_usize..5,
        req_c in 0_usize..5,
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![
                CapExpr::atom(SAMPLE_CAPS[req_a]),
                CapExpr::AnyOf(vec![
                    CapExpr::atom(SAMPLE_CAPS[req_b]),
                    CapExpr::atom(SAMPLE_CAPS[req_c]),
                ]),
            ]),
            optional: vec![],
        };
        let denied = BTreeSet::new();
        let base_offers = offers_from_mask(base_mask);
        let widened_offers = offers_from_mask(base_mask | extra_mask);

        if eval(&doc, &base_offers, &base_offers, &denied).is_satisfied() {
            prop_assert!(eval(&doc, &widened_offers, &widened_offers, &denied).is_satisfied());
        }
    }

    #[test]
    fn prop_time_tick_min_interval_narrowing_exact_threshold(
        ceiling_ms in 1_i64..=10_000,
        req_ms in 1_i64..=10_000,
    ) {
        let offers = CapOfferSet::new().with_param(
            "time.tick",
            "min_interval_ms",
            ParamVal::Int(ceiling_ms),
        );
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom_with_params(
                "time.tick",
                BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(req_ms))]),
            ),
            optional: vec![],
        };
        let out = eval(&doc, &offers, &offers, &BTreeSet::new());
        prop_assert_eq!(out.is_satisfied(), req_ms >= ceiling_ms);
    }

    #[test]
    fn prop_depth_bound_matches_validate_requirements_doc(
        target_depth in 1_usize..=(MAX_EXPR_DEPTH + 4),
    ) {
        let mut expr = CapExpr::atom("time.now");
        for _ in 1..target_depth {
            expr = CapExpr::AllOf(vec![expr]);
        }
        prop_assert_eq!(expr.depth(), target_depth);
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: vec![],
        };
        let res = validate_requirements_doc(&doc);
        if target_depth <= MAX_EXPR_DEPTH {
            prop_assert_eq!(res, Ok(()));
        } else {
            prop_assert_eq!(
                res,
                Err(CapExprParseError::DepthLimitExceeded {
                    depth: MAX_EXPR_DEPTH + 1,
                    max: MAX_EXPR_DEPTH,
                })
            );
        }
    }
}
