#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_agreement::{
    ApprovalDecision, ParamChangeDirection, SESSION_AGREEMENT_SCHEMA_VERSION,
    SessionCapabilityAgreement, SilentNarrowingPolicy, compare_param, diff_agreements,
    evaluate_approval_policy, remediate_shortfall,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, ParamVal,
    ShortfallNode, ShortfallReason, evaluate_requirements,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, default_ceiling_names};

fn build_agreement(caps: &[String], seq: u64) -> SessionCapabilityAgreement {
    let expr = CapExpr::AllOf(caps.iter().cloned().map(CapExpr::atom).collect());
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: expr,
        optional: Vec::new(),
    };
    let offer = CapOfferSet::from_owned_names(caps.iter().cloned());
    let denied = BTreeSet::new();
    let ctx = EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: &offer,
        client_offers: &offer,
        user_denied: &denied,
        release_digest: "sha256:rel-1",
    };
    let outcome = evaluate_requirements(&doc, &ctx);
    SessionCapabilityAgreement::from_outcome(
        "world-1",
        "sha256:rel-1",
        "desktop",
        &outcome,
        vec!["spec-a".to_owned()],
        None,
        seq,
    )
    .unwrap()
}

#[test]
fn agreement_integrity_peer_match_and_silent_narrowing_policy() {
    let mut iter = default_ceiling_names().into_iter();
    let cap_a = iter.next().unwrap();
    let cap_b = iter.next().unwrap();

    let baseline = build_agreement(&[cap_a.clone(), cap_b.clone()], 1);
    assert_eq!(baseline.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
    baseline.verify_integrity().unwrap();
    baseline.matches_peer(&baseline).unwrap();
    assert_eq!(baseline.agreement_hash_hex().len(), 64);

    let narrowed = build_agreement(&[cap_a], 2);
    let diff = diff_agreements(&baseline, &narrowed, Some(&PROVIDER_REGISTRY));
    assert!(diff.has_narrowing());
    assert!(!diff.has_widening());
    assert!(diff.is_strictly_narrower_or_equal());

    let policy = SilentNarrowingPolicy::default();
    let decision = evaluate_approval_policy(
        &baseline,
        &narrowed,
        None,
        None,
        Some(&PROVIDER_REGISTRY),
        &policy,
    );
    assert!(matches!(
        decision,
        ApprovalDecision::AutoApproveSilentNarrowing { .. }
    ));

    let widen = evaluate_approval_policy(
        &narrowed,
        &baseline,
        None,
        None,
        Some(&PROVIDER_REGISTRY),
        &policy,
    );
    assert!(!widen.is_auto_approved());
}

#[test]
fn param_comparison_and_shortfall_remediation() {
    let dir = compare_param(
        "http.fetch",
        "max_bytes",
        Some(&ParamVal::Int(1024)),
        Some(&ParamVal::Int(1024)),
    );
    assert_eq!(dir, ParamChangeDirection::Unchanged);

    let shortfall = ShortfallNode::Atom {
        cap: "time.now".to_owned(),
        param: None,
        reason: ShortfallReason::NotOfferedByHost,
        detail: "missing on host".to_owned(),
    };
    let rem = remediate_shortfall(&shortfall);
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0].cap, "time.now");
}
