#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn equal_timestamp_updates_content_without_advancing_last_seen() {
    let table = PeerDiscovery::new();
    let node = SecretKey::from_bytes(&[37u8; 32]).public();
    let t = now_secs();

    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("first".to_owned()),
        blob_count: 1,
        timestamp_secs: t,
    });
    let initial_seen = table.peers()[0].last_seen;

    std::thread::sleep(Duration::from_millis(5));

    table.update(PeerAnnouncement {
        node_id: node,
        name: Some("second".to_owned()),
        blob_count: 2,
        timestamp_secs: t,
    });
    let updated = &table.peers()[0];
    assert_eq!(updated.announcement.name.as_deref(), Some("second"));
    assert_eq!(updated.announcement.blob_count, 2);
    assert_eq!(updated.last_seen, initial_seen);
}
