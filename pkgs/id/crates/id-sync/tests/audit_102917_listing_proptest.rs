//! Property-based tests for `id_sync::listing` verification, visibility rules,
//! facts binding, and refusal machine codes
//! (Run 78 audit, seed `c05219f999046e37`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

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

fn make_facts(op_seed: [u8; 32], world_name: &str, now: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch: 1,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: now,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_seed: [u8; 32],
    world_name: String,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    now: u64,
    ttl: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: world_name,
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility,
        issued_at: now.saturating_sub(30),
        expires_at: now.saturating_add(ttl),
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, body).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_listing_refusal_codes_are_distinct_and_namespaced(detail in "[a-zA-Z0-9 _-]{0,24}") {
        let variants = [
            ListingRefusal::Announcement(detail),
            ListingRefusal::UnlistedInRegistry,
            ListingRefusal::FactsMissing,
            ListingRefusal::FactsMismatch,
            ListingRefusal::FactsSignature,
            ListingRefusal::FactsOnApp,
        ];
        let mut codes = BTreeSet::new();
        for v in &variants {
            prop_assert!(v.code().starts_with("listing."));
            prop_assert!(!v.to_string().is_empty());
            prop_assert!(codes.insert(v.code()));
        }
        prop_assert_eq!(codes.len(), 6);
    }

    #[test]
    fn prop_listed_world_with_bound_facts_verifies_for_registry_and_direct(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        now in 1_700_000_000_u64..1_900_000_000_u64,
        ttl in 60_u64..7_200_u64,
    ) {
        let facts = make_facts(op_seed, &name, now);
        let subject = Subject::Endpoint { node_id, relay: None };
        let ann = make_announcement(
            world_seed,
            name,
            Visibility::Listed,
            subject,
            Some(facts.facts.digest_bytes()),
            now,
            ttl,
        );
        let expected_addr = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&ann, Some(&facts), source, now).unwrap();
            prop_assert_eq!(listing.world_id(), ann.announcement.world_id);
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.operator(), Some(&facts.facts.operator));
            prop_assert_eq!(&listing.facts, &ListingFacts::Verified(facts.clone()));
        }
    }

    #[test]
    fn prop_unlisted_world_refused_in_registry_and_allowed_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        now in 1_700_000_000_u64..1_900_000_000_u64,
    ) {
        let subject = Subject::Endpoint { node_id, relay: None };
        let ann = make_announcement(
            world_seed,
            name,
            Visibility::Unlisted,
            subject,
            None,
            now,
            3_600,
        );

        let reg_err = verify_listing(&ann, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(reg_err, ListingRefusal::UnlistedInRegistry);

        let direct = verify_listing(&ann, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn prop_facts_binding_and_app_subject_refusals(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        now in 1_700_000_000_u64..1_900_000_000_u64,
    ) {
        let facts = make_facts(op_seed, &name, now);
        let bound = facts.facts.digest_bytes();

        // Bound hash present, facts omitted => FactsMissing.
        let ann_bound = make_announcement(
            world_seed,
            name.clone(),
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(bound),
            now,
            3_600,
        );
        prop_assert_eq!(
            verify_listing(&ann_bound, None, ListingSource::Direct, now).unwrap_err(),
            ListingRefusal::FactsMissing
        );

        // Unbound announcement, facts supplied => FactsMismatch.
        let ann_unbound = make_announcement(
            world_seed,
            name.clone(),
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            now,
            3_600,
        );
        prop_assert_eq!(
            verify_listing(&ann_unbound, Some(&facts), ListingSource::Direct, now).unwrap_err(),
            ListingRefusal::FactsMismatch
        );

        // Wrong bound hash => FactsMismatch.
        let mut wrong = bound;
        wrong[0] ^= 0xFF;
        let ann_wrong = make_announcement(
            world_seed,
            name.clone(),
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(wrong),
            now,
            3_600,
        );
        prop_assert_eq!(
            verify_listing(&ann_wrong, Some(&facts), ListingSource::Direct, now).unwrap_err(),
            ListingRefusal::FactsMismatch
        );

        // App announcement binding facts => FactsOnApp.
        let app_with_facts = make_announcement(
            world_seed,
            name.clone(),
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(bound),
            now,
            3_600,
        );
        prop_assert_eq!(
            verify_listing(&app_with_facts, Some(&facts), ListingSource::Registry, now).unwrap_err(),
            ListingRefusal::FactsOnApp
        );

        // App announcement without facts => succeeds as ListingSubject::App.
        let app_ok = make_announcement(
            world_seed,
            name,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            now,
            3_600,
        );
        let listed_app = verify_listing(&app_ok, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(listed_app.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&listed_app.facts, &ListingFacts::Unbound);
    }
}
