#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::remotes` (Refs #10192).

use id_config::{ConfigDocument, ConfigError};

#[test]
fn fanout_remotes_sort_by_priority_and_inherit_peer_scope_and_clamped_timeout() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "remotes-sort",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 5, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 8},
        "peers": [
            {
                "peer_id": "slow-peer",
                "class": "fully_trusted",
                "operations": ["query.out"],
                "scope": "tenant-a",
                "policy_version": 1
            },
            {
                "peer_id": "fast-peer",
                "class": "fully_trusted",
                "operations": ["query.out"],
                "relay_granted": true,
                "policy_version": 1
            }
        ],
        "fanout": {
            "deadline_ms": 1500,
            "per_peer_timeout_ms": 2000,
            "remotes": [
                {"peer_id": "slow-peer", "priority": 20},
                {"peer_id": "fast-peer", "priority": 5, "relay": true}
            ]
        }
    }"#;
    let resolved = ConfigDocument::parse(raw)
        .expect("parses")
        .resolve()
        .expect("resolves");
    assert_eq!(resolved.fanout.per_peer_timeout_ms, 1500);
    assert_eq!(resolved.fanout.remotes.len(), 2);
    assert_eq!(resolved.fanout.remotes[0].peer_id, "fast-peer");
    assert!(resolved.fanout.remotes[0].relay);
    assert_eq!(resolved.fanout.remotes[0].timeout_ms, Some(1500));
    assert_eq!(resolved.fanout.remotes[1].peer_id, "slow-peer");
    assert_eq!(
        resolved.fanout.remotes[1].scope.as_deref(),
        Some("tenant-a")
    );
}

#[test]
fn fanout_remote_rejects_unknown_peer() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "unknown-remote",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2},
        "fanout": {
            "remotes": [{"peer_id": "missing-peer", "priority": 1}]
        }
    }"#;
    let err = ConfigDocument::parse(raw)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err, ConfigError::UnknownRemotePeer(ref id) if id == "missing-peer"));
}

#[test]
fn fanout_remote_rejects_relay_without_relay_granted() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "ungranted-relay",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/1"],
        "ceilings": {"max_hops": 5, "max_bytes": 4096, "max_time_ms": 5000, "max_fan_out": 8},
        "peers": [
            {
                "peer_id": "no-relay",
                "class": "fully_trusted",
                "operations": ["query.out"],
                "relay_granted": false,
                "policy_version": 1
            }
        ],
        "fanout": {
            "remotes": [{"peer_id": "no-relay", "priority": 1, "relay": true}]
        }
    }"#;
    let err = ConfigDocument::parse(raw)
        .expect("parses")
        .validate()
        .unwrap_err();
    assert!(matches!(err, ConfigError::RemoteRelayNotGranted(ref id) if id == "no-relay"));
}
