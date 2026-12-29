#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    ForwardTrust, IpEvidence, IpObservation, IpUnknownReason, IpVerdict, Retention,
    resolve_evidence, retain, signals_for,
};
use id_core::residency::PrivacyClass;

fn lookup(_addr: IpAddr) -> IpVerdict {
    IpVerdict {
        country: Some(String::from("US")),
        region: None,
        inside_boundary: Some(true),
    }
}

#[test]
fn relay_observation_is_structurally_unknown_and_never_retains_raw_ip() {
    let obs = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        forwarded_for: None,
        via_relay: true,
        observed_at: 1_000,
    };
    assert_eq!(
        signals_for(&obs, &ForwardTrust::default(), &lookup),
        [] as [id_core::ip_evidence::IpVerdict; 0]
    );

    let evidence = resolve_evidence(Some(&obs), &ForwardTrust::default(), &lookup);
    assert_eq!(
        evidence,
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable)
    );

    let retained = retain(
        evidence,
        Some(&obs),
        true,
        Some(Retention {
            purpose: String::from("audit"),
            retain_until: 2_000,
        }),
    )
    .unwrap();
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
}
