#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, IpEvidence, IpOutcome, IpUnknownReason, IpVerdict, judge,
};

#[test]
fn unknown_evidence_yields_not_satisfied_for_new_and_no_effect_for_existing() {
    let reasons = [
        IpUnknownReason::RelayUnavailable,
        IpUnknownReason::SignalsDisagree,
        IpUnknownReason::NoObservation,
        IpUnknownReason::LookupEmpty,
    ];
    for reason in reasons {
        let ev = IpEvidence::Unknown(reason);
        assert_eq!(
            judge(Some(true), Some(true), &ev, AccessKind::New, None),
            Ok(IpOutcome::NotSatisfied)
        );
        assert_eq!(
            judge(
                Some(true),
                Some(true),
                &ev,
                AccessKind::Existing,
                Some(ContradictionChoice::StepUp)
            ),
            Ok(IpOutcome::NoEffect)
        );
    }
}

#[test]
fn no_declaration_yields_step_up_for_new_and_no_effect_for_existing() {
    let known = IpEvidence::Known(IpVerdict {
        country: Some("US".to_owned()),
        region: None,
        inside_boundary: Some(true),
    });
    assert_eq!(
        judge(None, None, &known, AccessKind::New, None),
        Ok(IpOutcome::StepUp)
    );
    assert_eq!(
        judge(None, None, &known, AccessKind::Existing, None),
        Ok(IpOutcome::NoEffect)
    );
}
