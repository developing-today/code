#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery::{MAX_PEER_NAME_BYTES, PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn peer_name_enforces_exact_max_peer_name_bytes_limit() {
    let table = PeerDiscovery::new();
    let t = now_secs();

    let n_ok = SecretKey::from_bytes(&[38u8; 32]).public();
    let n_over = SecretKey::from_bytes(&[39u8; 32]).public();

    table.update(PeerAnnouncement {
        node_id: n_ok,
        name: Some("a".repeat(MAX_PEER_NAME_BYTES)),
        blob_count: 1,
        timestamp_secs: t,
    });
    table.update(PeerAnnouncement {
        node_id: n_over,
        name: Some("b".repeat(MAX_PEER_NAME_BYTES + 1)),
        blob_count: 1,
        timestamp_secs: t,
    });

    assert_eq!(table.count(), 1);
    assert_eq!(table.peers()[0].announcement.node_id, n_ok);
}
