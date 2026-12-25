#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, CapRequirementsDoc,
    EvalContext, EvalOutcome, MAX_EXPR_DEPTH, OptionalClause, ShortfallNode, ShortfallReason,
    collect_referenced_caps, evaluate_requirements, parse_requirements_toml,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn validate_requirements_doc_rejects_bad_version_duplicate_optional_and_depth() {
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

    let dup_opt = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(Vec::new()),
        optional: vec![
            OptionalClause {
                id: "opt-1".to_owned(),
                expr: CapExpr::atom("chat.send"),
                degrade_note: None,
            },
            OptionalClause {
                id: "opt-1".to_owned(),
                expr: CapExpr::atom("chat.send"),
                degrade_note: None,
            },
        ],
    };
    assert_eq!(
        validate_requirements_doc(&dup_opt),
        Err(CapExprParseError::DuplicateOptionalId("opt-1".to_owned()))
    );

    let mut deep = CapExpr::atom("chat.send");
    for _ in 0..MAX_EXPR_DEPTH {
        deep = CapExpr::AllOf(vec![deep]);
    }
    let deep_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: deep,
        optional: Vec::new(),
    };
    assert!(matches!(
        validate_requirements_doc(&deep_doc),
        Err(CapExprParseError::DepthLimitExceeded { .. })
    ));
}

#[test]
fn evaluate_requirements_fails_closed_on_empty_choice_and_wildcard() -> Result<(), String> {
    let offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:test",
    };

    let empty_any = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AnyOf(Vec::new()),
        optional: Vec::new(),
    };
    match evaluate_requirements(&empty_any, &ctx) {
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom { reason, .. },
        } => assert_eq!(reason, ShortfallReason::EmptyChoice),
        other => return Err(format!("expected EmptyChoice, got {other:?}")),
    }

    let wildcard = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom("*"),
        optional: Vec::new(),
    };
    match evaluate_requirements(&wildcard, &ctx) {
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom { reason, .. },
        } => assert_eq!(reason, ShortfallReason::UnknownCapability),
        other => {
            return Err(format!(
                "expected UnknownCapability for wildcard, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[test]
fn parse_toml_and_evaluate_satisfied_agreement_digest_determinism() {
    let toml_input = r#"
schema_version = 1

[required]
op = "all_of"
items = []
"#;
    let doc = parse_requirements_toml(toml_input).unwrap();
    assert!(collect_referenced_caps(&doc.required).is_empty());

    let offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:abc",
    };
    let out1 = evaluate_requirements(&doc, &ctx);
    let out2 = evaluate_requirements(&doc, &ctx);
    assert!(out1.is_satisfied());
    assert!(!out1.is_degraded());
    assert_eq!(out1.agreement_digest_hex(), out2.agreement_digest_hex());
}
