#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::cap_agreement::{
    AgreementVerificationError, ParamChangeDirection, SESSION_AGREEMENT_SCHEMA_VERSION,
    SessionAgreementError, SessionCapabilityAgreement, compare_param, diff_agreements,
    remediate_shortfall,
};
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant, ParamVal, ShortfallNode, ShortfallReason};

fn satisfied_outcome() -> EvalOutcome {
    let mut granted = BTreeMap::new();
    granted.insert(
        "time.now".to_owned(),
        NarrowedCapGrant {
            cap: "time.now".to_owned(),
            params: BTreeMap::new(),
        },
    );
    EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: [0x11; 32],
    }
}

#[test]
fn session_agreement_from_outcome_verifies_and_matches_peer() {
    let outcome = satisfied_outcome();
    let a = SessionCapabilityAgreement::from_outcome(
        "world-1",
        "sha256:aaa",
        "web",
        &outcome,
        vec!["spec-b".to_owned(), "spec-a".to_owned()],
        None,
        42,
    )
    .expect("valid agreement");
    assert_eq!(a.schema_version, SESSION_AGREEMENT_SCHEMA_VERSION);
    assert!(a.verify_integrity().is_ok());
    assert_eq!(a.agreement_hash_hex().len(), 64);

    let b = a.clone();
    assert!(a.matches_peer(&b).is_ok());
    let diff = diff_agreements(&a, &b, None);
    assert!(diff.is_equivalent());
    assert!(!diff.has_widening());
}

#[test]
fn empty_world_id_is_rejected_and_tampered_hash_fails_integrity() {
    let outcome = satisfied_outcome();
    let err = SessionCapabilityAgreement::from_outcome(
        "   ",
        "sha256:aaa",
        "web",
        &outcome,
        Vec::new(),
        None,
        1,
    )
    .unwrap_err();
    assert_eq!(err, SessionAgreementError::EmptyField { field: "world_id" });

    let mut agreement = SessionCapabilityAgreement::from_outcome(
        "world-1",
        "sha256:aaa",
        "web",
        &outcome,
        Vec::new(),
        None,
        1,
    )
    .unwrap();
    agreement.agreement_hash = [0xFF; 32];
    assert!(matches!(
        agreement.verify_integrity(),
        Err(AgreementVerificationError::DigestMismatch { .. })
    ));
}

#[test]
fn remediate_shortfall_and_compare_param_classify_changes() {
    let node = ShortfallNode::Atom {
        cap: "device.microphone".to_owned(),
        param: None,
        reason: ShortfallReason::DeniedByUser,
        detail: "user denied".to_owned(),
    };
    let rem = remediate_shortfall(&node);
    assert_eq!(rem.len(), 1);
    assert_eq!(rem[0].cap, "device.microphone");

    assert_eq!(
        compare_param(
            "http.fetch",
            "max_bytes",
            Some(&ParamVal::Int(1024)),
            Some(&ParamVal::Int(1024)),
        ),
        ParamChangeDirection::Unchanged
    );
}
