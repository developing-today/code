//! Integration tests for `id_config` `fanout.remotes[]` priority, timeout clamping, and validation.
//!
//! Refs #9111, #9144, #10194.

use id_config::{ConfigDocument, ConfigError, PER_PEER_TIMEOUT_MS_LIMIT};

fn parse_and_resolve(json: &str) -> Result<id_config::ResolvedConfig, ConfigError> {
    ConfigDocument::parse(json)?.resolve()
}

#[test]
fn fanout_remotes_sort_stably_by_priority_and_clamp_effective_timeouts() {
    let raw = r#"{
        "schema_version": 1,
        "config_id": "fleet-fanout",
        "revision": 1,
        "mode": "federated-relay",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 8, "max_bytes": 4096, "max_time_ms": 10000, "max_fan_out": 8},
        "peers": [
            {
                "peer_id": "peer-slow", "policy_version": 1,
                "class": "fully_trusted",
                "operations": ["query.out", "relay"],
                "relay_granted": true,
                "timeout_ms": 2500,
                "scope": "region:us-west"
            },
            {
                "peer_id": "peer-fast", "policy_version": 1,
                "class": "accept_signed_from",
                "operations": ["query.out"],
                "timeout_ms": 400,
                "scope": "region:us-east"
            },
            {
                "peer_id": "peer-default", "policy_version": 1,
                "class": "accept_signed_from",
                "operations": ["query.out"]
            }
        ],
        "fanout": {
            "deadline_ms": 1200,
            "per_peer_timeout_ms": 1800,
            "peer_breadth": 4,
            "remotes": [
                {"peer_id": "peer-slow", "priority": 20, "relay": true},
                {"peer_id": "peer-fast", "priority": 10, "scope": "override:edge"},
                {"peer_id": "peer-default", "priority": 10, "timeout_ms": 900}
            ]
        }
    }"#;

    let res = parse_and_resolve(raw);
    assert!(
        res.is_ok(),
        "happy-path fanout document must resolve: {res:?}"
    );
    let Ok(resolved) = res else {
        return;
    };

    // fanout.per_peer_timeout_ms (1800) clamps to deadline_ms (1200).
    assert_eq!(resolved.fanout.deadline_ms, 1200);
    assert_eq!(resolved.fanout.per_peer_timeout_ms, 1200);
    assert_eq!(resolved.fanout.remotes.len(), 3);

    // Priority 10 ties keep list order (peer-fast before peer-default), then priority 20 (peer-slow).
    assert_eq!(resolved.fanout.remotes[0].peer_id, "peer-fast");
    assert_eq!(resolved.fanout.remotes[0].timeout_ms, Some(400));
    assert_eq!(
        resolved.fanout.remotes[0].scope.as_deref(),
        Some("override:edge")
    );
    assert!(!resolved.fanout.remotes[0].can_relay());

    assert_eq!(resolved.fanout.remotes[1].peer_id, "peer-default");
    assert_eq!(resolved.fanout.remotes[1].timeout_ms, Some(900));
    assert_eq!(resolved.fanout.remotes[1].scope, None);

    // peer-slow inherits peer.timeout_ms (2500), which clamps to deadline_ms (1200).
    assert_eq!(resolved.fanout.remotes[2].peer_id, "peer-slow");
    assert_eq!(resolved.fanout.remotes[2].timeout_ms, Some(1200));
    assert_eq!(
        resolved.fanout.remotes[2].scope.as_deref(),
        Some("region:us-west")
    );
    assert!(resolved.fanout.remotes[2].can_relay());
}

#[test]
fn fanout_remotes_reject_unknown_duplicate_unaskable_and_ungranted_relay() {
    let unknown_peer = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "fanout": {"remotes": [{"peer_id": "missing", "priority": 1}]}
    }"#;
    assert!(matches!(
        parse_and_resolve(unknown_peer),
        Err(ConfigError::UnknownRemotePeer(ref id)) if id == "missing"
    ));

    let duplicate_remote = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "peers": [{"peer_id": "p1", "policy_version": 1, "class": "accept_signed_from", "operations": ["query.out"]}],
        "fanout": {"remotes": [
            {"peer_id": "p1", "priority": 1},
            {"peer_id": "p1", "priority": 2}
        ]}
    }"#;
    assert!(matches!(
        parse_and_resolve(duplicate_remote),
        Err(ConfigError::DuplicateRemote(ref id)) if id == "p1"
    ));

    let send_only_remote = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "peers": [{"peer_id": "p-send", "policy_version": 1, "class": "send_only", "operations": ["sync.send"]}],
        "fanout": {"remotes": [{"peer_id": "p-send", "priority": 1}]}
    }"#;
    assert!(matches!(
        parse_and_resolve(send_only_remote),
        Err(ConfigError::RemoteNotAskable { ref peer_id, .. }) if peer_id == "p-send"
    ));

    let no_query_out = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "peers": [{"peer_id": "p-noq", "policy_version": 1, "class": "accept_signed_from", "operations": ["sync.accept"]}],
        "fanout": {"remotes": [{"peer_id": "p-noq", "priority": 1}]}
    }"#;
    assert!(matches!(
        parse_and_resolve(no_query_out),
        Err(ConfigError::RemoteNotAskable { ref peer_id, .. }) if peer_id == "p-noq"
    ));

    let relay_denied = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "peers": [{"peer_id": "p-norelay", "policy_version": 1, "class": "fully_trusted", "operations": ["query.out"]}],
        "fanout": {"remotes": [{"peer_id": "p-norelay", "priority": 1, "relay": true}]}
    }"#;
    assert!(matches!(
        parse_and_resolve(relay_denied),
        Err(ConfigError::RemoteRelayNotGranted(ref id)) if id == "p-norelay"
    ));
}

#[test]
fn fanout_remotes_reject_out_of_range_timeout_and_empty_scope() {
    let over_limit = PER_PEER_TIMEOUT_MS_LIMIT + 1;
    let bad_timeout = format!(
        r#"{{
            "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {{"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2}},
            "peers": [{{"peer_id": "p1", "policy_version": 1, "class": "accept_signed_from", "operations": ["query.out"]}}],
            "fanout": {{"remotes": [{{"peer_id": "p1", "priority": 1, "timeout_ms": {over_limit}}}]}}
        }}"#
    );
    assert!(matches!(
        parse_and_resolve(&bad_timeout),
        Err(ConfigError::OutOfRange {
            field: "fanout.remotes[].timeout_ms",
            value,
            limit,
        }) if value == over_limit && limit == PER_PEER_TIMEOUT_MS_LIMIT
    ));

    let empty_scope = r#"{
        "schema_version": 1, "config_id": "f", "revision": 1, "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 1024, "max_time_ms": 5000, "max_fan_out": 2},
        "peers": [{"peer_id": "p1", "policy_version": 1, "class": "accept_signed_from", "operations": ["query.out"]}],
        "fanout": {"remotes": [{"peer_id": "p1", "priority": 1, "scope": "   "}]}
    }"#;
    assert!(matches!(
        parse_and_resolve(empty_scope),
        Err(ConfigError::EmptyRemoteScope(ref id)) if id == "p1"
    ));
}
