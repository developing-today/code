#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, MAX_REASON_CHARS, Registry, SignedRegistryList};

fn listed_announcement(key: &SigningKey, seq: u64) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Curated World".to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Program {
            content_hash: [4u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["curated".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 9_000,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

#[test]
fn registry_include_publish_and_delist_roundtrip() {
    assert_eq!(MAX_POLICY_CHARS, 2_000);
    assert_eq!(MAX_REASON_CHARS, 200);

    let reg_key = SigningKey::from_bytes(&[41u8; 32]);
    let world_key = SigningKey::from_bytes(&[42u8; 32]);
    let world_id = world_key.verifying_key().to_bytes();

    let mut reg = Registry::new(reg_key.clone(), "curated policy").unwrap();
    reg.include(listed_announcement(&world_key, 1), 1_500)
        .unwrap();
    let published = reg.publish(2_000).unwrap();
    assert!(published.verify().is_ok());
    assert!(published.verify_from(&reg.registry_key()).is_ok());
    assert!(published.list.entry(&world_id).is_some());
    assert_eq!(published.list.live_entries(2_000).count(), 1);

    let bytes = published.to_bytes().unwrap();
    let decoded = SignedRegistryList::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, published);

    reg.delist(world_id, "retired", 2_500).unwrap();
    let after_delist = reg.publish(2_600).unwrap();
    assert!(after_delist.list.entry(&world_id).is_none());
    assert_eq!(
        after_delist.list.tombstone(&world_id).unwrap().reason,
        "retired"
    );
}
