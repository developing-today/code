#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{IpEvidence, IpObservation, IpUnknownReason, IpVerdict, retain};
use id_core::residency::PrivacyClass;

#[test]
fn retain_without_window_strips_geography_and_never_stores_raw_ip() {
    let obs = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 5)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 1_000,
    };
    let with_boundary = IpEvidence::Known(IpVerdict {
        country: Some(String::from("DE")),
        region: Some(String::from("BY")),
        inside_boundary: Some(true),
    });

    let retained = retain(with_boundary, Some(&obs), true, None).unwrap();
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.retention, None);
    assert_eq!(
        retained.evidence,
        IpEvidence::Known(IpVerdict {
            country: None,
            region: None,
            inside_boundary: Some(true),
        })
    );

    let geo_only = IpEvidence::Known(IpVerdict {
        country: Some(String::from("DE")),
        region: None,
        inside_boundary: None,
    });
    let stripped = retain(geo_only, Some(&obs), false, None).unwrap();
    assert_eq!(
        stripped.evidence,
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
}
