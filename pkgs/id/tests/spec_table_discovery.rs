//! Spec-derived table tests for `id_core::discovery`.
//!
//! Covers discovery constants, `DefaultsMode`, `DefaultsProvenance::describe`,
//! `resolve_config` bootstrap deduplication and topic-pair validation, and
//! `PeerDiscovery` insertion, oversized name refusal, and refresh behavior.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use id_core::discovery::{
    ANNOUNCE_INTERVAL, DEFAULT_TOPIC, DEFAULT_TOPIC_SECRET, Defaults, DefaultsMode,
    DefaultsProvenance, DefaultsSource, MAX_PEER_NAME_BYTES, MAX_PEERS, PeerAnnouncement,
    PeerDiscovery, STALE_CHECK_INTERVAL, STALE_THRESHOLD, resolve_config,
};
use iroh_base::SecretKey;

fn endpoint_id(seed: u8) -> iroh::EndpointId {
    let mut bytes = [0u8; 32];
    bytes[0] = seed;
    SecretKey::from_bytes(&bytes).public()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after unix epoch")
        .as_secs()
}

#[test]
fn discovery_constants_and_defaults_mode_table() {
    assert_eq!(DEFAULT_TOPIC, "id-peer-discovery-v1");
    assert_eq!(DEFAULT_TOPIC_SECRET, b"id-public-discovery-v1");
    assert_eq!(ANNOUNCE_INTERVAL, Duration::from_secs(30));
    assert_eq!(STALE_THRESHOLD, Duration::from_secs(120));
    assert_eq!(STALE_CHECK_INTERVAL, Duration::from_secs(60));
    assert_eq!(MAX_PEERS, 1_000);
    assert_eq!(MAX_PEER_NAME_BYTES, 256);

    assert_eq!(DefaultsMode::Append.as_str(), "append");
    assert_eq!(DefaultsMode::Replace.as_str(), "replace");

    let d = Defaults::default();
    assert!(d.bootstrap.is_empty());
    assert!(d.topic.is_none());
    assert!(d.topic_secret.is_none());
    assert!(d.gossip);
}

#[test]
fn defaults_provenance_describe_table() {
    let cases = [
        (
            DefaultsProvenance {
                source: DefaultsSource::ConstsOnly,
                sha256: None,
                mode: None,
            },
            "defaults: consts",
        ),
        (
            DefaultsProvenance {
                source: DefaultsSource::File,
                sha256: Some("abc123".to_owned()),
                mode: Some(DefaultsMode::Replace),
            },
            "defaults: file sha256=abc123 mode=replace",
        ),
        (
            DefaultsProvenance {
                source: DefaultsSource::File,
                sha256: None,
                mode: None,
            },
            "defaults: file sha256=unknown mode=append",
        ),
    ];

    for (prov, expected) in cases {
        assert_eq!(prov.describe(), expected);
    }
}

#[test]
fn resolve_config_enforces_topic_pair_and_deduplicates_bootstrap() {
    let cli_nodes = vec![
        "node-a".to_owned(),
        "node-b".to_owned(),
        "node-a".to_owned(),
        "node-c".to_owned(),
    ];

    let resolved = resolve_config(
        &cli_nodes,
        Some("custom-topic"),
        Some("custom-secret"),
        true,
        true,
    )
    .expect("valid full override");
    assert_eq!(resolved.bootstrap, vec!["node-a", "node-b", "node-c"]);
    assert_eq!(resolved.topic, "custom-topic");
    assert_eq!(resolved.topic_secret, b"custom-secret");

    // Halfway topic override must fail closed.
    assert!(resolve_config(&[], Some("only-topic"), None, true, true).is_err());
    assert!(resolve_config(&[], None, Some("only-secret"), true, true).is_err());

    // Disabling defaults without CLI overrides falls back to built-in const pair.
    let const_fallback = resolve_config(&[], None, None, true, true).expect("const fallback");
    assert!(const_fallback.bootstrap.is_empty());
    assert_eq!(const_fallback.topic, DEFAULT_TOPIC);
    assert_eq!(const_fallback.topic_secret, DEFAULT_TOPIC_SECRET);
}

#[test]
fn peer_discovery_update_rejects_oversized_names_and_tracks_refresh() {
    let table = PeerDiscovery::new();
    assert_eq!(table.count(), 0);
    assert!(table.peers().is_empty());

    let peer_a = endpoint_id(1);
    let peer_b = endpoint_id(2);
    let now = now_secs();

    table.update(PeerAnnouncement {
        node_id: peer_a,
        name: Some("alpha".to_owned()),
        blob_count: 3,
        timestamp_secs: now,
    });
    assert_eq!(table.count(), 1);

    // Oversized peer name is refused and does not enter the table.
    let too_long = "x".repeat(MAX_PEER_NAME_BYTES + 1);
    table.update(PeerAnnouncement {
        node_id: peer_b,
        name: Some(too_long),
        blob_count: 1,
        timestamp_secs: now,
    });
    assert_eq!(table.count(), 1);

    // Refresh returns true for known peer and false for unknown peer.
    assert!(table.refresh(&peer_a));
    assert!(!table.refresh(&peer_b));
    assert_eq!(table.all_peers().len(), 1);
}
