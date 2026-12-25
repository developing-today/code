#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{ConfigDocument, PeerClass, PeerOperation};

#[test]
fn peer_class_and_operation_wire_names_are_stable() {
    assert_eq!(PeerClass::default(), PeerClass::Unknown);
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");

    assert_eq!(PeerOperation::SyncAccept.as_str(), "sync.accept");
    assert_eq!(PeerOperation::SyncSend.as_str(), "sync.send");
    assert_eq!(PeerOperation::QueryOut.as_str(), "query.out");
    assert_eq!(PeerOperation::QueryAnswer.as_str(), "query.answer");
    assert_eq!(PeerOperation::Relay.as_str(), "relay");
}

#[test]
fn peer_entries_resolve_in_canonical_sorted_order() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-peers-b91",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 8},
        "peers": [
            {"peer_id": "peer-z", "class": "send_only", "operations": ["sync.send"], "relay_granted": false, "policy_version": 1},
            {"peer_id": "peer-a", "class": "accept_signed_from", "operations": ["sync.accept"], "relay_granted": false, "policy_version": 1}
        ]
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    let resolved = doc.resolve().expect("valid peers resolve");
    let ids: Vec<&str> = resolved.peers.iter().map(|p| p.peer_id.as_str()).collect();
    assert_eq!(ids, vec!["peer-a", "peer-z"]);
}

#[test]
fn send_only_peer_cannot_configure_sync_accept() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-peers-conflict",
        "revision": 1,
        "mode": "hosted-tenant",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 8},
        "peers": [
            {"peer_id": "peer-bad", "class": "send_only", "operations": ["sync.accept"], "relay_granted": false, "policy_version": 1}
        ]
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    assert!(doc.resolve().is_err());
}
