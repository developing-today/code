#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::peers::{OperationOverride, PeerClass, PeerEntry, PeerOperation};

#[test]
fn peer_class_default_is_unknown_and_strings_are_stable() {
    assert_eq!(PeerClass::default(), PeerClass::Unknown);
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");
}

#[test]
fn peer_operation_strings_and_serde_names_match() {
    let ops = [
        (PeerOperation::SyncAccept, "sync.accept"),
        (PeerOperation::SyncSend, "sync.send"),
        (PeerOperation::QueryOut, "query.out"),
        (PeerOperation::QueryAnswer, "query.answer"),
        (PeerOperation::Relay, "relay"),
    ];
    for (op, expected) in ops {
        assert_eq!(op.as_str(), expected);
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(json, format!("\"{expected}\""));
        let decoded: PeerOperation = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, op);
    }
}

#[test]
fn peer_entry_omits_empty_overrides_and_round_trips_non_empty() {
    let minimal = PeerEntry {
        peer_id: "peer-alpha".to_owned(),
        class: PeerClass::AcceptSignedFrom,
        operations: vec![PeerOperation::SyncAccept],
        relay_granted: false,
        scope: Some("tenant-a".to_owned()),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: Some(2500),
        priority: Some(10),
        overrides: BTreeMap::new(),
    };
    let encoded_min = serde_json::to_string(&minimal).unwrap();
    assert!(!encoded_min.contains("\"overrides\""));
    let decoded_min: PeerEntry = serde_json::from_str(&encoded_min).unwrap();
    assert_eq!(decoded_min, minimal);

    let mut with_override = minimal;
    with_override.overrides.insert(
        PeerOperation::SyncAccept,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: Some(1000),
        },
    );
    let encoded_ov = serde_json::to_string(&with_override).unwrap();
    assert!(encoded_ov.contains("\"overrides\""));
    let decoded_ov: PeerEntry = serde_json::from_str(&encoded_ov).unwrap();
    assert_eq!(decoded_ov, with_override);
}

#[test]
fn peer_entry_rejects_unknown_fields() {
    let raw = r#"{"peer_id":"p1","policy_version":1,"rogue":true}"#;
    let parsed: Result<PeerEntry, _> = serde_json::from_str(raw);
    assert!(parsed.is_err());
}
