//! Spec-derived table tests for `id_core::connectivity`.
//!
//! Covers `RelayPolicy`, `CustomRelayPolicy`, `is_loopback_relay_host`,
//! `validate_relay_url` / `validate_relay_urls`, `ConnectionPathKind`,
//! `classify_ip_path`, and `PathTelemetryTracker`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::IpAddr;

use id_core::connectivity::{
    ConnectionPathKind, CustomRelayPolicy, OPERATOR_RELAY, PathTelemetryTracker, RelayPolicy,
    RelayUrlError, classify_ip_path, is_loopback_relay_host, validate_relay_url,
    validate_relay_urls,
};

#[test]
fn relay_policy_and_custom_policy_conversions_table() {
    assert_eq!(OPERATOR_RELAY, "https://relay.security.cab");
    assert_eq!(RelayPolicy::from_no_relay(false), RelayPolicy::N0);
    assert_eq!(RelayPolicy::from_no_relay(true), RelayPolicy::Disabled);

    assert_eq!(
        CustomRelayPolicy::from(RelayPolicy::N0),
        CustomRelayPolicy::N0
    );
    assert_eq!(
        CustomRelayPolicy::from(RelayPolicy::Disabled),
        CustomRelayPolicy::Disabled
    );
    assert_eq!(
        CustomRelayPolicy::from_no_relay(false),
        CustomRelayPolicy::N0
    );
    assert_eq!(
        CustomRelayPolicy::from_no_relay(true),
        CustomRelayPolicy::Disabled
    );

    let urls = vec!["https://relay.example.com".to_owned()];
    assert_eq!(
        RelayPolicy::with_custom_urls(urls.clone()),
        CustomRelayPolicy::Custom(urls.clone())
    );
    assert_eq!(
        CustomRelayPolicy::custom(urls.clone()),
        CustomRelayPolicy::Custom(urls)
    );
}

#[test]
fn is_loopback_relay_host_table() {
    let cases = [
        ("localhost", true),
        ("LOCALHOST", true),
        ("127.0.0.1", true),
        ("127.255.0.1", false),
        ("::1", true),
        ("[::1]", true),
        ("example.com", false),
        ("192.168.1.10", false),
        ("10.0.0.1", false),
        ("", false),
    ];

    for (host, expected) in cases {
        assert_eq!(
            is_loopback_relay_host(host),
            expected,
            "unexpected loopback classification for {host:?}"
        );
    }
}

#[test]
fn validate_relay_url_accepts_https_and_loopback_http_table() {
    let valid = [
        "https://relay.example.com",
        "https://relay.example.com:8443/",
        "http://localhost:3340",
        "http://127.0.0.1:3340",
        "http://[::1]:3340",
    ];

    for raw in valid {
        assert!(
            validate_relay_url(raw).is_ok(),
            "expected valid relay URL for {raw:?}"
        );
    }

    let list: Vec<String> = valid.iter().map(|s| (*s).to_owned()).collect();
    assert_eq!(
        validate_relay_urls(&list).expect("valid URL list").len(),
        valid.len()
    );
    assert_eq!(validate_relay_urls(&[]), Err(RelayUrlError::EmptyList));
}

#[test]
fn validate_relay_url_rejects_invalid_inputs_table() {
    assert_eq!(validate_relay_url(""), Err(RelayUrlError::EmptyUrl));
    assert_eq!(
        validate_relay_url("https://relay.example.com/path with space"),
        Err(RelayUrlError::ContainsWhitespace)
    );
    assert_eq!(
        validate_relay_url("https://relay.example.com/#frag"),
        Err(RelayUrlError::ContainsFragment)
    );
    assert_eq!(
        validate_relay_url("https://user:pass@relay.example.com"),
        Err(RelayUrlError::ContainsCredentials)
    );
    assert!(matches!(
        validate_relay_url("ftp://relay.example.com"),
        Err(RelayUrlError::UnsupportedScheme { .. })
    ));
    assert!(matches!(
        validate_relay_url("http://relay.example.com"),
        Err(RelayUrlError::InsecureNonLoopbackHttp { .. })
    ));
}

