#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};

use id_core::ip_evidence::{
    IpEvidence, IpObservation, IpVerdict, MAX_RAW_RETENTION_SECS, Retention, RetentionError, retain,
};

#[test]
fn retain_rejects_invalid_windows_and_missing_purpose() {
    let obs = IpObservation {
        socket_ip: IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)),
        forwarded_for: None,
        via_relay: false,
        observed_at: 10_000,
    };
    let ev = IpEvidence::Known(IpVerdict {
        country: Some(String::from("DE")),
        region: None,
        inside_boundary: Some(false),
    });

    assert_eq!(
        retain(
            ev.clone(),
            Some(&obs),
            true,
            Some(Retention {
                purpose: String::from("audit"),
                retain_until: 10_000,
            }),
        ),
        Err(RetentionError::WindowInPast)
    );

    assert_eq!(
        retain(
            ev.clone(),
            Some(&obs),
            true,
            Some(Retention {
                purpose: String::from("audit"),
                retain_until: 10_000 + MAX_RAW_RETENTION_SECS + 1,
            }),
        ),
        Err(RetentionError::WindowTooLong)
    );

    assert_eq!(
        retain(
            ev.clone(),
            Some(&obs),
            false,
            Some(Retention {
                purpose: String::from("   "),
                retain_until: 10_000 + MAX_RAW_RETENTION_SECS,
            }),
        ),
        Err(RetentionError::PurposeMissing)
    );

    assert!(
        retain(
            ev,
            Some(&obs),
            true,
            Some(Retention {
                purpose: String::from("audit"),
                retain_until: 10_000 + MAX_RAW_RETENTION_SECS,
            }),
        )
        .is_ok()
    );
}
