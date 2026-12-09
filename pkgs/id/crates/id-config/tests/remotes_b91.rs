#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::ConfigDocument;

#[test]
fn fanout_remotes_sort_by_priority_and_clamp_per_peer_timeout() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-remotes-b91",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 6, "max_bytes": 65536, "max_time_ms": 10000, "max_fan_out": 8},
        "peers": [
            {"peer_id": "peer-slow", "class": "fully_trusted", "operations": ["query.out"], "relay_granted": false, "policy_version": 1},
            {"peer_id": "peer-fast", "class": "fully_trusted", "operations": ["query.out"], "relay_granted": false, "policy_version": 1}
        ],
        "fanout": {
            "deadline_ms": 1500,
            "per_peer_timeout_ms": 3000,
            "peer_breadth": 2,
            "remotes": [
                {"peer_id": "peer-slow", "priority": 20, "relay": false},
                {"peer_id": "peer-fast", "priority": 5, "relay": false}
            ]
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    let resolved = doc.resolve().expect("valid fanout resolves");
    assert_eq!(resolved.fanout.per_peer_timeout_ms, 1500);
    let ordered: Vec<&str> = resolved
        .fanout
        .remotes
        .iter()
        .map(|r| r.peer_id.as_str())
        .collect();
    assert_eq!(ordered, vec!["peer-fast", "peer-slow"]);
}

#[test]
fn fanout_remote_for_unknown_peer_is_rejected() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-remotes-missing",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 6, "max_bytes": 65536, "max_time_ms": 10000, "max_fan_out": 8},
        "fanout": {
            "remotes": [
                {"peer_id": "ghost-peer", "priority": 1, "relay": false}
            ]
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    assert!(doc.resolve().is_err());
}

#[test]
fn fanout_out_of_range_deadline_or_breadth_is_rejected() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "cfg-remotes-oor",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 4, "max_bytes": 65536, "max_time_ms": 5000, "max_fan_out": 4},
        "fanout": {
            "deadline_ms": 999999
        }
    }"#;
    let doc: ConfigDocument = serde_json::from_str(raw).expect("valid JSON");
    assert!(doc.resolve().is_err());
}
