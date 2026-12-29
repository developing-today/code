#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_PACKET_BYTES,
    MAX_TAGS, Occupancy, SignedAnnouncement, Subject, Visibility,
};

fn sample_announcement(key: &SigningKey) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Test World".to_owned(),
        description: "A test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [2u8; 32],
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["rust".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 4_600,
        seq: 1,
        facts_hash: None,
    }
}

#[test]
fn announcement_sign_verify_and_bytes_roundtrip() {
    assert_eq!(MAX_NAME_CHARS, 64);
    assert_eq!(MAX_DESCRIPTION_CHARS, 200);
    assert_eq!(MAX_TAGS, 8);
    assert_eq!(MAX_PACKET_BYTES, 915);

    let key = SigningKey::from_bytes(&[7u8; 32]);
    let ann = sample_announcement(&key);
    assert!(ann.validate().is_ok());

    let signed = SignedAnnouncement::sign(&key, ann).unwrap();
    assert!(signed.verify().is_ok());
    assert!(signed.verify_at(2_000).is_ok());
    assert!(signed.verify_at(5_000).is_err());

    let raw = signed.to_bytes().unwrap();
    let decoded = SignedAnnouncement::from_bytes(&raw).unwrap();
    assert_eq!(decoded, signed);
}

#[test]
fn announcement_rejects_oversized_name_and_invalid_lifetime() {
    let key = SigningKey::from_bytes(&[8u8; 32]);
    let mut bad_name = sample_announcement(&key);
    bad_name.name = "x".repeat(MAX_NAME_CHARS + 1);
    assert!(bad_name.validate().is_err());

    let mut bad_lifetime = sample_announcement(&key);
    bad_lifetime.expires_at = bad_lifetime.issued_at + MAX_LIFETIME_SECONDS + 1;
    assert!(bad_lifetime.validate().is_err());
}
