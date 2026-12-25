#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

#[test]
fn remove_stale_prunes_entries_exceeding_max_age() {
    let table = PeerDiscovery::new();
    let n1 = SecretKey::from_bytes(&[42u8; 32]).public();
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    table.update(PeerAnnouncement {
        node_id: n1,
        name: Some("p1".to_owned()),
        blob_count: 2,
        timestamp_secs: t,
    });
    assert!(table.stale_peers().is_empty());

    table.remove_stale(Duration::from_secs(60));
    assert_eq!(table.count(), 1);

    table.remove_stale(Duration::ZERO);
    assert_eq!(table.count(), 0);
}
