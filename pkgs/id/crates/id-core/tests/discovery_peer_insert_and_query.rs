#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn peer_discovery_inserts_and_updates_fresh_announcements() {
    let table = PeerDiscovery::default();
    assert_eq!(table.count(), 0);
    assert!(table.peers().is_empty());

    let node = SecretKey::from_bytes(&[32u8; 32]).public();
    let t = now_secs();
    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("v1".to_owned()),
        blob_count: 5,
        timestamp_secs: t,
    });
    assert_eq!(table.count(), 1);
    assert_eq!(table.peers().len(), 1);
    assert_eq!(table.all_peers().len(), 1);
    assert_eq!(table.peers()[0].announcement.name.as_deref(), Some("v1"));

    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("v2".to_owned()),
        blob_count: 9,
        timestamp_secs: t + 1,
    });
    assert_eq!(table.count(), 1);
    assert_eq!(table.peers()[0].announcement.blob_count, 9);
    assert_eq!(table.peers()[0].announcement.name.as_deref(), Some("v2"));
}
