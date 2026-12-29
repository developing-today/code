//! Property-based tests for `id_sync::listing`.
//!
//! Covers `verify_listing` visibility enforcement (`Registry` vs `Direct`),
//! bound/unbound/mismatched/missing/forged `SignedWorldFacts`, `FactsOnApp`,
//! `content_address` BLAKE3 binding, and stable `ListingRefusal::code` values.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_facts(operator: &SigningKey, world_name: &str, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: BASE_NOW - 60,
        expires_at: BASE_NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body).unwrap()
}

#[test]
fn refusal_codes_are_distinct_and_stable() {
    let codes = [
        ListingRefusal::Announcement("bad".to_owned()).code(),
        ListingRefusal::UnlistedInRegistry.code(),
        ListingRefusal::FactsMissing.code(),
        ListingRefusal::FactsMismatch.code(),
        ListingRefusal::FactsSignature.code(),
        ListingRefusal::FactsOnApp.code(),
    ];
    assert_eq!(codes[0], "listing.announcement");
    assert_eq!(codes[1], "listing.unlisted_in_registry");
    assert_eq!(codes[2], "listing.facts_missing");
    assert_eq!(codes[3], "listing.facts_mismatch");
    assert_eq!(codes[4], "listing.facts_signature");
    assert_eq!(codes[5], "listing.facts_on_app");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_listing_verifies_bound_facts_and_enforces_visibility_and_bindings(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{2,14}",
        seq in 1u64..1_000,
        epoch in 1u64..1_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };

        let facts = make_facts(&op_key, &name, epoch);
        let digest = facts.facts.digest_bytes();

        // Listed world with matching bound facts succeeds for both Registry and Direct.
        let listed = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject.clone(),
            Some(digest),
            seq,
        );
        let listing = verify_listing(&listed, Some(&facts), ListingSource::Registry, BASE_NOW).unwrap();
        let packet = listed.to_bytes().unwrap();
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(&listing.facts, &ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_key.verifying_key()))
        );

        // Missing bound facts is refused.
        prop_assert_eq!(
            verify_listing(&listed, None, ListingSource::Registry, BASE_NOW),
            Err(ListingRefusal::FactsMissing)
        );

        // Tampered facts signature is refused.
        let mut bad_sig = facts.clone();
        bad_sig.signature[0] ^= 1;
        prop_assert_eq!(
            verify_listing(&listed, Some(&bad_sig), ListingSource::Registry, BASE_NOW),
            Err(ListingRefusal::FactsSignature)
        );

        // Unbound announcement rejects unexpected facts and succeeds with None.
        let unbound = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject.clone(),
            None,
            seq,
        );
        prop_assert_eq!(
            verify_listing(&unbound, Some(&facts), ListingSource::Direct, BASE_NOW),
            Err(ListingRefusal::FactsMismatch)
        );
        let unbound_listing = verify_listing(&unbound, None, ListingSource::Direct, BASE_NOW).unwrap();
        prop_assert_eq!(&unbound_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(unbound_listing.operator(), None);

        // Unlisted world is refused from Registry but accepted via Direct.
        let unlisted = make_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            subject,
            None,
            seq,
        );
        prop_assert_eq!(
            verify_listing(&unlisted, None, ListingSource::Registry, BASE_NOW),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        prop_assert!(verify_listing(&unlisted, None, ListingSource::Direct, BASE_NOW).is_ok());
    }

    #[test]
    fn app_listing_forbids_world_facts_and_accepts_unbound_program(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{2,14}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = Subject::Program { content_hash };

        let app_ok = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject.clone(),
            None,
            1,
        );
        let listing = verify_listing(&app_ok, None, ListingSource::Registry, BASE_NOW).unwrap();
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let app_with_facts = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject,
            Some(facts_hash),
            1,
        );
        prop_assert_eq!(
            verify_listing(&app_with_facts, None, ListingSource::Registry, BASE_NOW),
            Err(ListingRefusal::FactsOnApp)
        );
    }
}
