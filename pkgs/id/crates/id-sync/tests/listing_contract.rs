#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};

fn make_signed(
    key: &SigningKey,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Listed World".to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Endpoint {
            node_id: [3u8; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility,
        issued_at: 100,
        expires_at: 500,
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

#[test]
fn listing_refusal_codes_and_verify_listing_paths() {
    assert_eq!(
        ListingRefusal::UnlistedInRegistry.code(),
        "listing.unlisted_in_registry"
    );
    assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");
    assert_eq!(
        ListingRefusal::FactsMismatch.code(),
        "listing.facts_mismatch"
    );
    assert_eq!(
        ListingRefusal::FactsSignature.code(),
        "listing.facts_signature"
    );
    assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");

    let key = SigningKey::from_bytes(&[31u8; 32]);
    let listed = make_signed(&key, Visibility::Listed, None);
    let verified = verify_listing(&listed, None, ListingSource::Registry, 200).unwrap();
    assert_eq!(verified.world_id(), key.verifying_key().to_bytes());
    assert_eq!(
        verified.subject,
        ListingSubject::World { node_id: [3u8; 32] }
    );
    assert_eq!(verified.facts, ListingFacts::Unbound);
    assert!(verified.operator().is_none());

    let unlisted = make_signed(&key, Visibility::Unlisted, None);
    assert_eq!(
        verify_listing(&unlisted, None, ListingSource::Registry, 200),
        Err(ListingRefusal::UnlistedInRegistry)
    );
    assert!(verify_listing(&unlisted, None, ListingSource::Direct, 200).is_ok());

    let needs_facts = make_signed(&key, Visibility::Listed, Some([9u8; 32]));
    assert_eq!(
        verify_listing(&needs_facts, None, ListingSource::Direct, 200),
        Err(ListingRefusal::FactsMissing)
    );
}
