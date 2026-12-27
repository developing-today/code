#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::listing` (Refs #18855).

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

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_facts(operator_seed: u8, epoch: u64, world_name: &str) -> SignedWorldFacts {
    let operator = key_from_seed(operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let world_key = key_from_seed(world_seed);
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "audit-world".to_owned(),
        description: "property test listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&world_key, body).unwrap()
}

fn world_subject(node_seed: u8) -> Subject {
    Subject::Endpoint {
        node_id: key_from_seed(node_seed).verifying_key().to_bytes(),
        relay: None,
    }
}

fn app_subject(hash_byte: u8) -> Subject {
    Subject::Program {
        content_hash: [hash_byte; 32],
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn listed_world_with_bound_facts_verifies_for_both_sources(
        world_seed in 1_u8..=120,
        operator_seed in 121_u8..=240,
        node_seed in 1_u8..=200,
        epoch in 1_u64..10_000,
        seq in 1_u64..10_000,
        direct in any::<bool>(),
    ) {
        let record = make_facts(operator_seed, epoch, "harbor");
        let announcement = make_announcement(
            world_seed,
            Visibility::Listed,
            world_subject(node_seed),
            Some(record.facts.digest_bytes()),
            seq,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let source = if direct {
            ListingSource::Direct
        } else {
            ListingSource::Registry
        };

        let listing = verify_listing(&announcement, Some(&record), source, BASE_NOW).unwrap();
        let expected_world_id = key_from_seed(world_seed).verifying_key().to_bytes();
        let expected_node_id = key_from_seed(node_seed).verifying_key().to_bytes();
        let expected_op =
            ProviderIdentity::from_verifying_key(&key_from_seed(operator_seed).verifying_key());
        let packet = announcement.to_bytes().unwrap();
        let expected_addr = *blake3::hash(&packet).as_bytes();

        prop_assert_eq!(listing.world_id(), expected_world_id);
        prop_assert_eq!(listing.content_address, expected_addr);
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id: expected_node_id });
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Verified(record));
        prop_assert_eq!(listing.operator(), Some(&expected_op));
    }

    #[test]
    fn unlisted_world_is_refused_in_registry_but_allowed_direct(
        world_seed in 1_u8..=120,
        node_seed in 1_u8..=120,
        seq in 1_u64..10_000,
    ) {
        let announcement = make_announcement(
            world_seed,
            Visibility::Unlisted,
            world_subject(node_seed),
            None,
            seq,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );

        let reg_err =
            verify_listing(&announcement, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(reg_err.clone(), ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");

        let direct_ok =
            verify_listing(&announcement, None, ListingSource::Direct, BASE_NOW).unwrap();
        prop_assert_eq!(direct_ok.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(direct_ok.operator(), None);
    }

    #[test]
    fn facts_binding_mismatches_and_missing_records_refuse_whole_listing(
        world_seed in 1_u8..=120,
        operator_seed in 121_u8..=240,
        node_seed in 1_u8..=120,
        epoch_a in 1_u64..5_000,
        epoch_delta in 1_u64..5_000,
    ) {
        let record_a = make_facts(operator_seed, epoch_a, "harbor");
        let record_b = make_facts(operator_seed, epoch_a.saturating_add(epoch_delta), "harbor");

        let bound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            world_subject(node_seed),
            Some(record_a.facts.digest_bytes()),
            1,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let missing =
            verify_listing(&bound_ann, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(missing.clone(), ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        let mismatch = verify_listing(&bound_ann, Some(&record_b), ListingSource::Registry, BASE_NOW)
            .unwrap_err();
        prop_assert_eq!(mismatch.clone(), ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        let unbound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            world_subject(node_seed),
            None,
            2,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let extra = verify_listing(
            &unbound_ann,
            Some(&record_a),
            ListingSource::Registry,
            BASE_NOW,
        )
        .unwrap_err();
        prop_assert_eq!(extra, ListingRefusal::FactsMismatch);
    }

    #[test]
    fn tampered_facts_signature_is_refused_with_facts_signature_code(
        world_seed in 1_u8..=120,
        operator_seed in 121_u8..=240,
        node_seed in 1_u8..=120,
        epoch in 1_u64..5_000,
        flip_idx in 0_usize..64,
        flip_mask in 1_u8..=255,
    ) {
        let mut record = make_facts(operator_seed, epoch, "harbor");
        let digest = record.facts.digest_bytes();
        record.signature[flip_idx] ^= flip_mask;

        let announcement = make_announcement(
            world_seed,
            Visibility::Listed,
            world_subject(node_seed),
            Some(digest),
            1,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let err =
            verify_listing(&announcement, Some(&record), ListingSource::Registry, BASE_NOW)
                .unwrap_err();
        prop_assert_eq!(err.clone(), ListingRefusal::FactsSignature);
        prop_assert_eq!(err.code(), "listing.facts_signature");
    }

    #[test]
    fn app_listings_accept_unbound_and_refuse_bound_facts(
        world_seed in 1_u8..=120,
        operator_seed in 121_u8..=240,
        content_byte in any::<u8>(),
        seq in 1_u64..10_000,
    ) {
        let app_unbound = make_announcement(
            world_seed,
            Visibility::Listed,
            app_subject(content_byte),
            None,
            seq,
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let listing =
            verify_listing(&app_unbound, None, ListingSource::Registry, BASE_NOW).unwrap();
        prop_assert_eq!(
            listing.subject,
            ListingSubject::App {
                content_hash: [content_byte; 32],
            }
        );
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let record = make_facts(operator_seed, 1, "app-world");
        let app_bound = make_announcement(
            world_seed,
            Visibility::Listed,
            app_subject(content_byte),
            Some(record.facts.digest_bytes()),
            seq.saturating_add(1),
            BASE_NOW - 60,
            BASE_NOW + 3_600,
        );
        let err = verify_listing(&app_bound, Some(&record), ListingSource::Registry, BASE_NOW)
            .unwrap_err();
        prop_assert_eq!(err.clone(), ListingRefusal::FactsOnApp);
        prop_assert_eq!(err.code(), "listing.facts_on_app");
    }

    #[test]
    fn expired_announcement_is_refused_with_announcement_code(
        world_seed in 1_u8..=120,
        node_seed in 1_u8..=120,
        ttl in 1_u64..3_600,
        overdue in 1_u64..3_600,
    ) {
        let issued_at = BASE_NOW;
        let expires_at = issued_at.saturating_add(ttl);
        let announcement = make_announcement(
            world_seed,
            Visibility::Listed,
            world_subject(node_seed),
            None,
            1,
            issued_at,
            expires_at,
        );
        let check_now = expires_at.saturating_add(overdue);
        let err = verify_listing(&announcement, None, ListingSource::Direct, check_now).unwrap_err();
        prop_assert!(matches!(err, ListingRefusal::Announcement(_)));
        prop_assert_eq!(err.code(), "listing.announcement");
    }
}
