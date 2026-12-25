#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement,
    Subject, Visibility,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_announcement(sk: &SigningKey, seq: u64, issued_at: u64, expires_at: u64) -> Announcement {
    Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "Alpha World".to_owned(),
        description: "A test world announcement".to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x11; 32],
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["rust".to_owned(), "sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    }
}

#[test]
fn sign_verify_and_wire_roundtrip_succeed() {
    let sk = key(1);
    let ann = sample_announcement(&sk, 1, 1_000, 4_600);
    ann.validate().unwrap();
    ann.validate_at(2_000).unwrap();

    let signed = SignedAnnouncement::sign(&sk, ann.clone()).unwrap();
    signed.verify().unwrap();
    signed.verify_at(2_000).unwrap();

    let bytes = signed.to_bytes().unwrap();
    let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, signed);
    assert_eq!(decoded.announcement, ann);
}

#[test]
fn validate_rejects_oversized_name_tags_and_lifetime() {
    let sk = key(2);
    let mut long_name = sample_announcement(&sk, 1, 1_000, 2_000);
    long_name.name = "a".repeat(MAX_NAME_CHARS + 1);
    assert!(long_name.validate().is_err());

    let mut too_many_tags = sample_announcement(&sk, 1, 1_000, 2_000);
    too_many_tags.tags = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
    assert!(too_many_tags.validate().is_err());

    let too_long = sample_announcement(&sk, 1, 1_000, 1_000 + MAX_LIFETIME_SECONDS + 1);
    assert!(too_long.validate().is_err());
}

#[test]
fn accepts_after_enforces_strictly_increasing_seq() {
    let sk = key(3);
    let first = sample_announcement(&sk, 5, 1_000, 5_000);
    let same = sample_announcement(&sk, 5, 1_100, 5_100);
    let older = sample_announcement(&sk, 4, 1_200, 5_200);
    let newer = sample_announcement(&sk, 6, 1_200, 5_200);

    first.accepts_after(None).unwrap();
    newer.accepts_after(Some(&first)).unwrap();
    assert!(same.accepts_after(Some(&first)).is_err());
    assert!(older.accepts_after(Some(&first)).is_err());
}

#[test]
fn verify_at_rejects_expired_and_tampered_announcements() {
    let sk = key(4);
    let ann = sample_announcement(&sk, 1, 1_000, 2_000);
    let mut signed = SignedAnnouncement::sign(&sk, ann).unwrap();
    assert!(signed.verify_at(2_500).is_err());

    signed.announcement.description = "tampered".to_owned();
    assert!(signed.verify().is_err());
}
