//! Property-based tests for `id_sync::listing` (#18855).
//!
//! Covers verified world and app listing construction, content-address
//! determinism, private/unlisted registry refusal, facts hash binding and
//! operator signature verification, app facts refusal, and expiry rejection.

#![allow(clippy::unwrap_used, clippy::expect_used)]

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

fn source_strategy() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

fn make_facts(operator_key: &SigningKey, world: &str, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        operator_key,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    name: String,
    visibility: Visibility,
    subject: Subject,
    seq: u64,
    ttl_secs: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: BASE_NOW - 60,
        expires_at: BASE_NOW + ttl_secs,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn listed_world_with_bound_facts_verifies_for_both_sources(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        seq in 1u64..10_000,
        epoch in 1u64..10_000,
        ttl_secs in 1u64..86_400,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let record = make_facts(&operator_key, &name, epoch);
        let announcement = make_announcement(
            &world_key,
            name,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            seq,
            ttl_secs,
            Some(record.facts.digest_bytes()),
        );

        let listing = verify_listing(&announcement, Some(&record), source, BASE_NOW).unwrap();
        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(
                &operator_key.verifying_key()
            ))
        );
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        let packet = announcement.to_bytes().unwrap();
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
    }

    #[test]
    fn unbound_world_and_app_listings_verify_without_operator(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        seq in 1u64..10_000,
        is_app in any::<bool>(),
        is_listed in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let visibility = if is_listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let subject = if is_app {
            Subject::Program { content_hash }
        } else {
            Subject::Endpoint {
                node_id,
                relay: None,
            }
        };
        let announcement = make_announcement(
            &world_key,
            name,
            visibility,
            subject,
            seq,
            3_600,
            None,
        );

        // Direct lookup always permits Unlisted and Listed when unbound.
        let direct = verify_listing(&announcement, None, ListingSource::Direct, BASE_NOW).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
        if is_app {
            prop_assert_eq!(direct.subject, ListingSubject::App { content_hash });
        } else {
            prop_assert_eq!(direct.subject, ListingSubject::World { node_id });
        }

        // Registry lookup refuses Unlisted and accepts Listed.
        let registry = verify_listing(&announcement, None, ListingSource::Registry, BASE_NOW);
        if is_listed {
            prop_assert!(registry.is_ok());
        } else {
            let err = registry.unwrap_err();
            prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
            prop_assert_eq!(err, ListingRefusal::UnlistedInRegistry);
        }
    }

    #[test]
    fn facts_binding_mismatch_missing_forged_and_app_refusals(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        forger_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,12}",
        epoch in 1u64..10_000,
    ) {
        prop_assume!(operator_seed != forger_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let forger_key = SigningKey::from_bytes(&forger_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let record = make_facts(&operator_key, &name, epoch);
        let other_record = make_facts(&operator_key, &name, epoch + 1);
        let digest = record.facts.digest_bytes();

        // Bound world without supplied facts -> FactsMissing.
        let bound_world = make_announcement(
            &world_key,
            name.clone(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            1,
            3_600,
            Some(digest),
        );
        let missing_err =
            verify_listing(&bound_world, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(&missing_err, &ListingRefusal::FactsMissing);
        prop_assert_eq!(missing_err.code(), "listing.facts_missing");

        // Bound world with mismatched facts -> FactsMismatch.
        let mismatch_err = verify_listing(
            &bound_world,
            Some(&other_record),
            ListingSource::Registry,
            BASE_NOW,
        )
        .unwrap_err();
        prop_assert_eq!(&mismatch_err, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch_err.code(), "listing.facts_mismatch");

        // Unbound world with unexpected facts -> FactsMismatch.
        let unbound_world = make_announcement(
            &world_key,
            name.clone(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            2,
            3_600,
            None,
        );
        let extra_err = verify_listing(
            &unbound_world,
            Some(&record),
            ListingSource::Registry,
            BASE_NOW,
        )
        .unwrap_err();
        prop_assert_eq!(extra_err, ListingRefusal::FactsMismatch);

        // Bound world with facts signed by wrong operator key -> FactsSignature.
        let forged_facts = SignedWorldFacts::sign(record.facts.clone(), &forger_key);
        let sig_err = verify_listing(
            &bound_world,
            Some(&forged_facts),
            ListingSource::Registry,
            BASE_NOW,
        )
        .unwrap_err();
        prop_assert_eq!(&sig_err, &ListingRefusal::FactsSignature);
        prop_assert_eq!(sig_err.code(), "listing.facts_signature");

        // App binding facts -> FactsOnApp regardless of whether facts are supplied.
        let app_with_facts = make_announcement(
            &world_key,
            name,
            Visibility::Listed,
            Subject::Program { content_hash },
            3,
            3_600,
            Some(digest),
        );
        let app_err_none =
            verify_listing(&app_with_facts, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(&app_err_none, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(app_err_none.code(), "listing.facts_on_app");

        let app_err_some = verify_listing(
            &app_with_facts,
            Some(&record),
            ListingSource::Direct,
            BASE_NOW,
        )
        .unwrap_err();
        prop_assert_eq!(app_err_some, ListingRefusal::FactsOnApp);
    }

    #[test]
    fn expired_announcement_is_refused_with_announcement_code(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        ttl_secs in 1u64..3_600,
        over_secs in 1u64..3_600,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let announcement = make_announcement(
            &world_key,
            "harbor".to_owned(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            1,
            ttl_secs,
            None,
        );
        let err = verify_listing(
            &announcement,
            None,
            ListingSource::Direct,
            BASE_NOW + ttl_secs + over_secs,
        )
        .unwrap_err();
        prop_assert_eq!(err.code(), "listing.announcement");
        prop_assert!(matches!(err, ListingRefusal::Announcement(_)));
    }
}
