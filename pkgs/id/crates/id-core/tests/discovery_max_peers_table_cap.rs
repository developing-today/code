#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery::{MAX_PEERS, PeerAnnouncement, PeerDiscovery};
use iroh_base::SecretKey;

fn node_for(index: u64) -> iroh_base::EndpointId {
    let mut bytes = [0u8; 32];
    bytes[..8].copy_from_slice(&index.to_be_bytes());
    SecretKey::from_bytes(&bytes).public()
}

#[test]
fn table_caps_fresh_peers_at_max_peers_while_allowing_existing_updates() {
    let table = PeerDiscovery::new();
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    for i in 0..(MAX_PEERS as u64) {
        table.update(PeerAnnouncement {
            node_id: node_for(i),
            name: None,
            blob_count: i,
            timestamp_secs: t,
        });
    }
    assert_eq!(table.count(), MAX_PEERS);

    // Extra fresh identity is refused when all entries are fresh.
    table.update(PeerAnnouncement {
        node_id: node_for(MAX_PEERS as u64 + 1),
        name: Some("overflow".to_owned()),
        blob_count: 999,
        timestamp_secs: t,
    });
    assert_eq!(table.count(), MAX_PEERS);

    // Existing identity can still refresh.
    table.update(PeerAnnouncement {
        node_id: node_for(0),
        name: Some("refreshed-0".to_owned()),
        blob_count: 777,
        timestamp_secs: t + 1,
    });
    assert_eq!(table.count(), MAX_PEERS);
    assert!(
        table
            .peers()
            .iter()
            .any(|p| p.announcement.node_id == node_for(0) && p.announcement.blob_count == 777)
    );
}
