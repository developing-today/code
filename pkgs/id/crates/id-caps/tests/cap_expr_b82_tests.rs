//! ABI boundary note: this host-side Rust integration test exercises
//! `id_caps::cap_expr` (`CapExpr`, `CapRequirementsDoc`, `evaluate_requirements`)
//! and `id_caps::world_caps::PROVIDER_REGISTRY` strictly above the Plaza guest ABI v1
//! boundary (`pkgs/id/examples/roc-world/ABI.md`, `platform.roc`); it declares no FFI exports.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, MAX_EXPR_DEPTH,
    MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES, ParamVal, collect_referenced_caps, evaluate_requirements,
    validate_requirements_doc,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn cap_expr_constants_depth_node_count_and_references() {
    assert_eq!(CAP_EXPR_SCHEMA_VERSION, 1);
    assert_eq!(MAX_EXPR_DEPTH, 16);
    assert_eq!(MAX_EXPR_NODES, 256);
    assert_eq!(MAX_OPTIONAL_CLAUSES, 64);

    let mut params = BTreeMap::new();
    params.insert("max_kb".to_owned(), ParamVal::Int(64));
    let expr = CapExpr::AllOf(vec![
        CapExpr::atom("Screen"),
        CapExpr::atom_with_params("Key", params),
    ]);
    assert_eq!(expr.depth(), 2);
    assert_eq!(expr.node_count(), 3);
    assert_eq!(
        collect_referenced_caps(&expr),
        BTreeSet::from(["Key".to_owned(), "Screen".to_owned()])
    );
}

#[test]
fn validate_and_evaluate_empty_all_of_succeeds() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    validate_requirements_doc(&doc).unwrap();

    let offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:test",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    assert!(outcome.is_satisfied());
    assert!(!outcome.is_degraded());
    assert!(outcome.agreement_digest_hex().is_some());
}

#[test]
fn empty_any_of_fails_closed() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AnyOf(vec![]),
        optional: vec![],
    };
    let offers = CapOfferSet::new();
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offers,
        client_offers: &offers,
        user_denied: &denied,
        release_digest: "sha256:test",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    assert!(!outcome.is_satisfied());
    assert!(outcome.agreement_digest_hex().is_none());
}
