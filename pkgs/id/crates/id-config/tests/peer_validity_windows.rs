#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{ConfigDocument, ConfigError, PER_PEER_TIMEOUT_MS_LIMIT, PeerClass, PeerEntry};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-windows",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 1024,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }
        }"#,
    )
    .unwrap()
}

fn peer_with_window(from: Option<&str>, until: Option<&str>, timeout_ms: Option<u64>) -> PeerEntry {
    PeerEntry {
        peer_id: "peer-w".to_owned(),
        class: PeerClass::Unknown,
        operations: vec![],
        relay_granted: false,
        scope: None,
        policy_version: 1,
        valid_from: from.map(str::to_owned),
        expires_at: until.map(str::to_owned),
        timeout_ms,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn valid_rfc3339_windows_including_offsets_and_leap_day_pass() {
    let mut doc = base_doc();
    doc.peers.push(peer_with_window(
        Some("2024-02-29T00:00:00.250Z"),
        Some("2024-02-29T02:00:00+01:00"),
        Some(1_500),
    ));
    assert!(doc.validate().is_ok());
}

#[test]
fn invalid_instants_empty_windows_and_bad_timeouts_are_rejected() {
    let mut doc = base_doc();
    doc.peers
        .push(peer_with_window(Some("2023-02-29T00:00:00Z"), None, None));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::InvalidPeerInstant {
            field: "valid_from",
            ..
        })
    ));

    let mut doc = base_doc();
    doc.peers
        .push(peer_with_window(None, Some("not-a-timestamp"), None));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::InvalidPeerInstant {
            field: "expires_at",
            ..
        })
    ));

    // Equal timestamps (after timezone normalization) produce an empty window.
    let mut doc = base_doc();
    doc.peers.push(peer_with_window(
        Some("2026-06-01T12:00:00Z"),
        Some("2026-06-01T14:00:00+02:00"),
        None,
    ));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyPeerWindow(ref id)) if id == "peer-w"
    ));

    for bad_timeout in [0, PER_PEER_TIMEOUT_MS_LIMIT + 1] {
        let mut doc = base_doc();
        doc.peers
            .push(peer_with_window(None, None, Some(bad_timeout)));
        assert!(matches!(
            doc.validate(),
            Err(ConfigError::OutOfRange {
                field: "peers[].timeout_ms",
                ..
            })
        ));
    }
}
