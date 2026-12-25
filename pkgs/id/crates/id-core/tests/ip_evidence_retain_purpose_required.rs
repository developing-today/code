#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    IpEvidence, IpObservation, IpVerdict, Retention, RetentionError, retain,
};
use id_core::residency::PrivacyClass;

const fn obs() -> IpObservation {
    IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(203, 0, 113, 2)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 100,
    }
}

#[test]
fn blank_purpose_rejected_for_raw_or_derived_geography() {
    let blank = Retention {
        purpose: "   \t\n ".to_owned(),
        retain_until: 500,
    };
    let derived = IpEvidence::Known(IpVerdict {
        country: Some("JP".to_owned()),
        region: None,
        inside_boundary: Some(true),
    });
    assert_eq!(
        retain(derived.clone(), Some(&obs()), false, Some(blank.clone())),
        Err(RetentionError::PurposeMissing)
    );

    let boundary_only = IpEvidence::Known(IpVerdict {
        country: None,
        region: None,
        inside_boundary: Some(true),
    });
    assert_eq!(
        retain(boundary_only, Some(&obs()), true, Some(blank)),
        Err(RetentionError::PurposeMissing)
    );
}

#[test]
fn boundary_only_without_raw_enabled_allows_empty_purpose_as_verdict_only() {
    let boundary_only = IpEvidence::Known(IpVerdict {
        country: None,
        region: None,
        inside_boundary: Some(true),
    });
    let retained = retain(
        boundary_only.clone(),
        Some(&obs()),
        false,
        Some(Retention {
            purpose: String::new(),
            retain_until: 500,
        }),
    )
    .unwrap();
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.evidence, boundary_only);
}
