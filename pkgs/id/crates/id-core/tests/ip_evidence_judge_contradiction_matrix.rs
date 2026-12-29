#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, IpEvidence, IpOutcome, IpPostureError, IpVerdict, judge,
};

fn verdict(inside: Option<bool>) -> IpEvidence {
    IpEvidence::Known(IpVerdict {
        country: Some("DE".to_owned()),
        region: None,
        inside_boundary: inside,
    })
}

#[test]
fn declaration_refusal_is_always_consistent() {
    for access in [AccessKind::New, AccessKind::Existing] {
        assert_eq!(
            judge(Some(false), Some(true), &verdict(Some(false)), access, None),
            Ok(IpOutcome::Consistent)
        );
    }
}

#[test]
fn missing_boundary_on_either_side_is_not_a_contradiction() {
    assert_eq!(
        judge(
            Some(true),
            None,
            &verdict(Some(false)),
            AccessKind::New,
            None
        ),
        Ok(IpOutcome::Consistent)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &verdict(None),
            AccessKind::New,
            None
        ),
        Ok(IpOutcome::Consistent)
    );
}

#[test]
fn opposite_boundaries_require_and_follow_contradiction_choice() {
    let out_ip = verdict(Some(false));
    assert_eq!(
        judge(Some(true), Some(true), &out_ip, AccessKind::New, None),
        Err(IpPostureError::MissingContradictionChoice)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &out_ip,
            AccessKind::New,
            Some(ContradictionChoice::Warn)
        ),
        Ok(IpOutcome::Warn)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &out_ip,
            AccessKind::Existing,
            Some(ContradictionChoice::StepUp)
        ),
        Ok(IpOutcome::StepUp)
    );
}
