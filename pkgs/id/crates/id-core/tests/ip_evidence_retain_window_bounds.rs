#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    IpEvidence, IpObservation, IpVerdict, MAX_RAW_RETENTION_SECS, Retention, RetentionError, retain,
};
use id_core::residency::PrivacyClass;

const fn obs(at: u64) -> IpObservation {
    IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(198, 51, 100, 4)),
        forwarded_for: None,
        via_relay: false,
        observed_at: at,
    }
}

fn known() -> IpEvidence {
    IpEvidence::Known(IpVerdict {
        country: Some("US".to_owned()),
        region: None,
        inside_boundary: Some(true),
    })
}

#[test]
fn equal_and_past_windows_return_window_in_past() {
    let o = obs(1_000);
    for retain_until in [0, 999, 1_000] {
        let r = Retention {
            purpose: "audit".to_owned(),
            retain_until,
        };
        assert_eq!(
            retain(known(), Some(&o), true, Some(r)),
            Err(RetentionError::WindowInPast)
        );
    }
}

#[test]
fn exact_min_and_max_windows_succeed_and_max_plus_one_fails() {
    let o = obs(1_000);
    let min_ok = retain(
        known(),
        Some(&o),
        true,
        Some(Retention {
            purpose: "audit".to_owned(),
            retain_until: 1_001,
        }),
    )
    .unwrap();
    assert_eq!(min_ok.privacy_class, PrivacyClass::Exact);

    let max_ok = retain(
        known(),
        Some(&o),
        true,
        Some(Retention {
            purpose: "audit".to_owned(),
            retain_until: 1_000 + MAX_RAW_RETENTION_SECS,
        }),
    )
    .unwrap();
    assert_eq!(max_ok.privacy_class, PrivacyClass::Exact);

    let over = Retention {
        purpose: "audit".to_owned(),
        retain_until: 1_000 + MAX_RAW_RETENTION_SECS + 1,
    };
    assert_eq!(
        retain(known(), Some(&o), true, Some(over)),
        Err(RetentionError::WindowTooLong)
    );
}
