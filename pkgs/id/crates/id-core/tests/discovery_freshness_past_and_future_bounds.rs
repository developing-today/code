#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::{SystemTime, UNIX_EPOCH};

use id_core::discovery::{PeerAnnouncement, PeerDiscovery, STALE_THRESHOLD};
use iroh_base::SecretKey;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn announcements_beyond_past_or_future_stale_threshold_are_refused() {
    let table = PeerDiscovery::new();
    let t = now_secs();
    let bound = STALE_THRESHOLD.as_secs();

    let n_past = SecretKey::from_bytes(&[33u8; 32]).public();
    table.update(PeerAnnouncement {
        node_id: n_past,
        name: Some("too-old".to_owned()),
        blob_count: 1,
        timestamp_secs: t.saturating_sub(bound + 5),
    });

    let n_future = SecretKey::from_bytes(&[34u8; 32]).public();
    table.update(PeerAnnouncement {
        node_id: n_future,
        name: Some("too-future".to_owned()),
        blob_count: 1,
        timestamp_secs: t + bound + 5,
    });

    let n_max = SecretKey::from_bytes(&[35u8; 32]).public();
    table.update(PeerAnnouncement {
        node_id: n_max,
        name: Some("forged-max".to_owned()),
        blob_count: 1,
        timestamp_secs: u64::MAX,
    });

    assert_eq!(table.count(), 0);
}
