#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    ForwardTrust, IpEvidence, IpObservation, IpUnknownReason, IpVerdict, resolve_evidence,
};

const fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

#[test]
fn none_observation_returns_no_observation() {
    let ev = resolve_evidence(None, &ForwardTrust::default(), &|_| IpVerdict {
        country: Some("US".to_owned()),
        region: None,
        inside_boundary: Some(true),
    });
    assert!(!ev.is_known());
    assert_eq!(ev, IpEvidence::Unknown(IpUnknownReason::NoObservation));
}

#[test]
fn relay_takes_precedence_and_empty_lookup_returns_lookup_empty() {
    let relayed = IpObservation {
        socket_ip: v4(198, 51, 100, 1),
        forwarded_for: None,
        via_relay: true,
        observed_at: 10,
    };
    assert_eq!(
        resolve_evidence(Some(&relayed), &ForwardTrust::default(), &|_| IpVerdict {
            country: None,
            region: None,
            inside_boundary: None,
        }),
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable)
    );

    let direct = IpObservation {
        via_relay: false,
        ..relayed
    };
    assert_eq!(
        resolve_evidence(Some(&direct), &ForwardTrust::default(), &|_| IpVerdict {
            country: None,
            region: None,
            inside_boundary: None,
        }),
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
}

#[test]
fn trusted_proxy_with_agreeing_lookup_returns_known() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert("198.51.100.1".to_owned());
    let obs = IpObservation {
        socket_ip: v4(198, 51, 100, 1),
        forwarded_for: Some(v4(203, 0, 113, 9)),
        via_relay: false,
        observed_at: 20,
    };
    let expected = IpVerdict {
        country: Some("CA".to_owned()),
        region: Some("ON".to_owned()),
        inside_boundary: Some(true),
    };
    let ev = resolve_evidence(Some(&obs), &trust, &|_| expected.clone());
    assert_eq!(ev, IpEvidence::Known(expected));
}
