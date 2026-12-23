#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

#[test]
fn refresh_and_remove_if_stale_respect_presence_and_age_threshold() {
    let table = PeerDiscovery::new();
    let known = SecretKey::from_bytes(&[40u8; 32]).public();
    let unknown = SecretKey::from_bytes(&[41u8; 32]).public();
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    assert!(!table.refresh(&unknown));
    assert!(!table.remove_if_stale(&unknown, Duration::ZERO));

    table.update(PeerAnnouncement {
        node_id: known,
        name: Some("live".to_owned()),
        blob_count: 1,
        timestamp_secs: t,
    });
    assert!(table.refresh(&known));
    assert!(!table.remove_if_stale(&known, Duration::from_secs(60)));
    assert_eq!(table.count(), 1);

    assert!(table.remove_if_stale(&known, Duration::ZERO));
    assert_eq!(table.count(), 0);
}
