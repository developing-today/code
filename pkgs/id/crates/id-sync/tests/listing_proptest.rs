//! Property-based tests for `id_sync::listing` (#18855, IDEA-0512).
//!
//! Covers:
//! - `SignedAnnouncement` wire round-trip (`to_bytes` / `from_bytes`) and
//!   BLAKE3 content-address stability through `verify_listing`.
//! - World listings with bound `SignedWorldFacts` vs unbound listings and
//!   `Listing::world_id()` / `Listing::operator()` invariants.
//! - App (`Subject::Program`) listings and `ListingRefusal::FactsOnApp`.
//! - Visibility enforcement (`Unlisted` refused for `ListingSource::Registry`,
//!   accepted for `ListingSource::Direct`).
//! - Exhaustive `ListingRefusal` error paths (`FactsMissing`, `FactsMismatch`,
//!   `FactsSignature`, `Announcement` expiry/tamper) and `ListingRefusal::code()`
//!   stability.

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

fn make_facts(
    operator_seed: [u8; 32],
    epoch: u64,
    issued_at: u64,
) -> (SigningKey, SignedWorldFacts) {
    let operator = SigningKey::from_bytes(&operator_seed);
    let record = SignedWorldFacts::sign(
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
        &operator,
    );
    (operator, record)
}

fn make_announcement(
    world_sk: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_sk, body).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A valid listed world announcement with bound facts verifies through
    /// `verify_listing`, survives `to_bytes`/`from_bytes` round-trip with an
    /// identical BLAKE3 `content_address`, and exposes the verified operator.
    #[test]
    fn prop_world_listing_round_trip_and_bound_facts(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
        offset_frac in 0u64..100,
        epoch in 1u64..10_000,
        seq in 1u64..10_000,
        from_registry in any::<bool>(),
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let (op_sk, record) = make_facts(op_seed, epoch, issued_at);
        let now = issued_at + (offset_frac % lifetime);
        let source = if from_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };

        let signed = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(record.facts.digest_bytes()),
            issued_at,
            lifetime,
            seq,
        );

        let wire = signed.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();

        let listing_orig = verify_listing(&signed, Some(&record), source, now).unwrap();
        let listing_rt = verify_listing(&decoded, Some(&record), source, now).unwrap();

        prop_assert_eq!(&listing_orig, &listing_rt);
        prop_assert_eq!(listing_orig.world_id(), world_sk.verifying_key().to_bytes());
        prop_assert_eq!(listing_orig.content_address, *blake3::hash(&wire).as_bytes());
        prop_assert_eq!(listing_orig.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing_orig.facts.clone(), ListingFacts::Verified(record));
        prop_assert_eq!(
            listing_orig.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_sk.verifying_key()))
        );
    }

    /// Unlisted worlds are always refused for `ListingSource::Registry` with
    /// `UnlistedInRegistry`, and always accepted for `ListingSource::Direct`.
    #[test]
    fn prop_unlisted_visibility_source_gate(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let now = issued_at + 1;

        let signed = make_announcement(
            &world_sk,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            issued_at,
            lifetime,
            1,
        );

        let err = verify_listing(&signed, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
        prop_assert_eq!(err, ListingRefusal::UnlistedInRegistry);

        let direct = verify_listing(&signed, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
        prop_assert_eq!(direct.subject, ListingSubject::World { node_id });
    }

    /// App (`Subject::Program`) listings accept unbound facts and carry
    /// `content_hash`, but any bound `facts_hash` is refused with `FactsOnApp`.
    #[test]
    fn prop_app_listing_forbids_world_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let (_op_sk, record) = make_facts(op_seed, 1, issued_at);
        let now = issued_at + 1;
        let subject = Subject::Program { content_hash };

        let unbound_app = make_announcement(
            &world_sk,
            Visibility::Listed,
            subject.clone(),
            None,
            issued_at,
            lifetime,
            1,
        );
        let listing = verify_listing(&unbound_app, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        // Supplying extra facts when unbound returns FactsMismatch.
        prop_assert_eq!(
            verify_listing(&unbound_app, Some(&record), ListingSource::Registry, now).unwrap_err(),
            ListingRefusal::FactsMismatch
        );

        // Binding a facts_hash on an app returns FactsOnApp regardless of whether
        // a facts record was supplied.
        let bound_app = make_announcement(
            &world_sk,
            Visibility::Listed,
            subject,
            Some(record.facts.digest_bytes()),
            issued_at,
            lifetime,
            2,
        );
        let err_with = verify_listing(&bound_app, Some(&record), ListingSource::Registry, now).unwrap_err();
        let err_without = verify_listing(&bound_app, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err_with.code(), "listing.facts_on_app");
        prop_assert_eq!(err_with, ListingRefusal::FactsOnApp);
        prop_assert_eq!(err_without, ListingRefusal::FactsOnApp);
    }

    /// Facts binding errors (`FactsMissing`, `FactsMismatch`, `FactsSignature`)
    /// and expiry (`Announcement`) never fall back to an unbound listing.
    #[test]
    fn prop_refusal_paths_never_fallback(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed_a in any::<[u8; 32]>(),
        op_seed_b in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
        expire_extra in 0u64..10_000,
    ) {
        prop_assume!(op_seed_a != op_seed_b);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let (_op_a, record_a) = make_facts(op_seed_a, 1, issued_at);
        let (op_b, record_b) = make_facts(op_seed_b, 2, issued_at);
        let now = issued_at + 1;

        let bound = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(record_a.facts.digest_bytes()),
            issued_at,
            lifetime,
            1,
        );

        // Missing bound facts -> FactsMissing.
        let err_missing = verify_listing(&bound, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err_missing.code(), "listing.facts_missing");
        prop_assert_eq!(err_missing, ListingRefusal::FactsMissing);

        // Digest mismatch -> FactsMismatch.
        let err_mismatch =
            verify_listing(&bound, Some(&record_b), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err_mismatch.code(), "listing.facts_mismatch");
        prop_assert_eq!(err_mismatch, ListingRefusal::FactsMismatch);

        // Wrong operator signature over matching digest -> FactsSignature.
        let mut forged_facts = record_a.clone();
        forged_facts.signature = SignedWorldFacts::sign(forged_facts.facts.clone(), &op_b).signature;
        let err_sig =
            verify_listing(&bound, Some(&forged_facts), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err_sig.code(), "listing.facts_signature");
        prop_assert_eq!(err_sig, ListingRefusal::FactsSignature);

        // Expired announcement (now >= expires_at) -> Announcement refusal.
        let expired_now = issued_at.saturating_add(lifetime).saturating_add(expire_extra);
        let err_exp =
            verify_listing(&bound, Some(&record_a), ListingSource::Registry, expired_now)
                .unwrap_err();
        prop_assert!(matches!(err_exp, ListingRefusal::Announcement(_)));
        prop_assert_eq!(err_exp.code(), "listing.announcement");
    }
}
