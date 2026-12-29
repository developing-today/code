#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::ip_evidence::{IpEvidence, IpUnknownReason, IpVerdict, resolve_signals};

#[test]
fn empty_slice_and_empty_verdicts_are_unknown() {
    assert_eq!(
        resolve_signals(&[]),
        IpEvidence::Unknown(IpUnknownReason::NoObservation)
    );
    let empty = IpVerdict {
        country: None,
        region: None,
        inside_boundary: None,
    };
    assert_eq!(
        resolve_signals(&[empty.clone(), empty]),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
}

#[test]
fn agreeing_signals_resolve_to_known() {
    let v = IpVerdict {
        country: Some("NL".to_owned()),
        region: Some("NH".to_owned()),
        inside_boundary: Some(true),
    };
    let ev = resolve_signals(&[v.clone(), v.clone()]);
    assert!(ev.is_known());
    assert_eq!(ev, IpEvidence::Known(v));
}

#[test]
fn disagreement_on_any_field_resolves_to_signals_disagree() {
    let base = IpVerdict {
        country: Some("NL".to_owned()),
        region: Some("NH".to_owned()),
        inside_boundary: Some(true),
    };
    let diff_region = IpVerdict {
        region: Some("ZH".to_owned()),
        ..base.clone()
    };
    let diff_boundary = IpVerdict {
        inside_boundary: Some(false),
        ..base.clone()
    };

    assert_eq!(
        resolve_signals(&[base.clone(), diff_region]),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
    assert_eq!(
        resolve_signals(&[base, diff_boundary]),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
}
