//! Property-based tests for `id_sync::listing` refusal precedence, wire
//! round-trips, and content-address invariants (#4406).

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
            world: "harbor-audit".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "aa".repeat(32),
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
        name: "harbor-audit".to_owned(),
        description: "listing audit test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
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

    /// A valid world listing with bound facts verifies through both direct and
    /// registry sources, preserves its BLAKE3 content address across wire
    /// serialization, and exposes the bound world_id and operator identity.
    #[test]
    fn world_listing_wire_roundtrip_and_identity_invariants(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
        offset in 0u64..3_600,
        epoch in 1u64..10_000,
        seq in 1u64..10_000,
        from_registry in any::<bool>(),
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let (op_sk, facts) = make_facts(op_seed, epoch, issued_at);
        let now = issued_at.saturating_add(offset % lifetime);
        let source = if from_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };

        let ann = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(facts.facts.digest_bytes()),
            issued_at,
            lifetime,
            seq,
        );
        let raw = ann.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&raw).unwrap();

        let listing_a = verify_listing(&ann, Some(&facts), source, now).unwrap();
        let listing_b = verify_listing(&decoded, Some(&facts), source, now).unwrap();

        prop_assert_eq!(listing_a.content_address, *blake3::hash(&raw).as_bytes());
        prop_assert_eq!(listing_a.content_address, listing_b.content_address);
        prop_assert_eq!(listing_a.world_id(), world_sk.verifying_key().to_bytes());
        prop_assert_eq!(listing_a.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing_a.facts.clone(), ListingFacts::Verified(facts));
        prop_assert_eq!(
            listing_a.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_sk.verifying_key()))
        );
    }

    /// Refusal precedence: expiry/announcement checks run before visibility;
    /// UnlistedInRegistry runs before FactsOnApp/FactsMissing; FactsOnApp runs
    /// before FactsMissing; FactsMismatch runs before FactsSignature.
    #[test]
    fn listing_refusal_precedence_and_stable_codes(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        op_a_seed in any::<[u8; 32]>(),
        op_b_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
        seq in 1u64..10_000,
    ) {
        prop_assume!(op_a_seed != op_b_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let (_op_a, facts_a) = make_facts(op_a_seed, 1, issued_at);
        let (op_b, facts_b) = make_facts(op_b_seed, 2, issued_at);
        let now_valid = issued_at.saturating_add(1);
        let now_expired = issued_at.saturating_add(lifetime).saturating_add(1);

        // 1. Expired unlisted app with bound facts -> Announcement wins first.
        let unlisted_app_with_facts = make_announcement(
            &world_sk,
            Visibility::Unlisted,
            Subject::Program { content_hash },
            Some(facts_a.facts.digest_bytes()),
            issued_at,
            lifetime,
            seq,
        );
        let err_expired = verify_listing(
            &unlisted_app_with_facts,
            None,
            ListingSource::Registry,
            now_expired,
        )
        .unwrap_err();
        prop_assert!(matches!(err_expired, ListingRefusal::Announcement(_)));
        prop_assert_eq!(err_expired.code(), "listing.announcement");

        // 2. Valid timestamp, still unlisted in registry -> UnlistedInRegistry wins before FactsOnApp.
        let err_unlisted = verify_listing(
            &unlisted_app_with_facts,
            None,
            ListingSource::Registry,
            now_valid,
        )
        .unwrap_err();
        prop_assert_eq!(err_unlisted.clone(), ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(err_unlisted.code(), "listing.unlisted_in_registry");

        // 3. Direct source allows Unlisted, so FactsOnApp wins before FactsMissing.
        let err_app_facts = verify_listing(
            &unlisted_app_with_facts,
            None,
            ListingSource::Direct,
            now_valid,
        )
        .unwrap_err();
        prop_assert_eq!(err_app_facts.clone(), ListingRefusal::FactsOnApp);
        prop_assert_eq!(err_app_facts.code(), "listing.facts_on_app");

        // 4. World announcement with bound facts: missing facts -> FactsMissing.
        let world_bound = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(facts_a.facts.digest_bytes()),
            issued_at,
            lifetime,
            seq,
        );
        let err_missing = verify_listing(&world_bound, None, ListingSource::Registry, now_valid)
            .unwrap_err();
        prop_assert_eq!(err_missing.clone(), ListingRefusal::FactsMissing);
        prop_assert_eq!(err_missing.code(), "listing.facts_missing");

        // 5. Wrong facts digest with forged signature -> FactsMismatch wins before FactsSignature.
        let mut wrong_and_forged = facts_b;
        wrong_and_forged.signature =
            SignedWorldFacts::sign(wrong_and_forged.facts.clone(), &world_sk).signature;
        let err_mismatch = verify_listing(
            &world_bound,
            Some(&wrong_and_forged),
            ListingSource::Registry,
            now_valid,
        )
        .unwrap_err();
        prop_assert_eq!(err_mismatch.clone(), ListingRefusal::FactsMismatch);
        prop_assert_eq!(err_mismatch.code(), "listing.facts_mismatch");

        // 6. Matching digest with forged signature -> FactsSignature.
        let mut right_digest_forged = facts_a;
        right_digest_forged.signature =
            SignedWorldFacts::sign(right_digest_forged.facts.clone(), &op_b).signature;
        let err_sig = verify_listing(
            &world_bound,
            Some(&right_digest_forged),
            ListingSource::Registry,
            now_valid,
        )
        .unwrap_err();
        prop_assert_eq!(err_sig.clone(), ListingRefusal::FactsSignature);
        prop_assert_eq!(err_sig.code(), "listing.facts_signature");
    }

    /// Unbound app and world listings succeed when no facts are supplied,
    /// return `ListingFacts::Unbound` and `operator() == None`, and refuse
    /// unsolicited facts with `FactsMismatch`.
    #[test]
    fn unbound_listings_accept_none_and_refuse_unsolicited_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_000u64..1_000_000_000,
        lifetime in 2u64..3_600,
        seq in 1u64..10_000,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let (_op, facts) = make_facts(op_seed, 1, issued_at);
        let now = issued_at.saturating_add(1);

        let app_ann = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            issued_at,
            lifetime,
            seq,
        );
        let listing = verify_listing(&app_ann, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert!(listing.facts == ListingFacts::Unbound);
        prop_assert!(listing.operator().is_none());

        let err = verify_listing(&app_ann, Some(&facts), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err, ListingRefusal::FactsMismatch);
    }
}
