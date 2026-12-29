#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{IpEvidence, IpObservation, IpVerdict, Retention, retain};
use id_core::residency::PrivacyClass;

const fn obs() -> IpObservation {
    IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(198, 51, 100, 9)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 2_000,
    }
}

fn window() -> Retention {
    Retention {
        purpose: "fraud-review".to_owned(),
        retain_until: 5_000,
    }
}

#[test]
fn privacy_class_follows_raw_derived_verdict_hierarchy() {
    let with_region = IpEvidence::Known(IpVerdict {
        country: None,
        region: Some("CA".to_owned()),
        inside_boundary: Some(true),
    });

    let exact = retain(with_region.clone(), Some(&obs()), true, Some(window())).unwrap();
    assert_eq!(exact.privacy_class, PrivacyClass::Exact);
    assert_eq!(exact.raw_ip, Some(obs().socket_ip));

    let derived = retain(with_region, Some(&obs()), false, Some(window())).unwrap();
    assert_eq!(derived.privacy_class, PrivacyClass::Derived);
    assert_eq!(derived.raw_ip, None);

    let boundary_only = IpEvidence::Known(IpVerdict {
        country: None,
        region: None,
        inside_boundary: Some(false),
    });
    let verdict = retain(boundary_only, Some(&obs()), false, Some(window())).unwrap();
    assert_eq!(verdict.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(verdict.raw_ip, None);
}
