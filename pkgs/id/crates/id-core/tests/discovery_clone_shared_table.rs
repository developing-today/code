#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

#[test]
fn cloned_peer_discovery_handles_share_live_table_state() {
    let handle_a = PeerDiscovery::new();
    let handle_b = handle_a.clone();
    let node = SecretKey::from_bytes(&[43u8; 32]).public();
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    handle_a.update(PeerAnnouncement {
        node_id: node,
        name: Some("shared".to_owned()),
        blob_count: 3,
        timestamp_secs: t,
    });

    assert_eq!(handle_b.count(), 1);
    assert_eq!(
        handle_b.peers()[0].announcement.name.as_deref(),
        Some("shared")
    );
}
