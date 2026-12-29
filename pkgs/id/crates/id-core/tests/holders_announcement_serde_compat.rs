#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::{HeldRanges, HolderAnnouncement};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

fn node(seed: u8) -> iroh_base::EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[test]
fn announcement_with_ranges_json_roundtrip() {
    let ann = HolderAnnouncement::new_with_ranges(
        node(5),
        Some("public:media".to_owned()),
        vec![
            (Hash::from([1u8; 32]), HeldRanges::Ranges(vec![(0, 1024)])),
            (Hash::from([2u8; 32]), HeldRanges::Complete),
        ],
        1234,
    );
    let json = serde_json::to_string(&ann).unwrap();
    let decoded: HolderAnnouncement = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, ann);
}

#[test]
fn legacy_payload_without_ranges_field_defaults_to_empty() {
    let ann = HolderAnnouncement::new(
        node(6),
        Some("public".to_owned()),
        vec![Hash::from([9u8; 32])],
        77,
    );
    let mut value = serde_json::to_value(&ann).unwrap();
    value.as_object_mut().unwrap().remove("ranges");
    let decoded: HolderAnnouncement = serde_json::from_value(value).unwrap();
    assert_eq!(
        decoded.ranges,
        [] as [(iroh_blobs::Hash, id_core::holders::HeldRanges); 0]
    );
    assert_eq!(decoded.hashes, vec![Hash::from([9u8; 32])]);
}
