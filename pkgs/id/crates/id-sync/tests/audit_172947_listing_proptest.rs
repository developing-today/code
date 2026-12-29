//! Property-based tests for `id_sync::listing` verification, facts binding,
//! visibility enforcement, content addressing, and refusal codes.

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

const NOW: u64 = 1_763_500_000;

fn make_facts(operator: &SigningKey, world: &str, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        operator,
    )
}

fn make_signed_announcement(
    world_key: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "verified listing test".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at: (NOW - 60).saturating_add(lifetime),
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_listing_with_bound_facts_verifies_and_matches_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        world_name in "[a-z0-9_-]{1,20}",
        epoch in 1_u64..10_000_u64,
        seq in 1_u64..10_000_u64,
        lifetime in 120_u64..86_400_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let facts = make_facts(&op_key, &world_name, epoch);
        let ann = make_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(facts.facts.digest_bytes()),
            seq,
            lifetime,
        );

        let expected_addr = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();
        let expected_op = ProviderIdentity::from_verifying_key(&op_key.verifying_key());

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&ann, Some(&facts), source, NOW).unwrap();
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.operator(), Some(&expected_op));
            prop_assert_eq!(listing.facts, ListingFacts::Verified(facts.clone()));
        }

        // Expired at expires_at.
        let expired = verify_listing(
            &ann,
            Some(&facts),
            ListingSource::Registry,
            ann.announcement.expires_at,
        )
        .unwrap_err();
        prop_assert!(matches!(expired, ListingRefusal::Announcement(_)));
        prop_assert_eq!(expired.code(), "listing.announcement");
    }

    #[test]
    fn unlisted_visibility_is_refused_in_registry_and_allowed_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in 1_u64..10_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let ann = make_signed_announcement(
            &world_key,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            seq,
            3_600,
        );

        let err = verify_listing(&ann, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(&err, &ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(err.code(), "listing.unlisted_in_registry");

        let direct = verify_listing(&ann, None, ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn facts_mismatch_missing_signature_and_app_refusals_emit_stable_codes(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        epoch in 1_u64..10_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let other_op_key = SigningKey::from_bytes(&other_op_seed);
        prop_assume!(op_key.verifying_key() != other_op_key.verifying_key());

        let facts_a = make_facts(&op_key, "harbor", epoch);
        let facts_b = make_facts(&op_key, "harbor", epoch + 1);

        // Missing bound facts.
        let bound_world = make_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(facts_a.facts.digest_bytes()),
            1,
            3_600,
        );
        let missing = verify_listing(&bound_world, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(&missing, &ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        // Mismatched facts digest.
        let mismatch = verify_listing(&bound_world, Some(&facts_b), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&mismatch, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        // Unbound announcement given facts.
        let unbound_world = make_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            2,
            3_600,
        );
        let extra = verify_listing(&unbound_world, Some(&facts_a), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(extra, ListingRefusal::FactsMismatch);

        // Forged operator signature on matching digest.
        let mut forged = facts_a.clone();
        forged.signature = SignedWorldFacts::sign(forged.facts.clone(), &other_op_key).signature;
        let bad_sig = verify_listing(&bound_world, Some(&forged), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&bad_sig, &ListingRefusal::FactsSignature);
        prop_assert_eq!(bad_sig.code(), "listing.facts_signature");

        // App listing without facts succeeds; with facts_hash is refused with FactsOnApp.
        let unbound_app = make_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            3,
            3_600,
        );
        let app_listing = verify_listing(&unbound_app, None, ListingSource::Registry, NOW).unwrap();
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(app_listing.facts, ListingFacts::Unbound);

        let bound_app = make_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(facts_a.facts.digest_bytes()),
            4,
            3_600,
        );
        let on_app = verify_listing(&bound_app, Some(&facts_a), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&on_app, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(on_app.code(), "listing.facts_on_app");
    }
}
