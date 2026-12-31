//! Property-based tests for `id_caps::cap_expr` (`ParamVal`, `CapExpr`,
//! `CapRequirementsDoc`, `validate_requirements_doc`, `parse_requirements_toml`,
//! and monotonic `evaluate_requirements`; Refs #21498, #21539).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, MAX_EXPR_DEPTH, MAX_OPTIONAL_CLAUSES, OptionalClause, ParamVal,
    collect_referenced_caps, evaluate_requirements, parse_requirements_toml,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CAPS: [&str; 4] = ["http.fetch", "fs.sandbox.write", "chat.say", "kv.get"];

fn arb_known_cap() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("http.fetch"),
        Just("fs.sandbox.write"),
        Just("chat.say"),
        Just("kv.get"),
    ]
}

fn arb_param_val() -> impl Strategy<Value = ParamVal> {
    prop_oneof![
        "[a-zA-Z0-9._-]{0,16}".prop_map(ParamVal::Str),
        any::<i64>().prop_map(ParamVal::Int),
        any::<bool>().prop_map(ParamVal::Bool),
        prop::collection::vec("[a-zA-Z0-9._-]{0,12}", 0..=4).prop_map(ParamVal::StrList),
    ]
}

fn arb_cap_expr() -> impl Strategy<Value = CapExpr> {
    let leaf = arb_known_cap().prop_map(CapExpr::atom);
    leaf.prop_recursive(3, 16, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=3).prop_map(CapExpr::AllOf),
            prop::collection::vec(inner.clone(), 1..=3).prop_map(CapExpr::AnyOf),
            prop::collection::vec(inner, 1..=3).prop_map(CapExpr::Prefer),
        ]
    })
}

fn offer_set_from_mask(mask: u8) -> CapOfferSet {
    let mut set = CapOfferSet::new();
    for (idx, cap) in KNOWN_CAPS.iter().enumerate() {
        if (mask & (1u8 << idx)) != 0 {
            set.insert(*cap);
        }
    }
    set
}

proptest! {
    #[test]
    fn param_val_serde_roundtrip_and_accessors_are_consistent(val in arb_param_val()) {
        let encoded = serde_json::to_string(&val);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<ParamVal, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(val.clone()));
        }
        match &val {
            ParamVal::Str(s) => {
                prop_assert_eq!(val.as_str(), Some(s.as_str()));
                prop_assert_eq!(val.as_i64(), None);
                prop_assert_eq!(val.as_bool(), None);
                prop_assert_eq!(val.as_str_list(), None);
                prop_assert_eq!(val.type_name(), "string");
            }
            ParamVal::Int(n) => {
                prop_assert_eq!(val.as_i64(), Some(*n));
                prop_assert_eq!(val.as_str(), None);
                prop_assert_eq!(val.type_name(), "integer");
            }
            ParamVal::Bool(b) => {
                prop_assert_eq!(val.as_bool(), Some(*b));
                prop_assert_eq!(val.as_str(), None);
                prop_assert_eq!(val.type_name(), "boolean");
            }
            ParamVal::StrList(items) => {
                prop_assert_eq!(val.as_str_list(), Some(items.as_slice()));
                prop_assert_eq!(val.as_str(), None);
                prop_assert_eq!(val.type_name(), "string_list");
            }
        }
    }

    #[test]
    fn widening_offer_sets_is_monotone_and_never_breaks_satisfaction(
        expr in arb_cap_expr(),
        base_mask in 0u8..16u8,
        extra_mask in 0u8..16u8,
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        let denied = BTreeSet::new();
        let base_offers = offer_set_from_mask(base_mask);
        let wide_offers = offer_set_from_mask(base_mask | extra_mask);

        let base_ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &base_offers,
            client_offers: &base_offers,
            user_denied: &denied,
            release_digest: "sha256:cap-expr-mono",
        };
        let wide_ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &wide_offers,
            client_offers: &wide_offers,
            user_denied: &denied,
            release_digest: "sha256:cap-expr-mono",
        };

        let base_out = evaluate_requirements(&doc, &base_ctx);
        let wide_out = evaluate_requirements(&doc, &wide_ctx);

        if base_out.is_satisfied() {
            prop_assert!(
                wide_out.is_satisfied(),
                "widening offers must never break an already satisfied CapExpr"
            );
        }
    }

    #[test]
    fn evaluation_is_deterministic_and_referenced_caps_helpers_agree(
        expr in arb_cap_expr(),
        mask in 0u8..16u8,
    ) {
        let expected_caps: BTreeSet<String> = expr
            .referenced_caps()
            .into_iter()
            .map(String::from)
            .collect();
        prop_assert_eq!(collect_referenced_caps(&expr), expected_caps);
        prop_assert!(expr.depth() >= 1);
        prop_assert!(expr.node_count() >= 1);

        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: expr,
            optional: Vec::new(),
        };
        let offers = offer_set_from_mask(mask);
        let denied = BTreeSet::new();
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:cap-expr-det",
        };
        let first = evaluate_requirements(&doc, &ctx);
        let second = evaluate_requirements(&doc, &ctx);
        prop_assert_eq!(first.is_satisfied(), second.is_satisfied());
        prop_assert_eq!(first.agreement_digest_hex(), second.agreement_digest_hex());
    }

    #[test]
    fn unknown_wildcard_and_test_probe_capabilities_always_fail_closed(
        suffix in "[a-z0-9_]{1,12}",
    ) {
        let unknown_name = format!("unknown.{suffix}");
        for bad_cap in [unknown_name.as_str(), "*", "<unknown>", "RegistryProbe"] {
            let doc = CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom(bad_cap),
                optional: Vec::new(),
            };
            let offers = CapOfferSet::from_names([bad_cap]);
            let denied = BTreeSet::new();
            let ctx = EvalContext {
                registry: &PROVIDER_REGISTRY,
                host_ceiling: &offers,
                client_offers: &offers,
                user_denied: &denied,
                release_digest: "sha256:cap-expr-fail-closed",
            };
            let outcome = evaluate_requirements(&doc, &ctx);
            prop_assert!(
                !outcome.is_satisfied(),
                "unregistered or forbidden capability `{bad_cap}` must fail closed"
            );
        }
    }

    #[test]
    fn user_denial_blocks_required_atom_even_when_offered_by_host_and_client(
        cap in arb_known_cap(),
    ) {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom(cap),
            optional: Vec::new(),
        };
        let offers = CapOfferSet::from_names([cap]);
        let mut denied = BTreeSet::new();
        denied.insert(String::from(cap));
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: &offers,
            client_offers: &offers,
            user_denied: &denied,
            release_digest: "sha256:cap-expr-denied",
        };
        let outcome = evaluate_requirements(&doc, &ctx);
        prop_assert!(!outcome.is_satisfied());
    }
}

