#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{ConfigDocument, ConfigError, FanoutRemote, PER_PEER_TIMEOUT_MS_LIMIT};

#[test]
fn fanout_remote_timeout_fallback_and_deadline_clamping() {
    let explicit = FanoutRemote {
        peer_id: "peer-a".to_owned(),
        priority: 1,
        relay: true,
        timeout_ms: Some(4_000),
        scope: Some("tenant:alpha".to_owned()),
    };
    assert!(explicit.can_relay());
    assert!(explicit.has_explicit_timeout());
    assert!(explicit.has_explicit_scope());
    assert_eq!(
        explicit.effective_timeout_ms(Some(2_000), 1_000, 10_000),
        4_000
    );
    assert_eq!(
        explicit.effective_timeout_ms(Some(2_000), 1_000, 2_500),
        2_500
    );
    assert_eq!(explicit.scope_or(Some("fallback")), Some("tenant:alpha"));

    let inherited = FanoutRemote {
        peer_id: "peer-b".to_owned(),
        priority: 2,
        relay: false,
        timeout_ms: None,
        scope: None,
    };
    assert!(!inherited.can_relay());
    assert!(!inherited.has_explicit_timeout());
    assert!(!inherited.has_explicit_scope());
    assert_eq!(
        inherited.effective_timeout_ms(Some(3_000), 5_000, 10_000),
        3_000
    );
    assert_eq!(inherited.effective_timeout_ms(None, 5_000, 10_000), 5_000);
    assert_eq!(inherited.effective_timeout_ms(None, 5_000, 1_500), 1_500);
    assert_eq!(inherited.scope_or(Some("peer-scope")), Some("peer-scope"));
    assert_eq!(inherited.scope_or(None), None);
}

#[test]
fn config_document_rejects_unknown_duplicate_and_unaskable_remotes() {
    let unknown_peer = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "fanout": {
            "remotes": [{ "peer_id": "ghost", "priority": 0 }]
        }
    }"#;
    let doc = ConfigDocument::parse(unknown_peer).expect("parses");
    // ConfigError carries no PartialEq: match the variant and payload.
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::UnknownRemotePeer(peer)) if peer == "ghost"
    ));

    let send_only_remote = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "peers": [{ "peer_id": "sink", "class": "send_only", "policy_version": 1 }],
        "fanout": {
            "remotes": [{ "peer_id": "sink", "priority": 0 }]
        }
    }"#;
    let doc = ConfigDocument::parse(send_only_remote).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::RemoteNotAskable { peer_id, .. }) if peer_id == "sink"
    ));

    let duplicate_remote = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "peers": [{
            "peer_id": "hub",
            "class": "fully_trusted",
            "operations": ["query.out"],
            "policy_version": 1
        }],
        "fanout": {
            "remotes": [
                { "peer_id": "hub", "priority": 1 },
                { "peer_id": "hub", "priority": 2 }
            ]
        }
    }"#;
    let doc = ConfigDocument::parse(duplicate_remote).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::DuplicateRemote(peer)) if peer == "hub"
    ));
}

#[test]
fn config_document_enforces_relay_grant_timeout_bounds_and_priority_ordering() {
    let ungranted_relay = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "peers": [{
            "peer_id": "edge",
            "class": "fully_trusted",
            "operations": ["query.out"],
            "relay_granted": false,
            "policy_version": 1
        }],
        "fanout": {
            "remotes": [{ "peer_id": "edge", "priority": 0, "relay": true }]
        }
    }"#;
    let doc = ConfigDocument::parse(ungranted_relay).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::RemoteRelayNotGranted(peer)) if peer == "edge"
    ));

    let over_timeout = format!(
        r#"{{
            "schema_version": 1,
            "config_id": "cfg-2000z",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/1.0"],
            "ceilings": {{ "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 }},
            "peers": [{{
                "peer_id": "edge",
                "class": "fully_trusted",
                "operations": ["query.out"],
                "policy_version": 1
            }}],
            "fanout": {{
                "remotes": [{{
                    "peer_id": "edge",
                    "priority": 0,
                    "timeout_ms": {}
                }}]
            }}
        }}"#,
        PER_PEER_TIMEOUT_MS_LIMIT + 1
    );
    let doc = ConfigDocument::parse(&over_timeout).expect("parses");
    assert!(matches!(
        doc.validate(),
        Err(ConfigError::OutOfRange {
            field: "fanout.remotes[].timeout_ms",
            value,
            limit,
        }) if value == PER_PEER_TIMEOUT_MS_LIMIT + 1 && limit == PER_PEER_TIMEOUT_MS_LIMIT
    ));

    let valid = r#"{
        "schema_version": 1,
        "config_id": "cfg-2000z",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/1.0"],
        "ceilings": { "max_hops": 4, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 },
        "peers": [
            { "peer_id": "slow", "class": "fully_trusted", "operations": ["query.out"], "timeout_ms": 9000, "scope": "s-slow", "policy_version": 1 },
            { "peer_id": "fast-a", "class": "fully_trusted", "operations": ["query.out"], "relay_granted": true, "scope": "s-a", "policy_version": 1 },
            { "peer_id": "fast-b", "class": "accept_signed_from", "operations": ["query.out"], "scope": "s-b", "policy_version": 1 }
        ],
        "fanout": {
            "deadline_ms": 5000,
            "per_peer_timeout_ms": 3000,
            "remotes": [
                { "peer_id": "slow", "priority": 10 },
                { "peer_id": "fast-a", "priority": 1, "relay": true },
                { "peer_id": "fast-b", "priority": 1, "timeout_ms": 1200 }
            ]
        }
    }"#;
    let resolved = ConfigDocument::parse(valid)
        .expect("parses")
        .resolve()
        .expect("resolves");
    let order: Vec<&str> = resolved
        .fanout
        .remotes
        .iter()
        .map(|r| r.peer_id.as_str())
        .collect();
    assert_eq!(order, vec!["fast-a", "fast-b", "slow"]);
    assert_eq!(resolved.fanout.remotes[0].timeout_ms, Some(3_000));
    assert_eq!(resolved.fanout.remotes[1].timeout_ms, Some(1_200));
    assert_eq!(resolved.fanout.remotes[2].timeout_ms, Some(5_000));
}
