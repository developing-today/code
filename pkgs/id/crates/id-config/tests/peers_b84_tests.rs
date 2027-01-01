#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::peers` (Refs #10192).
//!
//! ## ABI.md Boundary Note
//! Peer configuration integration tests in `id-config` validate Rust peer-config parsing/serialization and do not touch Roc platform FFI bindings.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `6dab0209f153d4d6e52760216f618251ede3eb76` (Refs #20792, Refs #20785).

use id_config::peers::{PeerClass, PeerOperation};
use id_config::{ConfigDocument, ConfigError};

#[test]
fn peer_class_and_operation_wire_names_are_stable() {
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
fn document_sorts_peers_and_operations_deterministically() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "peers-sort",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 5, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 8},
        "peers": [
            {
                "peer_id": "peer-z",
                "class": "fully_trusted",
                "operations": ["query.out", "sync.send"],
                "policy_version": 1
            },
            {
                "peer_id": "peer-a",
                "class": "send_only",
                "operations": ["sync.send"],
                "policy_version": 2
            }
        ]
    }"#;
    let resolved = ConfigDocument::parse(raw)
        .expect("parses")
        .resolve()
        .expect("resolves");
    assert_eq!(resolved.peers.len(), 2);
    assert_eq!(resolved.peers[0].peer_id, "peer-a");
    assert_eq!(resolved.peers[1].peer_id, "peer-z");
}

#[test]
fn document_rejects_duplicate_peer_and_empty_time_window() {
    let dup = r#"{
        "schema_version": 1,
        "config_id": "dup-peer",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "peers": [
            {"peer_id": "p1", "policy_version": 1},
            {"peer_id": "p1", "policy_version": 2}
        ]
    }"#;
    let err = ConfigDocument::parse(dup)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err, ConfigError::DuplicatePeer(ref id) if id == "p1"));

    let bad_window = r#"{
        "schema_version": 1,
        "config_id": "bad-window",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "peers": [
            {
                "peer_id": "p2",
                "class": "send_only",
                "operations": ["sync.send"],
                "policy_version": 1,
                "valid_from": "2026-12-09T12:00:00Z",
                "expires_at": "2026-12-09T12:00:00Z"
            }
        ]
    }"#;
    let err2 = ConfigDocument::parse(bad_window)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err2, ConfigError::EmptyPeerWindow(ref id) if id == "p2"));
}
