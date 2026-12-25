#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};

fn sign_ann(
    seed: u8,
    subject: Subject,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "Listing World".to_owned(),
        description: "Test listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["listing".to_owned()],
        visibility,
        issued_at: 1_000,
        expires_at: 5_000,
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn verify_listing_accepts_world_and_app_without_facts() {
    let node_id = [0x51; 32];
    let world_ann = sign_ann(
        51,
        Subject::Endpoint {
            node_id,
            relay: None,
        },
        Visibility::Listed,
        None,
    );
    let listing = verify_listing(&world_ann, None, ListingSource::Registry, 2_000).unwrap();
    assert_eq!(listing.world_id(), world_ann.announcement.world_id);
    assert_eq!(listing.subject, ListingSubject::World { node_id });
    assert_eq!(listing.facts, ListingFacts::Unbound);
    assert!(listing.operator().is_none());

    let content_hash = [0x52; 32];
    let app_ann = sign_ann(
        52,
        Subject::Program { content_hash },
        Visibility::Listed,
        None,
    );
    let app_listing = verify_listing(&app_ann, None, ListingSource::Direct, 2_000).unwrap();
    assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
}

#[test]
fn verify_listing_refuses_unlisted_in_registry_but_allows_direct() {
    let ann = sign_ann(
        53,
        Subject::Endpoint {
            node_id: [0x53; 32],
            relay: None,
        },
        Visibility::Unlisted,
        None,
    );
    let err = verify_listing(&ann, None, ListingSource::Registry, 2_000).unwrap_err();
    assert_eq!(err, ListingRefusal::UnlistedInRegistry);
    assert!(!err.code().is_empty());

    assert!(verify_listing(&ann, None, ListingSource::Direct, 2_000).is_ok());
}

#[test]
fn verify_listing_refuses_missing_facts_when_hash_is_bound() {
    let ann = sign_ann(
        54,
        Subject::Endpoint {
            node_id: [0x54; 32],
            relay: None,
        },
        Visibility::Listed,
        Some([0xAA; 32]),
    );
    let err = verify_listing(&ann, None, ListingSource::Registry, 2_000).unwrap_err();
    assert_eq!(err, ListingRefusal::FactsMissing);
    assert!(!err.code().is_empty());
}
