#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, IpEvidence, IpOutcome, IpUnknownReason, judge,
};

#[test]
fn unknown_ip_never_revokes_existing_access_and_never_satisfies_new() {
    let reasons = [
        IpUnknownReason::RelayUnavailable,
        IpUnknownReason::SignalsDisagree,
        IpUnknownReason::NoObservation,
        IpUnknownReason::LookupEmpty,
    ];
    for reason in reasons {
        let ev = IpEvidence::Unknown(reason);
        assert_eq!(
            judge(
                Some(true),
                Some(true),
                &ev,
                AccessKind::New,
                Some(ContradictionChoice::Warn),
            ),
            Ok(IpOutcome::NotSatisfied)
        );
        assert_eq!(
            judge(
                Some(true),
                Some(true),
                &ev,
                AccessKind::Existing,
                Some(ContradictionChoice::StepUp),
            ),
            Ok(IpOutcome::NoEffect)
        );
    }
}
