#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_config::Fanout;
use id_config::peers::{PeerClass, PeerEntry, PeerOperation};
use id_config::remotes::FanoutRemote;

fn make_peer(id: &str, timeout_ms: Option<u64>, scope: Option<&str>) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class: PeerClass::FullyTrusted,
        operations: vec![PeerOperation::QueryOut],
        relay_granted: false,
        scope: scope.map(str::to_owned),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
        timeout_ms,
        priority: None,
        overrides: BTreeMap::new(),
    }
}

#[test]
fn fanout_remote_serde_round_trip() {
    let remote = FanoutRemote {
        peer_id: "peer-1".to_owned(),
        priority: 10,
        relay: false,
        timeout_ms: Some(1_200),
        scope: Some("world-a".to_owned()),
    };
    let json = serde_json::to_string(&remote).unwrap();
    let decoded: FanoutRemote = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, remote);
}

#[test]
fn fanout_resolved_orders_and_inherits_peer_defaults() {
    let peers = vec![
        make_peer("peer-b", Some(2_000), Some("scope-b")),
        make_peer("peer-a", None, Some("scope-a")),
    ];
    let mut fanout = Fanout::default();
    fanout.remotes = vec![
        FanoutRemote {
            peer_id: "peer-b".to_owned(),
            priority: 20,
            relay: false,
            timeout_ms: None,
            scope: None,
        },
        FanoutRemote {
            peer_id: "peer-a".to_owned(),
            priority: 5,
            relay: false,
            timeout_ms: Some(900),
            scope: None,
        },
    ];
    let resolved = fanout.resolved(&peers);
    assert_eq!(resolved.remotes.len(), 2);
    assert_eq!(resolved.remotes[0].peer_id, "peer-a");
    assert_eq!(resolved.remotes[0].timeout_ms, Some(900));
    assert_eq!(resolved.remotes[0].scope.as_deref(), Some("scope-a"));
    assert_eq!(resolved.remotes[1].peer_id, "peer-b");
    assert_eq!(resolved.remotes[1].timeout_ms, Some(2_000));
}

#[test]
fn default_fanout_has_empty_remotes() {
    let resolved = Fanout::default().resolved(&[]);
    assert!(resolved.remotes.is_empty());
}
