#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    IpEvidence, IpObservation, IpUnknownReason, IpVerdict, Retention, retain,
};
use id_core::residency::PrivacyClass;

const fn sample_obs() -> IpObservation {
    IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 55)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 1_000,
    }
}

#[test]
fn no_retention_strips_geography_and_keeps_boundary() {
    let ev = IpEvidence::Known(IpVerdict {
        country: Some("FR".to_owned()),
        region: Some("IDF".to_owned()),
        inside_boundary: Some(true),
    });
    let retained = retain(ev, Some(&sample_obs()), true, None).unwrap();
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
}

#[test]
fn geography_only_verdict_normalizes_to_lookup_empty_without_retention() {
    let geo_only = IpEvidence::Known(IpVerdict {
        country: Some("FR".to_owned()),
        region: None,
        inside_boundary: None,
    });
    let retained = retain(geo_only, Some(&sample_obs()), false, None).unwrap();
    assert_eq!(
        retained.evidence,
        IpEvidence::Unknown(IpUnknownReason::LookupEmpty)
    );
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
}

#[test]
fn missing_observation_strips_geography_and_retains_no_raw_ip() {
    let ev = IpEvidence::Known(IpVerdict {
        country: Some("FR".to_owned()),
        region: None,
        inside_boundary: Some(false),
    });
    let window = Retention {
        purpose: "audit".to_owned(),
        retain_until: 2_000,
    };
    let retained = retain(ev, None, true, Some(window.clone())).unwrap();
    assert_eq!(retained.privacy_class, PrivacyClass::VerdictOnly);
    assert_eq!(retained.raw_ip, None);
    assert_eq!(retained.retention, Some(window));
    assert_eq!(
        retained.evidence,
        IpEvidence::Known(IpVerdict {
            country: None,
            region: None,
            inside_boundary: Some(false),
        })
    );
}
