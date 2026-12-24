#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{
    ForwardTrust, IpEvidence, IpUnknownReason, IpVerdict, resolve_evidence, resolve_signals,
};

#[test]
fn resolve_signals_handles_missing_and_empty_lookups() {
    let no_obs = resolve_evidence(None, &ForwardTrust::default(), &|_| IpVerdict {
        country: None,
        region: None,
        inside_boundary: None,
    });
    assert_eq!(no_obs, IpEvidence::Unknown(IpUnknownReason::NoObservation));
    assert!(!no_obs.is_known());

    assert_eq!(
        resolve_signals(&[]),
        IpEvidence::Unknown(IpUnknownReason::NoObservation)
    );

    let empty_verdict = IpVerdict {
        country: None,
        region: None,
        inside_boundary: None,
    };
    let res = resolve_signals(&[empty_verdict.clone(), empty_verdict]);
    assert_eq!(res, IpEvidence::Unknown(IpUnknownReason::LookupEmpty));
    assert!(!res.is_known());

    let known = resolve_signals(&[IpVerdict {
        country: None,
        region: None,
        inside_boundary: Some(true),
    }]);
    assert!(known.is_known());
}
