#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use id_core::discovery::{
    DEFAULT_TOPIC, DEFAULT_TOPIC_SECRET, DefaultsMode, PeerAnnouncement, PeerDiscovery, defaults,
    defaults_provenance, resolve_config,
};
use iroh::SecretKey;

fn node(seed: u8) -> iroh::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn defaults_and_resolve_config_apply_cli_overrides() {
    let _d = defaults();
    assert!(!defaults_provenance().describe().is_empty());
    assert_eq!(DefaultsMode::Append.as_str(), "append");
    assert_eq!(DefaultsMode::Replace.as_str(), "replace");

    let resolved = resolve_config(
        &["peer-1".to_owned()],
        Some("custom-topic"),
        Some("custom-secret"),
        true,
        true,
    )
    .unwrap();
    assert_eq!(resolved.bootstrap, vec!["peer-1".to_owned()]);
    assert_eq!(resolved.topic, "custom-topic");
    assert_eq!(resolved.topic_secret, b"custom-secret");

    let fallback = resolve_config(&[], None, None, true, true).unwrap();
    assert_eq!(fallback.topic, DEFAULT_TOPIC);
    assert_eq!(fallback.topic_secret, DEFAULT_TOPIC_SECRET);
}

#[test]
fn peer_discovery_tracks_refreshes_and_evicts_stale_peers() {
    let discovery = PeerDiscovery::new();
    let n1 = node(1);
    let n2 = node(2);

    discovery.update(PeerAnnouncement {
        node_id: n1,
        name: Some("alpha".to_owned()),
        blob_count: 5,
        timestamp_secs: 100,
    });
    discovery.update(PeerAnnouncement {
        node_id: n2,
        name: None,
        blob_count: 2,
        timestamp_secs: 101,
    });

    assert_eq!(discovery.count(), 2);
    assert_eq!(discovery.all_peers().len(), 2);
    assert!(discovery.refresh(&n1));
    assert!(!discovery.refresh(&node(99)));

    discovery.remove_stale(Duration::ZERO);
    assert_eq!(discovery.count(), 0);
}
