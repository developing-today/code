//! Property-based audit tests for `id_sync::listing`.
//!
//! Covers bound and unbound world listings, registry vs. direct visibility
//! enforcement, facts binding refusal codes, app-subject facts prohibition,
//! and announcement expiration refusal.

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

const NOW: u64 = 1_763_500_000;

fn make_facts(operator_seed: u8, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[operator_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "a quiet test world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

fn arb_source() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn listed_world_bound_and_unbound_invariants_hold(
        world_seed in 1u8..=100u8,
        operator_seed in 101u8..=200u8,
        node_byte in any::<u8>(),
        epoch in 1u64..10_000u64,
        seq in 1u64..10_000u64,
        source in arb_source(),
    ) {
        let node_id = [node_byte; 32];
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let record = make_facts(operator_seed, epoch);
        let bound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            subject.clone(),
            seq,
            Some(record.facts.digest_bytes()),
        );
        let bound = verify_listing(&bound_ann, Some(&record), source, NOW).unwrap();
        let expected_world_id = SigningKey::from_bytes(&[world_seed; 32])
            .verifying_key()
            .to_bytes();
        prop_assert_eq!(bound.world_id(), expected_world_id);
        prop_assert_eq!(bound.operator(), Some(&record.facts.operator));
        prop_assert_eq!(bound.subject, ListingSubject::World { node_id });
        prop_assert_eq!(bound.facts, ListingFacts::Verified(record));
        let packet = bound_ann.to_bytes().unwrap();
        prop_assert_eq!(bound.content_address, *blake3::hash(&packet).as_bytes());

        let unbound_ann = make_announcement(world_seed, Visibility::Listed, subject, seq, None);
        let unbound = verify_listing(&unbound_ann, None, source, NOW).unwrap();
        prop_assert_eq!(unbound.world_id(), expected_world_id);
        prop_assert_eq!(unbound.operator(), None);
        prop_assert_eq!(unbound.facts, ListingFacts::Unbound);
    }

    #[test]
    fn unlisted_world_is_refused_in_registry_and_accepted_direct(
        world_seed in 1u8..=100u8,
        node_byte in any::<u8>(),
        seq in 1u64..1_000u64,
    ) {
        let subject = Subject::Endpoint {
            node_id: [node_byte; 32],
            relay: None,
        };
        let announcement = make_announcement(world_seed, Visibility::Unlisted, subject, seq, None);

        let refusal = verify_listing(&announcement, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(&refusal, &ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(refusal.code(), "listing.unlisted_in_registry");

        let direct = verify_listing(&announcement, None, ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(direct.facts, ListingFacts::Unbound);
    }

    #[test]
    fn facts_binding_refusals_report_exact_codes(
        world_seed in 1u8..=80u8,
        operator_seed in 81u8..=160u8,
        other_operator_seed in 161u8..=240u8,
        epoch in 1u64..5_000u64,
    ) {
        let subject = Subject::Endpoint {
            node_id: [world_seed; 32],
            relay: None,
        };
        let record = make_facts(operator_seed, epoch);
        let bound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            subject.clone(),
            1,
            Some(record.facts.digest_bytes()),
        );

        let missing = verify_listing(&bound_ann, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(&missing, &ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        let unbound_ann = make_announcement(world_seed, Visibility::Listed, subject, 1, None);
        let extra = verify_listing(&unbound_ann, Some(&record), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&extra, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(extra.code(), "listing.facts_mismatch");

        let different = make_facts(operator_seed, epoch + 1);
        let mismatch = verify_listing(&bound_ann, Some(&different), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&mismatch, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        let mut forged = record;
        forged.signature = SignedWorldFacts::sign(
            forged.facts.clone(),
            &SigningKey::from_bytes(&[other_operator_seed; 32]),
        )
        .signature;
        let bad_sig = verify_listing(&bound_ann, Some(&forged), ListingSource::Registry, NOW)
            .unwrap_err();
        prop_assert_eq!(&bad_sig, &ListingRefusal::FactsSignature);
        prop_assert_eq!(bad_sig.code(), "listing.facts_signature");
    }

    #[test]
    fn app_subject_accepts_unbound_and_forbids_facts(
        world_seed in 1u8..=100u8,
        operator_seed in 101u8..=200u8,
        content_byte in any::<u8>(),
        source in arb_source(),
    ) {
        let content_hash = [content_byte; 32];
        let subject = Subject::Program { content_hash };
        let unbound_ann = make_announcement(world_seed, Visibility::Listed, subject.clone(), 1, None);
        let listing = verify_listing(&unbound_ann, None, source, NOW).unwrap();
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let record = make_facts(operator_seed, 1);
        let bound_app_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            subject,
            2,
            Some(record.facts.digest_bytes()),
        );
        let refusal_none = verify_listing(&bound_app_ann, None, source, NOW).unwrap_err();
        prop_assert_eq!(&refusal_none, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(refusal_none.code(), "listing.facts_on_app");

        let refusal_some = verify_listing(&bound_app_ann, Some(&record), source, NOW).unwrap_err();
        prop_assert_eq!(&refusal_some, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(refusal_some.code(), "listing.facts_on_app");
    }

    #[test]
    fn expired_announcement_is_refused(
        world_seed in 1u8..=100u8,
        extra_secs in 1u64..100_000u64,
        source in arb_source(),
    ) {
        let subject = Subject::Endpoint {
            node_id: [world_seed; 32],
            relay: None,
        };
        let announcement = make_announcement(world_seed, Visibility::Listed, subject, 1, None);
        let expired_now = NOW + 3_600 + extra_secs;
        let refusal = verify_listing(&announcement, None, source, expired_now).unwrap_err();
        prop_assert!(matches!(refusal, ListingRefusal::Announcement(_)));
        prop_assert_eq!(refusal.code(), "listing.announcement");
    }
}
