#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, IpEvidence, IpOutcome, IpUnknownReason, IpVerdict, judge,
};

#[test]
fn existing_access_never_yields_not_satisfied() {
    let evidences = [
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree),
        IpEvidence::Unknown(IpUnknownReason::NoObservation),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty),
        IpEvidence::Known(IpVerdict {
            country: Some("US".to_owned()),
            region: None,
            inside_boundary: Some(true),
        }),
        IpEvidence::Known(IpVerdict {
            country: Some("US".to_owned()),
            region: None,
            inside_boundary: Some(false),
        }),
        IpEvidence::Known(IpVerdict {
            country: Some("US".to_owned()),
            region: None,
            inside_boundary: None,
        }),
    ];

    for admits in [None, Some(false), Some(true)] {
        for decl_boundary in [None, Some(false), Some(true)] {
            for ev in &evidences {
                for choice in [
                    None,
                    Some(ContradictionChoice::Warn),
                    Some(ContradictionChoice::StepUp),
                ] {
                    if let Ok(outcome) =
                        judge(admits, decl_boundary, ev, AccessKind::Existing, choice)
                    {
                        assert_ne!(outcome, IpOutcome::NotSatisfied);
                    }
                }
            }
        }
    }
}
