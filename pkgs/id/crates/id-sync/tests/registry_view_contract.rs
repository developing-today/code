#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::Standing;
use id_sync::registry_view::{
    RegistryFilter, SHORT_ID_CHARS, StandingView, normalized_name, query,
};

#[test]
fn registry_view_normalization_standing_and_query_filtering() {
    assert_eq!(SHORT_ID_CHARS, 12);
    assert_eq!(normalized_name("  Hello World  "), "hello world");
    assert_eq!(StandingView::from(&Standing::Silent), StandingView::Silent);

    let reg_key = SigningKey::from_bytes(&[71u8; 32]);
    let world_key = SigningKey::from_bytes(&[72u8; 32]);
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "Cedar Grove".to_owned(),
        description: "quiet woods".to_owned(),
        subject: Subject::Program {
            content_hash: [8u8; 32],
        },
        occupancy: Occupancy::NearFull,
        tags: vec!["forest".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 5_000,
        seq: 1,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(&world_key, ann).unwrap();

    let mut reg = Registry::new(reg_key, "view policy").unwrap();
    reg.include(signed, 1_100).unwrap();
    let published = reg.publish(1_200).unwrap();

    let matching = RegistryFilter {
        q: "cedar".to_owned(),
        tag: Some("FOREST".to_owned()),
        occupancy: Some(Occupancy::NearFull),
    };
    let view = query(&[published.clone()], &matching, 1_500);
    assert_eq!(view.rows.len(), 1);

    let non_matching = RegistryFilter {
        q: "desert".to_owned(),
        tag: None,
        occupancy: None,
    };
    let empty_view = query(&[published], &non_matching, 1_500);
    assert!(empty_view.rows.is_empty());
}
