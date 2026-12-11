#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, IpEvidence, IpOutcome, IpPostureError, IpVerdict, judge,
};

#[test]
fn judge_enforces_contradiction_choice_and_returns_consistent_when_aligned() {
    let outside = IpEvidence::Known(IpVerdict {
        country: Some(String::from("DE")),
        region: None,
        inside_boundary: Some(false),
    });

    assert_eq!(
        judge(Some(true), Some(true), &outside, AccessKind::Existing, None),
        Err(IpPostureError::MissingContradictionChoice)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &outside,
            AccessKind::Existing,
            Some(ContradictionChoice::Warn),
        ),
        Ok(IpOutcome::Warn)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &outside,
            AccessKind::New,
            Some(ContradictionChoice::StepUp),
        ),
        Ok(IpOutcome::StepUp)
    );
    assert_eq!(
        judge(Some(true), Some(false), &outside, AccessKind::New, None),
        Ok(IpOutcome::Consistent)
    );
}
