#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    SESSION_AGREEMENT_SCHEMA_VERSION, SessionAgreementError, SessionCapabilityAgreement,
    SilentNarrowingPolicy, diff_agreements, evaluate_approval_policy,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext,
    evaluate_requirements,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn satisfied_agreement(world: &str, seq: u64) -> SessionCapabilityAgreement {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    let empty_offers = CapOfferSet::new();
    let empty_denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &empty_denied,
        release_digest: "sha256:rel-b82",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    assert!(outcome.is_satisfied());
    SessionCapabilityAgreement::from_outcome(
        world,
        "sha256:rel-b82",
        "linux-x86_64",
        &outcome,
        vec![],
        None,
        seq,
    )
    .unwrap()
}

#[test]
fn agreement_constructs_verifies_integrity_and_rejects_empty_fields() {
    assert_eq!(SESSION_AGREEMENT_SCHEMA_VERSION, 1);
    let ag = satisfied_agreement("world-b82", 1);
    ag.verify_integrity().unwrap();
    assert_eq!(ag.agreement_hash_hex().len(), 64);
    assert!(ag.absent_optionals().is_empty());
    assert!(ag.granted_optionals().is_empty());

    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    let empty_offers = CapOfferSet::new();
    let empty_denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &empty_offers,
        client_offers: &empty_offers,
        user_denied: &empty_denied,
        release_digest: "sha256:rel-b82",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    let err = SessionCapabilityAgreement::from_outcome(
        "",
        "sha256:rel-b82",
        "linux-x86_64",
        &outcome,
        vec![],
        None,
        1,
    )
    .unwrap_err();
    assert_eq!(err, SessionAgreementError::EmptyField { field: "world_id" });
}

#[test]
fn equivalent_agreements_match_peer_and_auto_approve() {
    let a = satisfied_agreement("world-b82", 1);
    let b = satisfied_agreement("world-b82", 1);
    a.matches_peer(&b).unwrap();

    let diff = diff_agreements(&a, &b);
    assert!(diff.is_equivalent());
    assert!(!diff.has_widening());
    assert!(!diff.has_narrowing());
    assert!(diff.is_strictly_narrower_or_equal());

    let decision = evaluate_approval_policy(
        &a,
        &b,
        None,
        None,
        &PROVIDER_REGISTRY,
        &SilentNarrowingPolicy::default(),
    );
    assert!(decision.is_auto_approved());
}

#[test]
fn tampered_agreement_fails_integrity_check() {
    let mut ag = satisfied_agreement("world-b82", 1);
    ag.world_id = "tampered-world".to_owned();
    assert!(ag.verify_integrity().is_err());
}
