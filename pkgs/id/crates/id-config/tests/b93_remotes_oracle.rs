#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{CONFIG_SCHEMA_VERSION, ConfigDocument, ConfigError};

#[test]
fn fanout_remotes_sort_by_priority_and_inherit_clamped_timeout() {
    let raw = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-remotes",
  "revision": 1,
  "mode": "federated-relay",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 6, "max_bytes": 1048576, "max_time_ms": 5000, "max_fan_out": 4 }},
  "peers": [
    {{ "peer_id": "p-slow", "class": "fully_trusted", "operations": ["query.out"], "relay_granted": true, "policy_version": 1 }},
    {{ "peer_id": "p-fast", "class": "accept_signed_from", "operations": ["query.out"], "policy_version": 1 }}
  ],
  "fanout": {{
    "deadline_ms": 1500,
    "per_peer_timeout_ms": 3000,
    "remotes": [
      {{ "peer_id": "p-slow", "priority": 20, "relay": true }},
      {{ "peer_id": "p-fast", "priority": 5, "relay": false }}
    ]
  }}
}}"#
    );
    let resolved = ConfigDocument::parse(&raw).unwrap().resolve().unwrap();
    assert_eq!(resolved.fanout.per_peer_timeout_ms, 1500);
    assert_eq!(resolved.fanout.remotes.len(), 2);
    assert_eq!(resolved.fanout.remotes[0].peer_id, "p-fast");
    assert_eq!(resolved.fanout.remotes[1].peer_id, "p-slow");
}

#[test]
fn fanout_remote_rejects_unknown_peer_and_unaskable_send_only_peer() {
    let unknown = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-rem-unk",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "fanout": {{ "remotes": [{{ "peer_id": "ghost", "priority": 1 }}] }}
}}"#
    );
    assert!(matches!(
        ConfigDocument::parse(&unknown).unwrap().resolve(),
        Err(ConfigError::UnknownRemotePeer(_))
    ));

    let unaskable = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-rem-send",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "peers": [
    {{ "peer_id": "p-out", "class": "send_only", "operations": ["sync.send"], "policy_version": 1 }}
  ],
  "fanout": {{ "remotes": [{{ "peer_id": "p-out", "priority": 1 }}] }}
}}"#
    );
    assert!(matches!(
        ConfigDocument::parse(&unaskable).unwrap().resolve(),
        Err(ConfigError::RemoteNotAskable { .. })
    ));
}

#[test]
fn fanout_remote_rejects_relay_when_peer_lacks_relay_grant() {
    let no_relay = format!(
        r#"{{
  "schema_version": {CONFIG_SCHEMA_VERSION},
  "config_id": "cfg-rem-relay",
  "revision": 1,
  "mode": "single-node",
  "protocol_versions": ["id/1.0"],
  "ceilings": {{ "max_hops": 4, "max_bytes": 1024, "max_time_ms": 1000, "max_fan_out": 2 }},
  "peers": [
    {{ "peer_id": "p-1", "class": "fully_trusted", "operations": ["query.out"], "relay_granted": false, "policy_version": 1 }}
  ],
  "fanout": {{ "remotes": [{{ "peer_id": "p-1", "priority": 1, "relay": true }}] }}
}}"#
    );
    assert!(matches!(
        ConfigDocument::parse(&no_relay).unwrap().resolve(),
        Err(ConfigError::RemoteRelayNotGranted(_))
    ));
}
