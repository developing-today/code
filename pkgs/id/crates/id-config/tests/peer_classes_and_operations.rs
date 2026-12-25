#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{ConfigDocument, ConfigError, PeerClass, PeerEntry, PeerOperation};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-peers",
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

fn peer(id: &str, class: PeerClass, ops: Vec<PeerOperation>) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class,
        operations: ops,
        relay_granted: false,
        scope: None,
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: None,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn peer_class_and_operation_wire_names_and_defaults() {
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

    for op in [
        PeerOperation::SyncAccept,
        PeerOperation::SyncSend,
        PeerOperation::QueryOut,
        PeerOperation::QueryAnswer,
        PeerOperation::Relay,
    ] {
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(json, format!("\"{}\"", op.as_str()));
        assert_eq!(serde_json::from_str::<PeerOperation>(&json).unwrap(), op);
    }
}

#[test]
fn peer_identity_scope_and_duplicate_checks() {
    let mut doc = base_doc();
    doc.peers.push(peer(" ", PeerClass::Unknown, vec![]));
    assert!(matches!(doc.validate(), Err(ConfigError::EmptyPeerId)));

    let mut doc = base_doc();
    let mut p = peer("peer-a", PeerClass::Unknown, vec![]);
    p.scope = Some("  ".to_owned());
    doc.peers.push(p);
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::EmptyPeerScope(ref id)) if id == "peer-a"
    ));

    let mut doc = base_doc();
    doc.peers.push(peer("peer-a", PeerClass::Unknown, vec![]));
    doc.peers.push(peer("peer-a", PeerClass::Unknown, vec![]));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicatePeer(ref id)) if id == "peer-a"
    ));

    let mut doc = base_doc();
    doc.peers.push(peer(
        "peer-a",
        PeerClass::FullyTrusted,
        vec![PeerOperation::QueryOut, PeerOperation::QueryOut],
    ));
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicatePeerOperation {
            operation: "query.out",
            ..
        })
    ));
}

#[test]
fn resolved_peers_and_operations_are_sorted_deterministically() {
    let mut doc = base_doc();
    doc.peers.push(peer(
        "peer-z",
        PeerClass::FullyTrusted,
        vec![PeerOperation::QueryAnswer, PeerOperation::SyncAccept],
    ));
    doc.peers.push(peer(
        "peer-a",
        PeerClass::SendOnly,
        vec![PeerOperation::SyncSend],
    ));

    let resolved = doc.resolve().unwrap();
    assert_eq!(resolved.peers[0].peer_id, "peer-a");
    assert_eq!(resolved.peers[1].peer_id, "peer-z");
    assert_eq!(
        resolved.peers[1].operations,
        vec![PeerOperation::SyncAccept, PeerOperation::QueryAnswer]
    );
}
