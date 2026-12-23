#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv6Addr};

use id_core::ip_evidence::{
    IpEvidence, IpObservation, IpUnknownReason, Retention, retain,
};
use id_core::residency::PrivacyClass;

#[test]
fn relayed_observation_never_stores_raw_ip() {
    let obs = IpObservation {
        socket_ip: IpAddr::V6(Ipv6Addr::LOCALHOST),
        forwarded_for: None,
        via_relay: true,
        observed_at: 4_000,
    };
    let retained = retain(
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable),
        Some(&obs),
        true,
        Some(Retention {
            purpose: "audit".to_owned(),
            retain_until: 5_000,
        }),
    )
    .unwrap();
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(
        retained.evidence,
        IpEvidence::Unknown(IpUnknownReason::RelayUnavailable)
    );
}
