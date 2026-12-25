#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    ForwardTrust, IpEvidence, IpObservation, IpUnknownReason, IpVerdict, resolve_evidence,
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
fn trusted_proxy_agreeing_resolves_known_and_disagreeing_resolves_unknown() {
    let mut trust = ForwardTrust::default();
    trust.trusted_proxies.insert(String::from("192.0.2.1"));

    let agreeing = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        forwarded_for: Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 9))),
        via_relay: false,
        observed_at: 1_000,
    };
    assert_eq!(
        resolve_evidence(Some(&agreeing), &trust, &lookup),
        IpEvidence::Known(IpVerdict {
            country: Some(String::from("DE")),
            region: None,
            inside_boundary: Some(false),
        })
    );

    let disagreeing = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        forwarded_for: Some(IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3))),
        via_relay: false,
        observed_at: 1_000,
    };
    assert_eq!(
        resolve_evidence(Some(&disagreeing), &trust, &lookup),
        IpEvidence::Unknown(IpUnknownReason::SignalsDisagree)
    );
}
