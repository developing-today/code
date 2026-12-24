#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    ForwardTrust, IpEvidence, IpObservation, IpVerdict, resolve_evidence, signals_for,
};

fn lookup(addr: IpAddr) -> IpVerdict {
    match addr {
        IpAddr::V4(v4) if v4.octets()[0] == 10 => IpVerdict {
            country: Some(String::from("NL")),
            region: None,
            inside_boundary: Some(true),
        },
        _ => IpVerdict {
            country: Some(String::from("DE")),
            region: None,
            inside_boundary: Some(false),
        },
    }
}

#[test]
fn untrusted_forwarded_for_is_ignored_and_socket_verdict_stands() {
    let obs = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        forwarded_for: Some(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))),
        via_relay: false,
        observed_at: 1_000,
    };
    let trust = ForwardTrust::default();
    let signals = signals_for(&obs, &trust, &lookup);
    assert_eq!(signals.len(), 1);
    assert_eq!(signals[0].country.as_deref(), Some("DE"));

    let evidence = resolve_evidence(Some(&obs), &trust, &lookup);
    assert_eq!(evidence, IpEvidence::Known(signals[0].clone()));
}
