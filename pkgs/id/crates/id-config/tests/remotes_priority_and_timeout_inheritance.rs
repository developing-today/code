#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_config::{ConfigDocument, FanoutRemote, PeerClass, PeerEntry, PeerOperation};

fn base_doc() -> ConfigDocument {
    ConfigDocument::parse(
        r#"{
            "schema_version": 1,
            "config_id": "cfg-remotes-inherit",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["id/2"],
            "ceilings": {
                "max_hops": 4,
                "max_bytes": 1024,
                "max_time_ms": 5000,
                "max_fan_out": 4
            },
            "fanout": {
                "deadline_ms": 2500,
                "per_peer_timeout_ms": 1800,
                "peer_breadth": 4
            }
        }"#,
    )
    .unwrap()
}

fn peer(id: &str, timeout_ms: Option<u64>, scope: Option<&str>) -> PeerEntry {
    PeerEntry {
        peer_id: id.to_owned(),
        class: PeerClass::AcceptSignedFrom,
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
fn remotes_sort_stably_by_priority_and_inherit_timeout_and_scope() {
    let mut doc = base_doc();
    doc.peers = vec![
        peer("p-own", Some(900), Some("peer-scope")),
        peer("p-peer-t", Some(1200), Some("inherited-scope")),
        peer("p-default-t", None, None),
        peer("p-clamped", Some(4000), None),
    ];
    doc.fanout.remotes = vec![
        FanoutRemote {
            peer_id: "p-clamped".to_owned(),
            priority: 20,
            relay: false,
            timeout_ms: None,
            scope: None,
        },
        FanoutRemote {
            peer_id: "p-peer-t".to_owned(),
            priority: 10,
            relay: false,
            timeout_ms: None,
            scope: None,
        },
        FanoutRemote {
            peer_id: "p-own".to_owned(),
            priority: 10,
            relay: false,
            timeout_ms: Some(600),
            scope: Some("remote-scope".to_owned()),
        },
        FanoutRemote {
            peer_id: "p-default-t".to_owned(),
            priority: 5,
            relay: false,
            timeout_ms: None,
            scope: None,
        },
    ];

    let resolved = doc.resolve().unwrap();
    let ids: Vec<&str> = resolved
        .fanout
        .remotes
        .iter()
        .map(|r| r.peer_id.as_str())
        .collect();
    assert_eq!(ids, vec!["p-default-t", "p-peer-t", "p-own", "p-clamped"]);

    assert_eq!(resolved.fanout.remotes[0].timeout_ms, Some(1800));
    assert_eq!(resolved.fanout.remotes[0].scope, None);

    assert_eq!(resolved.fanout.remotes[1].timeout_ms, Some(1200));
    assert_eq!(
        resolved.fanout.remotes[1].scope.as_deref(),
        Some("inherited-scope")
    );

    assert_eq!(resolved.fanout.remotes[2].timeout_ms, Some(600));
    assert_eq!(
        resolved.fanout.remotes[2].scope.as_deref(),
        Some("remote-scope")
    );

    // Peer timeout 4000 is clamped to fanout.deadline_ms 2500.
    assert_eq!(resolved.fanout.remotes[3].timeout_ms, Some(2500));
}
