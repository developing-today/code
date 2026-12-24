#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError, PeerClass, PeerOperation};

#[test]
fn peer_class_and_operation_wire_names_are_stable() {
    assert_eq!(PeerClass::FullyTrusted.as_str(), "fully_trusted");
    assert_eq!(PeerClass::SendOnly.as_str(), "send_only");
    assert_eq!(PeerClass::AcceptSignedFrom.as_str(), "accept_signed_from");
    assert_eq!(PeerClass::Unknown.as_str(), "unknown");
    assert_eq!(PeerClass::default(), PeerClass::Unknown);

    assert_eq!(PeerOperation::SyncAccept.as_str(), "sync.accept");
    assert_eq!(PeerOperation::SyncSend.as_str(), "sync.send");
    assert_eq!(PeerOperation::QueryOut.as_str(), "query.out");
    assert_eq!(PeerOperation::QueryAnswer.as_str(), "query.answer");
    assert_eq!(PeerOperation::Relay.as_str(), "relay");
}

#[test]
fn valid_peer_entry_resolves_cleanly() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-peers",
  "revision": 1,
  "mode": "federated-relay",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 6, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 }},
  "peers": [
    {{
      "peer_id": "peer-1",
      "class": "fully_trusted",
      "operations": ["sync.accept", "sync.send", "query.out"],
      "relay_granted": true,
      "policy_version": 1,
      "overrides": {{
        "sync.send": {{ "adapter": "iroh", "timeout_ms": 1500 }}
      }}
    }}
  ]
}}"#
    );
    let doc = ConfigDocument::parse(&raw).unwrap();
    let resolved = doc.resolve().unwrap();
    assert_eq!(resolved.peers.len(), 1);
    assert_eq!(resolved.peers[0].peer_id, "peer-1");
}

#[test]
fn peer_class_conflict_and_ungranted_override_are_rejected() {
    let conflict = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-peer-conflict",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "peers": [
    {{
      "peer_id": "peer-send",
      "class": "send_only",
      "operations": ["sync.accept"],
      "policy_version": 1
    }}
  ]
}}"#
    );
    let doc = ConfigDocument::parse(&conflict).unwrap();
    assert!(matches!(
        doc.resolve(),
        Err(ConfigError::PeerClassConflict { .. })
    ));

    let bad_override = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-peer-override",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "peers": [
    {{
      "peer_id": "peer-1",
      "class": "fully_trusted",
      "operations": ["sync.send"],
      "policy_version": 1,
      "overrides": {{
        "query.out": {{ "timeout_ms": 500 }}
      }}
    }}
  ]
}}"#
    );
    let doc2 = ConfigDocument::parse(&bad_override).unwrap();
    assert!(matches!(
        doc2.resolve(),
        Err(ConfigError::InvalidOperationOverride { .. })
    ));
}