#[test]
fn combinator_empty_rules_and_structural_dos_bounds() {
    let empty_offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &denied,
        release_digest: "sha256:cap-expr-bounds",
    };

    // Empty AllOf is trivially satisfied; empty AnyOf and Prefer fail closed
    let all_empty = CapExpr::AllOf(Vec::new());
    assert!(all_empty.is_trivial());
    assert!(!all_empty.is_atom());
    let doc_trivial = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: all_empty,
        optional: Vec::new(),
    };
    assert!(evaluate_requirements(&doc_trivial, &ctx).is_satisfied());

    for empty_choice in [CapExpr::AnyOf(Vec::new()), CapExpr::Prefer(Vec::new())] {
        let doc = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: empty_choice,
            optional: Vec::new(),
        };
        assert!(!evaluate_requirements(&doc, &ctx).is_satisfied());
    }

    // Schema version mismatch
    let bad_ver = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION + 1,
        required: CapExpr::AllOf(Vec::new()),
        optional: Vec::new(),
    };
    assert!(matches!(
        validate_requirements_doc(&bad_ver),
        Err(CapExprParseError::UnsupportedSchemaVersion(_))
    ));

    // Depth bound: MAX_EXPR_DEPTH passes, MAX_EXPR_DEPTH + 1 fails
    let mut at_limit = CapExpr::atom("http.fetch");
    for _ in 1..MAX_EXPR_DEPTH {
        at_limit = CapExpr::AllOf(vec![at_limit]);
    }
    assert_eq!(at_limit.depth(), MAX_EXPR_DEPTH);
    let doc_at_limit = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: at_limit.clone(),
        optional: Vec::new(),
    };
    assert!(validate_requirements_doc(&doc_at_limit).is_ok());

    let over_limit = CapExpr::AllOf(vec![at_limit]);
    let doc_over_limit = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: over_limit,
        optional: Vec::new(),
    };
    assert!(matches!(
        validate_requirements_doc(&doc_over_limit),
        Err(CapExprParseError::DepthLimitExceeded { .. })
    ));

    // Too many optional clauses
    let too_many: Vec<OptionalClause> = (0..=MAX_OPTIONAL_CLAUSES)
        .map(|i| OptionalClause {
            id: format!("opt-{i}"),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: None,
        })
        .collect();
    let doc_too_many = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: too_many,
    };
    assert!(matches!(
        validate_requirements_doc(&doc_too_many),
        Err(CapExprParseError::TooManyOptionalClauses { .. })
    ));

    // Duplicate optional clause ID
    let doc_dup = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![
            OptionalClause {
                id: String::from("dup"),
                expr: CapExpr::atom("http.fetch"),
                degrade_note: None,
            },
            OptionalClause {
                id: String::from("dup"),
                expr: CapExpr::atom("kv.get"),
                degrade_note: None,
            },
        ],
    };
    assert!(matches!(
        validate_requirements_doc(&doc_dup),
        Err(CapExprParseError::DuplicateOptionalId(_))
    ));

    // Unknown operator rejected in TOML
    let bad_toml = r#"
schema_version = 1
required = { op = "not", items = [{ cap = "http.fetch" }] }
"#;
    assert!(matches!(
        parse_requirements_toml(bad_toml),
        Err(CapExprParseError::UnknownOperator(_))
    ));

    // Verify atom_with_params constructor
    let mut params = BTreeMap::new();
    params.insert(String::from("max_bytes"), ParamVal::Int(1024));
    let atom = CapExpr::atom_with_params("http.fetch", params);
    assert!(atom.is_atom());
}
