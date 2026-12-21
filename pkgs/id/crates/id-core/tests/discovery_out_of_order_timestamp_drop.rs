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
fn older_timestamp_announcement_does_not_regress_stored_peer() {
    let table = PeerDiscovery::new();
    let node = SecretKey::from_bytes(&[36u8; 32]).public();
    let t = now_secs();

    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("newer".to_owned()),
        blob_count: 50,
        timestamp_secs: t,
    });
    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("older".to_owned()),
        blob_count: 10,
        timestamp_secs: t.saturating_sub(10),
    });

    let peers = table.peers();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].announcement.name.as_deref(), Some("newer"));
    assert_eq!(peers[0].announcement.blob_count, 50);
}