#[test]
fn connection_path_kind_and_classify_ip_path_table() {
    let kind_cases = [
        (ConnectionPathKind::LanDirect, "lan_direct", true),
        (
            ConnectionPathKind::WanDirectHolePunched,
            "wan_direct_hole_punched",
            true,
        ),
        (ConnectionPathKind::EncryptedRelay, "encrypted_relay", false),
    ];

    for (kind, wire, is_direct) in kind_cases {
        assert_eq!(kind.as_str(), wire);
        assert_eq!(kind.is_direct(), is_direct);
    }

    let ip_cases = [
        ("127.0.0.1", ConnectionPathKind::LanDirect),
        ("10.0.0.5", ConnectionPathKind::LanDirect),
        ("192.168.1.42", ConnectionPathKind::LanDirect),
        ("169.254.10.1", ConnectionPathKind::LanDirect),
        ("::1", ConnectionPathKind::LanDirect),
        ("fe80::1", ConnectionPathKind::LanDirect),
        ("fd12:3456::1", ConnectionPathKind::LanDirect),
        ("8.8.8.8", ConnectionPathKind::WanDirectHolePunched),
        ("1.1.1.1", ConnectionPathKind::WanDirectHolePunched),
        (
            "2606:4700:4700::1111",
            ConnectionPathKind::WanDirectHolePunched,
        ),
    ];

    for (raw_ip, expected) in ip_cases {
        let ip: IpAddr = raw_ip.parse().expect("valid IP literal");
        assert_eq!(classify_ip_path(ip), expected, "ip={raw_ip}");
    }
}

#[test]
fn path_telemetry_tracker_counts_transitions_and_enforces_capacity() {
    let mut tracker = PathTelemetryTracker::with_capacity(2);
    assert_eq!(tracker.current_path(), None);

    let t1 = tracker.observe_path(
        ConnectionPathKind::EncryptedRelay,
        Some(45),
        Some("relay.example:443".to_owned()),
        1_000,
    );
    assert!(t1.is_some());
    assert_eq!(
        tracker.current_path(),
        Some(ConnectionPathKind::EncryptedRelay)
    );
    assert_eq!(tracker.direct_upgrade_count(), 0);
    assert_eq!(tracker.relay_fallback_count(), 0);

    // Repeating the same path produces no new transition.
    let same = tracker.observe_path(
        ConnectionPathKind::EncryptedRelay,
        Some(40),
        Some("relay.example:443".to_owned()),
        1_500,
    );
    assert!(same.is_none());

    // Upgrade to direct WAN path.
    let t2 = tracker.observe_path(
        ConnectionPathKind::WanDirectHolePunched,
        Some(18),
        Some("198.51.100.2:4000".to_owned()),
        2_000,
    );
    assert!(t2.is_some());
    assert_eq!(tracker.direct_upgrade_count(), 1);
    assert_eq!(tracker.relay_fallback_count(), 0);

    // Fallback back to encrypted relay; ring capacity of 2 drops oldest transition.
    let t3 = tracker.observe_path(
        ConnectionPathKind::EncryptedRelay,
        Some(52),
        Some("relay.example:443".to_owned()),
        3_000,
    );
    assert!(t3.is_some());
    assert_eq!(tracker.direct_upgrade_count(), 1);
    assert_eq!(tracker.relay_fallback_count(), 1);
    assert_eq!(tracker.transitions().len(), 2);

    let snap = tracker.snapshot();
    assert_eq!(snap.current_path, Some(ConnectionPathKind::EncryptedRelay));
    assert_eq!(snap.last_rtt_ms, Some(52));
    assert_eq!(snap.direct_upgrade_count, 1);
    assert_eq!(snap.relay_fallback_count, 1);
    assert_eq!(snap.transitions.len(), 2);
}
