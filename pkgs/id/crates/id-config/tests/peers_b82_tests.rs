#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::peers::{OperationOverride, PeerClass, PeerEntry, PeerOperation};

#[test]
fn peer_class_wire_names_and_default() {
    assert_eq!(PeerClass::default(), PeerClass::Unknown);
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");
}

#[test]
fn peer_operation_wire_names_and_serde_round_trip() {
    let ops = [
        (PeerOperation::SyncAccept, "sync.accept"),
        (PeerOperation::SyncSend, "sync.send"),
        (PeerOperation::QueryOut, "query.out"),
        (PeerOperation::QueryAnswer, "query.answer"),
        (PeerOperation::Relay, "relay"),
    ];
    for (op, expected) in ops {
        assert_eq!(op.as_str(), expected);
        let serialized = serde_json::to_string(&op).unwrap();
        assert_eq!(serialized, format!("\"{expected}\""));
        let decoded: PeerOperation = serde_json::from_str(&serialized).unwrap();
        assert_eq!(decoded, op);
    }
}

#[test]
fn peer_entry_serde_round_trip_with_override() {
    let mut overrides = BTreeMap::new();
    overrides.insert(
        PeerOperation::QueryOut,
        OperationOverride {
            adapter: Some("iroh".to_owned()),
            timeout_ms: Some(2_500),
        },
    );
    let entry = PeerEntry {
        peer_id: "peer-alpha".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![PeerOperation::SyncSend, PeerOperation::QueryOut],
        relay_granted: true,
        scope: Some("tenant-1".to_owned()),
        policy_version: 3,
        valid_from: None,
        expires_at: None,
        timeout_ms: Some(5_000),
        priority: Some(1),
        overrides,
    };
    let json = serde_json::to_string(&entry).unwrap();
    let parsed: PeerEntry = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, entry);
}
