#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, Resolver, arbitrate, registry_offer, search, search_filtered,
};
use id_sync::registry::Registry;

fn signed_world(seed: u8, name: &str, occupancy: Occupancy, seq: u64) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: format!("Description for {name}"),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy,
        tags: vec!["tag".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 5_000,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn arbitrate_picks_highest_valid_seq_and_marks_older_superseded() {
    let old = signed_world(41, "World One", Occupancy::HasRoom, 2);
    let fresh = signed_world(41, "World One", Occupancy::NearFull, 5);
    let world_id = fresh.announcement.world_id;

    let res = arbitrate(
        &world_id,
        vec![
            (Layer::Invite, Offer::Announcement(old)),
            (Layer::Pkarr, Offer::Announcement(fresh.clone())),
        ],
        2_000,
    )
    .unwrap();
    assert_eq!(res.layer, Layer::Pkarr);
    assert_eq!(res.announcement, fresh);
    assert!(
        res.considered
            .iter()
            .any(|(l, o)| *l == Layer::Pkarr && *o == Outcome::Chosen)
    );
    assert!(
        res.considered
            .iter()
            .any(|(l, o)| *l == Layer::Invite && *o == Outcome::Superseded { seq: 2 })
    );
}

#[test]
fn arbitrate_errors_when_no_valid_offer_exists() {
    let world_id = [42u8; 32];
    let err = arbitrate(
        &world_id,
        vec![
            (Layer::Pkarr, Offer::Absent),
            (
                Layer::Registry([1u8; 32]),
                Offer::Delisted("spam".to_owned()),
            ),
        ],
        2_000,
    );
    assert!(err.is_err());
}

#[test]
fn registry_offer_and_search_filtered_respect_delisting_and_occupancy() {
    let reg_key = SigningKey::from_bytes(&[43; 32]);
    let mut reg = Registry::new(reg_key, "curated").unwrap();
    let w1 = signed_world(44, "Forest Hub", Occupancy::HasRoom, 1);
    let w2 = signed_world(45, "Forest Full", Occupancy::Full, 1);
    let w3 = signed_world(46, "Delisted Forest", Occupancy::HasRoom, 1);
    let w3_id = w3.announcement.world_id;

    reg.include(w1, 1_500).unwrap();
    reg.include(w2, 1_500).unwrap();
    reg.include(w3, 1_500).unwrap();
    reg.delist(w3_id, "removed", 1_600).unwrap();
    let published = reg.publish(1_700).unwrap();

    assert_eq!(
        registry_offer(&published, &w3_id),
        Offer::Delisted("removed".to_owned())
    );
    assert_eq!(registry_offer(&published, &[99u8; 32]), Offer::Absent);

    let all_forest = search(std::slice::from_ref(&published), "forest", 2_000);
    assert_eq!(all_forest.len(), 2);

    let room_only = search_filtered(
        std::slice::from_ref(&published),
        "forest",
        Some(Occupancy::HasRoom),
        2_000,
    );
    assert_eq!(room_only.len(), 1);
    assert_eq!(room_only[0].announcement.announcement.name, "Forest Hub");

    let resolver = Resolver::new(None, vec![published]);
    assert_eq!(resolver.registries().len(), 1);
}
