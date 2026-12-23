#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    OptionalClause, collect_referenced_caps, evaluate_requirements, parse_requirements_toml,
    validate_requirements_doc,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};

#[test]
fn cap_expr_tree_metrics_and_referenced_caps() {
    let a = CapExpr::atom("time.now");
    let b = CapExpr::atom("records.read");
    let tree = CapExpr::AllOf(vec![a, CapExpr::AnyOf(vec![b, CapExpr::atom("chat.post")])]);
    assert_eq!(tree.depth(), 3);
    assert_eq!(tree.node_count(), 5);

    let refs = collect_referenced_caps(&tree);
    assert!(refs.contains("time.now"));
    assert!(refs.contains("records.read"));
    assert!(refs.contains("chat.post"));
    assert_eq!(refs.len(), 3);
}

#[test]
fn evaluate_requirements_satisfies_offered_and_reports_shortfall_on_denial() {
    let cap = default_ceiling_names().into_iter().next().unwrap();
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::atom(cap.clone()),
        optional: vec![OptionalClause {
            id: "opt-1".to_owned(),
            expr: CapExpr::atom("nonexistent.optional.cap"),
            degrade_note: Some("degraded".to_owned()),
        }],
    };
    validate_requirements_doc(&doc).unwrap();

    let host_ceiling = CapOfferSet::from_owned_names([cap.clone()]);
    let client_offers = CapOfferSet::from_owned_names([cap.clone()]);
    let empty_denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &host_ceiling,
        client_offers: &client_offers,
        user_denied: &empty_denied,
        release_digest: "sha256:test-release",
    };

    let outcome = evaluate_requirements(&doc, &ctx);
    assert!(outcome.is_satisfied());
    assert!(outcome.is_degraded());
    assert!(outcome.agreement_digest_hex().is_some());

    let denied = BTreeSet::from([cap]);
    let denied_ctx = EvalContext {
        user_denied: &denied,
        ..ctx
    };
    let denied_outcome = evaluate_requirements(&doc, &denied_ctx);
    assert!(matches!(denied_outcome, EvalOutcome::Unsatisfied { .. }));
}

#[test]
fn parse_requirements_toml_rejects_unsupported_schema_version() {
    let bad = "schema_version = 999\n[required]\ncap = \"time.now\"\n";
    assert!(parse_requirements_toml(bad).is_err());
}
