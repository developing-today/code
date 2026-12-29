#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{ForwardTrust, IpObservation, IpVerdict, signals_for};

const fn v4(a: u8, b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(a, b, c, d))
}

fn lookup(addr: IpAddr) -> IpVerdict {
    match addr {
        IpAddr::V4(ip) if ip.octets()[0] == 10 => IpVerdict {
            country: Some("US".to_owned()),
            region: Some("WI".to_owned()),
            inside_boundary: Some(true),
        },
        _ => IpVerdict {
            country: Some("DE".to_owned()),
            region: None,
            inside_boundary: Some(false),
        },
    }
}

#[test]
fn relay_observation_yields_no_signals_even_with_trusted_proxy() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert("192.0.2.1".to_owned());
    let obs = IpObservation {
        socket_ip: v4(192, 0, 2, 1),
        forwarded_for: Some(v4(10, 0, 0, 5)),
        via_relay: true,
        observed_at: 500,
    };
    assert_eq!(
        signals_for(&obs, &trust, &lookup),
        [] as [id_core::ip_evidence::IpVerdict; 0]
    );
}

#[test]
fn untrusted_proxy_emits_only_socket_signal() {
    let obs = IpObservation {
        socket_ip: v4(192, 0, 2, 1),
        forwarded_for: Some(v4(10, 0, 0, 5)),
        via_relay: false,
        observed_at: 500,
    };
    let signals = signals_for(&obs, &ForwardTrust::default(), &lookup);
    assert_eq!(signals.len(), 1);
    assert_eq!(signals[0].country.as_deref(), Some("DE"));
}

#[test]
fn trusted_proxy_emits_socket_and_forwarded_signals_in_order() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert("192.0.2.1".to_owned());
    let obs = IpObservation {
        socket_ip: v4(192, 0, 2, 1),
        forwarded_for: Some(v4(10, 0, 0, 5)),
        via_relay: false,
        observed_at: 500,
    };
    let signals = signals_for(&obs, &trust, &lookup);
    assert_eq!(signals.len(), 2);
    assert_eq!(signals[0].country.as_deref(), Some("DE"));
    assert_eq!(signals[1].country.as_deref(), Some("US"));
}
