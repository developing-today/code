#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::Fanout;
use id_config::peers::{PeerClass, PeerEntry, PeerOperation};
use id_config::remotes::FanoutRemote;

#[test]
fn fanout_remote_defaults_and_json_round_trip() {
    let raw = r#"{"peer_id":"peer-east","priority":5}"#;
    let remote: FanoutRemote = serde_json::from_str(raw).unwrap();
    assert_eq!(remote.peer_id, "peer-east");
    assert_eq!(remote.priority, 5);
    assert!(!remote.relay);
    assert_eq!(remote.timeout_ms, None);
    assert_eq!(remote.scope, None);

    let encoded = serde_json::to_string(&remote).unwrap();
    assert!(!encoded.contains("timeout_ms"));
    assert!(!encoded.contains("scope"));
}

#[test]
fn fanout_remote_rejects_unknown_fields() {
    let raw = r#"{"peer_id":"peer-east","priority":1,"unexpected":123}"#;
    let parsed: Result<FanoutRemote, _> = serde_json::from_str(raw);
    assert!(parsed.is_err());
}

#[test]
fn fanout_remote_preserves_optional_relay_timeout_and_scope() {
    let remote = FanoutRemote {
        peer_id: "peer-west".to_owned(),
        priority: 2,
        relay: true,
        timeout_ms: Some(1200),
        scope: Some("region-west".to_owned()),
    };
    let encoded = serde_json::to_string(&remote).unwrap();
    let decoded: FanoutRemote = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, remote);
}

#[test]
fn fanout_resolved_inherits_peer_scope_and_timeout_when_unspecified() {
    let peer = PeerEntry {
        peer_id: "peer-east".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![PeerOperation::QueryOut],
        relay_granted: true,
        scope: Some("tenant-x".to_owned()),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms: Some(900),
        priority: Some(1),
        overrides: BTreeMap::new(),
    };
    let fanout = Fanout {
        remotes: vec![FanoutRemote {
            peer_id: "peer-east".to_owned(),
            priority: 1,
            relay: false,
            timeout_ms: None,
            scope: None,
        }],
        ..Fanout::default()
    };
    let resolved = fanout.resolved(&[peer]);
    assert_eq!(resolved.remotes.len(), 1);
    assert_eq!(resolved.remotes[0].timeout_ms, Some(900));
    assert_eq!(resolved.remotes[0].scope.as_deref(), Some("tenant-x"));
}
