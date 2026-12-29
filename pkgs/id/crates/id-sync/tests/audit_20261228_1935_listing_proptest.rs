#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::listing`] (verified
//! world/app listings, facts binding, visibility enforcement, and refusal codes).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

const BASE_TIME: u64 = 1_763_500_000;

fn arb_source() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn build_world_facts(operator: &SigningKey, epoch: u64, issued_at: u64) -> SignedWorldFacts {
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
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

fn build_signed_announcement(
    world_key: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
        subject,
        occupancy,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body).unwrap()
}

proptest! {
    #[test]
    fn prop_listed_world_with_bound_facts_verifies_and_commits_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in any::<u64>(),
        epoch in any::<u64>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        frac in 0u64..1000,
        source in arb_source(),
        occupancy in arb_occupancy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let operator_key = SigningKey::from_bytes(&op_seed);
        let issued_at = BASE_TIME;
        let expires_at = issued_at + lifetime;
        let now = issued_at + (frac % lifetime);

        let record = build_world_facts(&operator_key, epoch, issued_at);
        let signed = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy,
            issued_at,
            expires_at,
            seq,
            Some(record.facts.digest_bytes()),
        );

        let listing = verify_listing(&signed, Some(&record), source, now).unwrap();
        let packet = signed.to_bytes().unwrap();

        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(&listing.facts, &ListingFacts::Verified(record));
        prop_assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(
                &operator_key.verifying_key()
            ))
        );
    }

    #[test]
    fn prop_unlisted_world_refused_in_registry_but_accepted_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in any::<u64>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let signed = build_signed_announcement(
            &world_key,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Occupancy::HasRoom,
            BASE_TIME,
            BASE_TIME + 3_600,
            seq,
            None,
        );

        let registry_err = verify_listing(&signed, None, ListingSource::Registry, BASE_TIME + 60)
            .unwrap_err();
        prop_assert_eq!(&registry_err, &ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(registry_err.code(), "listing.unlisted_in_registry");

        let direct = verify_listing(&signed, None, ListingSource::Direct, BASE_TIME + 60).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn prop_facts_binding_refusal_paths(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in any::<u64>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let operator_key = SigningKey::from_bytes(&op_seed);
        let mut wrong_seed = op_seed;
        wrong_seed[0] ^= 0xFF;
        let wrong_operator_key = SigningKey::from_bytes(&wrong_seed);

        let record = build_world_facts(&operator_key, epoch, BASE_TIME);
        let other_record = build_world_facts(&operator_key, epoch.wrapping_add(1), BASE_TIME);

        let bound_ann = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Occupancy::HasRoom,
            BASE_TIME,
            BASE_TIME + 3_600,
            1,
            Some(record.facts.digest_bytes()),
        );
        let unbound_ann = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Occupancy::HasRoom,
            BASE_TIME,
            BASE_TIME + 3_600,
            2,
            None,
        );

        // Bound hash with missing facts record.
        let missing = verify_listing(&bound_ann, None, ListingSource::Registry, BASE_TIME + 10)
            .unwrap_err();
        prop_assert_eq!(&missing, &ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        // Unbound announcement with unexpected facts record.
        let unexpected =
            verify_listing(&unbound_ann, Some(&record), ListingSource::Registry, BASE_TIME + 10)
                .unwrap_err();
        prop_assert_eq!(&unexpected, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(unexpected.code(), "listing.facts_mismatch");

        // Bound hash with mismatched facts record digest.
        let mismatched = verify_listing(
            &bound_ann,
            Some(&other_record),
            ListingSource::Registry,
            BASE_TIME + 10,
        )
        .unwrap_err();
        prop_assert_eq!(mismatched, ListingRefusal::FactsMismatch);

        // Bound hash matching digest, but invalid operator signature.
        let mut forged = record.clone();
        forged.signature = SignedWorldFacts::sign(record.facts, &wrong_operator_key).signature;
        let bad_sig =
            verify_listing(&bound_ann, Some(&forged), ListingSource::Registry, BASE_TIME + 10)
                .unwrap_err();
        prop_assert_eq!(&bad_sig, &ListingRefusal::FactsSignature);
        prop_assert_eq!(bad_sig.code(), "listing.facts_signature");
    }

    #[test]
    fn prop_app_listing_preserves_content_hash_and_rejects_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        source in arb_source(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let operator_key = SigningKey::from_bytes(&op_seed);
        let record = build_world_facts(&operator_key, 1, BASE_TIME);

        let app_unbound = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            Occupancy::HasRoom,
            BASE_TIME,
            BASE_TIME + 3_600,
            1,
            None,
        );
        let listing = verify_listing(&app_unbound, None, source, BASE_TIME + 10).unwrap();
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let app_bound = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            Occupancy::HasRoom,
            BASE_TIME,
            BASE_TIME + 3_600,
            2,
            Some(record.facts.digest_bytes()),
        );
        let err_some = verify_listing(&app_bound, Some(&record), source, BASE_TIME + 10).unwrap_err();
        prop_assert_eq!(&err_some, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(err_some.code(), "listing.facts_on_app");

        let err_none = verify_listing(&app_bound, None, source, BASE_TIME + 10).unwrap_err();
        prop_assert_eq!(err_none, ListingRefusal::FactsOnApp);
    }

    #[test]
    fn prop_expired_or_tampered_announcement_is_refused(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        extra_secs in 0u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let expires_at = BASE_TIME + lifetime;
        let signed = build_signed_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Occupancy::HasRoom,
            BASE_TIME,
            expires_at,
            1,
            None,
        );

        let expired = verify_listing(
            &signed,
            None,
            ListingSource::Registry,
            expires_at.saturating_add(extra_secs),
        )
        .unwrap_err();
        prop_assert!(matches!(expired, ListingRefusal::Announcement(_)));
        prop_assert_eq!(expired.code(), "listing.announcement");

        let mut tampered = signed;
        tampered.announcement.seq = tampered.announcement.seq.wrapping_add(1);
        let bad_ann =
            verify_listing(&tampered, None, ListingSource::Registry, BASE_TIME).unwrap_err();
        prop_assert!(matches!(bad_ann, ListingRefusal::Announcement(_)));
        prop_assert_eq!(bad_ann.code(), "listing.announcement");
    }
}

#[test]
fn all_refusal_codes_are_distinct_and_namespaced() {
    let variants = [
        ListingRefusal::Announcement("expired".to_owned()),
        ListingRefusal::UnlistedInRegistry,
        ListingRefusal::FactsMissing,
        ListingRefusal::FactsMismatch,
        ListingRefusal::FactsSignature,
        ListingRefusal::FactsOnApp,
    ];
    let mut codes = std::collections::BTreeSet::new();
    for variant in &variants {
        let code = variant.code();
        assert!(code.starts_with("listing."), "unexpected code: {code}");
        assert!(!variant.to_string().is_empty());
        assert!(codes.insert(code), "duplicate refusal code: {code}");
    }
    assert_eq!(codes.len(), variants.len());
}
