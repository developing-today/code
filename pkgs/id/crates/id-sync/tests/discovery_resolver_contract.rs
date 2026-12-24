#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};

fn signed_at_seq(key: &SigningKey, seq: u64) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("World v{seq}"),
        description: "desc".to_owned(),
        subject: Subject::Program {
            content_hash: [5u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at: 5_000,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

#[test]
fn layer_display_and_arbitrate_picks_highest_seq() {
    assert_eq!(Layer::Invite.to_string(), "invite link");
    assert_eq!(Layer::Pkarr.to_string(), "pkarr");
    assert!(
        Layer::Registry([0xab; 32])
            .to_string()
            .starts_with("registry abababab")
    );

    let key = SigningKey::from_bytes(&[21u8; 32]);
    let world_id = key.verifying_key().to_bytes();
    let older = signed_at_seq(&key, 1);
    let newer = signed_at_seq(&key, 2);

    let res = arbitrate(
        &world_id,
        vec![
            (Layer::Invite, Offer::Announcement(older)),
            (Layer::Pkarr, Offer::Announcement(newer.clone())),
        ],
        2_000,
    )
    .unwrap();
    assert_eq!(res.layer, Layer::Pkarr);
    assert_eq!(res.announcement, newer);
    assert!(
        res.considered
            .contains(&(Layer::Invite, Outcome::Superseded { seq: 1 }))
    );
    assert!(res.considered.contains(&(Layer::Pkarr, Outcome::Chosen)));
}
