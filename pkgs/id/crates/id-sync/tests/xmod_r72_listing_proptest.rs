//! Property-based audit suite for `id_sync::listing` (Run 72, Refs #4406).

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

fn make_facts(operator_seed: [u8; 32], epoch: u64, issued_at: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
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
        &operator,
    )
}

fn make_announcement(
    world_seed: [u8; 32],
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "verified world".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

proptest! {
    /// A valid `Listed` world announcement with matching signed facts verifies for both
    /// `Registry` and `Direct` sources, returning the exact `world_id`, `operator`, and
    /// `blake3` packet `content_address`.
    #[test]
    fn verified_world_listing_binds_facts_operator_and_blake3_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1_u64..=10_000_u64,
        seq in 1_u64..=10_000_u64,
        issued_at in 1_000_u64..=10_000_000_u64,
        ttl in 60_u64..=86_400_u64,
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let now = issued_at + (ttl / 2);
        let record = make_facts(op_seed, epoch, issued_at);
        let ann = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            issued_at,
            expires_at,
            seq,
        );
        let expected_hash = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();
        let expected_world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let expected_op = ProviderIdentity::from_verifying_key(
            &SigningKey::from_bytes(&op_seed).verifying_key(),
        );

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&ann, Some(&record), source, now).unwrap();
            prop_assert_eq!(listing.world_id(), expected_world_id);
            prop_assert_eq!(listing.operator(), Some(&expected_op));
            prop_assert_eq!(listing.content_address, expected_hash);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.facts, ListingFacts::Verified(record.clone()));
        }
    }

    /// `Visibility::Unlisted` is refused for `ListingSource::Registry` (`UnlistedInRegistry`)
    /// and allowed for `ListingSource::Direct`; app listings succeed unbound and refuse any
    /// bound `facts_hash` (`FactsOnApp`).
    #[test]
    fn visibility_and_app_subject_rules_enforced_fail_closed(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_000_u64..=10_000_000_u64,
    ) {
        let expires_at = issued_at + 3_600;
        let now = issued_at + 10;

        let unlisted = make_announcement(
            world_seed,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            issued_at,
            expires_at,
            1,
        );
        let reg_err = verify_listing(&unlisted, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(&reg_err, &ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");

        let direct = verify_listing(&unlisted, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);

        // Unbound app listing succeeds.
        let app_unbound = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            issued_at,
            expires_at,
            2,
        );
        let app_listing = verify_listing(&app_unbound, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(app_listing.facts, ListingFacts::Unbound);

        // App listing with facts_hash is refused with FactsOnApp.
        let record = make_facts(op_seed, 1, issued_at);
        let app_bound = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(record.facts.digest_bytes()),
            issued_at,
            expires_at,
            3,
        );
        let app_err = verify_listing(&app_bound, Some(&record), ListingSource::Direct, now).unwrap_err();
        prop_assert_eq!(&app_err, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");
    }

    /// Missing facts, mismatched facts, bad operator signatures, and expired announcements
    /// are all refused with their exact `ListingRefusal` variants and machine codes.
    #[test]
    fn facts_and_signature_refusal_paths_never_fallback(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000_u64..=10_000_000_u64,
    ) {
        prop_assume!(op_seed != other_op_seed);
        let expires_at = issued_at + 3_600;
        let now = issued_at + 10;

        let record = make_facts(op_seed, 1, issued_at);
        let other_epoch = make_facts(op_seed, 2, issued_at);
        let bound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            issued_at,
            expires_at,
            1,
        );

        // FactsMissing
        let missing = verify_listing(&bound_ann, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(&missing, &ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        // FactsMismatch (wrong digest)
        let mismatch = verify_listing(&bound_ann, Some(&other_epoch), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(&mismatch, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        // FactsMismatch (supplied when unbound)
        let unbound_ann = make_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            issued_at,
            expires_at,
            2,
        );
        prop_assert_eq!(
            verify_listing(&unbound_ann, Some(&record), ListingSource::Registry, now),
            Err(ListingRefusal::FactsMismatch)
        );

        // FactsSignature (forged signature)
        let mut bad_sig_record = record.clone();
        bad_sig_record.signature = SignedWorldFacts::sign(
            record.facts.clone(),
            &SigningKey::from_bytes(&other_op_seed),
        )
        .signature;
        let sig_err = verify_listing(&bound_ann, Some(&bad_sig_record), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(&sig_err, &ListingRefusal::FactsSignature);
        prop_assert_eq!(sig_err.code(), "listing.facts_signature");

        // Expired announcement -> ListingRefusal::Announcement(_)
        let exp_err = verify_listing(&bound_ann, Some(&record), ListingSource::Registry, expires_at).unwrap_err();
        prop_assert!(matches!(exp_err, ListingRefusal::Announcement(_)));
        prop_assert_eq!(exp_err.code(), "listing.announcement");
    }
}
