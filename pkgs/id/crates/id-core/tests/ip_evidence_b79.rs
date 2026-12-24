#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    AccessKind, ContradictionChoice, ForwardTrust, IpEvidence, IpObservation, IpOutcome,
    IpPostureError, IpUnknownReason, IpVerdict, MAX_RAW_RETENTION_SECS, Retention, RetentionError,
    judge, resolve_signals, retain,
};

#[test]
fn forward_trust_and_signal_resolution() {
    let proxy = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
    let trust = ForwardTrust {
        trusted_proxies: BTreeSet::from([proxy.to_string()]),
    };
    assert!(trust.trusts(&proxy));
    assert!(!trust.trusts(&other));

    let us = IpVerdict {
        country: Some("US".to_owned()),
        region: Some("WI".to_owned()),
        inside_boundary: Some(true),
    };
    let de = IpVerdict {
        country: Some("DE".to_owned()),
        region: None,
        inside_boundary: Some(false),
    };

    assert!(resolve_signals(&[us.clone(), us.clone()]).is_known());
    assert_eq!(
        resolve_signals(&[us, de]),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
}

#[test]
fn retain_validates_window_and_judge_requires_contradiction_choice() {
    let obs = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 1_000,
    };
    let ev = IpEvidence::Known(IpVerdict {
        country: Some("US".to_owned()),
        region: None,
        inside_boundary: Some(false),
    });

    let err = retain(
        ev.clone(),
        Some(&obs),
        true,
        Some(Retention {
            purpose: "fraud".to_owned(),
            retain_until: obs.observed_at + MAX_RAW_RETENTION_SECS + 1,
        }),
    )
    .unwrap_err();
    assert_eq!(err, RetentionError::WindowTooLong);

    let kept = retain(
        ev.clone(),
        Some(&obs),
        true,
        Some(Retention {
            purpose: "fraud".to_owned(),
            retain_until: obs.observed_at + 60,
        }),
    )
    .unwrap();
    assert_eq!(kept.raw_ip, Some(obs.socket_ip));

    assert_eq!(
        judge(Some(true), Some(true), &ev, AccessKind::New, None),
        Err(IpPostureError::MissingContradictionChoice)
    );
    assert_eq!(
        judge(
            Some(true),
            Some(true),
            &ev,
            AccessKind::New,
            Some(ContradictionChoice::StepUp),
        ),
        Ok(IpOutcome::StepUp)
    );
}
