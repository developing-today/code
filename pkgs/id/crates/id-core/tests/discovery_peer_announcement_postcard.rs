#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::discovery::PeerAnnouncement;
use iroh_base::SecretKey;

#[test]
fn peer_announcement_roundtrips_through_postcard() {
    let node_id = SecretKey::from_bytes(&[31u8; 32]).public();
    let named = PeerAnnouncement {
        node_id,
        name: Some("alpha-node".to_owned()),
        blob_count: 123,
        timestamp_secs: 1_700_000_000,
    };
    let bytes = postcard::to_allocvec(&named).unwrap();
    let decoded: PeerAnnouncement = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, named);

    let unnamed = PeerAnnouncement {
        node_id,
        name: None,
        blob_count: 0,
        timestamp_secs: 1_700_000_001,
    };
    let bytes2 = postcard::to_allocvec(&unnamed).unwrap();
    let decoded2: PeerAnnouncement = postcard::from_bytes(&bytes2).unwrap();
    assert_eq!(decoded2, unnamed);
}
