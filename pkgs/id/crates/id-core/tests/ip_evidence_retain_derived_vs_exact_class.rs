#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{IpEvidence, IpObservation, IpVerdict, Retention, retain};
use id_core::residency::PrivacyClass;

#[test]
fn retain_assigns_derived_without_raw_and_exact_with_raw_enabled() {
    let addr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42));
    let obs = IpObservation {
        socket_ip: addr,
        forwarded_for: None,
        via_relay: false,
        observed_at: 1_000,
    };
    let evidence = IpEvidence::Known(IpVerdict {
        country: Some(String::from("NL")),
        region: Some(String::from("NH")),
        inside_boundary: Some(true),
    });
    let window = Retention {
        purpose: String::from("compliance audit"),
        retain_until: 5_000,
    };

    let derived = retain(evidence.clone(), Some(&obs), false, Some(window.clone())).unwrap();
    assert_eq!(derived.privacy_class, PrivacyClass::Derived);
    assert_eq!(derived.raw_ip, None);
    assert_eq!(derived.retention, Some(window.clone()));

    let exact = retain(evidence, Some(&obs), true, Some(window.clone())).unwrap();
    assert_eq!(exact.privacy_class, PrivacyClass::Exact);
    assert_eq!(exact.raw_ip, Some(addr));
    assert_eq!(exact.retention, Some(window));
}
