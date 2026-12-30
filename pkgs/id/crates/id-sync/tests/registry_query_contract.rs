#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{attributed_search, list_freshness, staleness_bound};

#[test]
fn registry_query_freshness_and_attributed_search() {
    let reg_key = SigningKey::from_bytes(&[51u8; 32]);
    let world_key = SigningKey::from_bytes(&[52u8; 32]);
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "Alpine Harbor".to_owned(),
        description: "mountain harbor".to_owned(),
        subject: Subject::Program {
            content_hash: [6u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["harbor".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 5_000,
        seq: 3,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();

    let mut reg = Registry::new(reg_key, "policy").unwrap();
    reg.include(signed, 1_100).unwrap();
    let published = reg.publish(1_200).unwrap();

    assert!(staleness_bound(&published.list) > 0);
    assert!(list_freshness(&published, 1_500).is_ok());

    let lists = [published];
    let rows = attributed_search(&lists, "alpine", Some(Occupancy::HasRoom), 1_500);
    assert_eq!(rows.len(), 1);
    let fresh = rows[0].freshness(1_500);
    assert_eq!(fresh.seq, 3);
    assert_eq!(fresh.age, 500);
    assert_eq!(rows[0].listed_by(), vec![reg.registry_key()]);
}
