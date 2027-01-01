#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::listing`.
//!
//! Covers world/app listing verification, content-address derivation,
//! visibility/source enforcement, facts binding, and refusal codes.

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

fn make_facts(op_seed: u8, epoch: u64) -> SignedWorldFacts {
    let op_key = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        &op_key,
    )
}

fn make_signed_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let wk = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &wk,
        Announcement {
            world_id: wk.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "audit listing".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn listed_world_with_bound_facts_verifies_and_matches_content_address(
        world_seed in 1u8..60,
        op_seed in 61u8..120,
        node_seed in 121u8..180,
        epoch in 1u64..10_000,
        seq in 1u64..10_000,
    ) {
        let record = make_facts(op_seed, epoch);
        let node_id = SigningKey::from_bytes(&[node_seed; 32])
            .verifying_key()
            .to_bytes();
        let ann = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            BASE_NOW - 60,
            BASE_NOW + 3_600,
            seq,
        );

        let expected_ca = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();
        let expected_wid = SigningKey::from_bytes(&[world_seed; 32])
            .verifying_key()
            .to_bytes();

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&ann, Some(&record), source, BASE_NOW).unwrap();
            prop_assert_eq!(listing.world_id(), expected_wid);
            prop_assert_eq!(listing.content_address, expected_ca);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
            prop_assert_eq!(listing.facts, ListingFacts::Verified(record.clone()));
        }
    }

    #[test]
    fn unlisted_world_rejected_by_registry_but_accepted_direct(
        world_seed in 1u8..60,
        node_seed in 61u8..120,
        seq in 1u64..1_000,
    ) {
        let node_id = [node_seed; 32];
        let ann = make_signed_announcement(
            world_seed,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            BASE_NOW - 30,
            BASE_NOW + 3_600,
            seq,
        );

        let reg_err = verify_listing(&ann, None, ListingSource::Registry, BASE_NOW).unwrap_err();
        prop_assert_eq!(&reg_err, &ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");

        let direct = verify_listing(&ann, None, ListingSource::Direct, BASE_NOW).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn facts_binding_and_app_refusal_paths(
        world_seed in 1u8..50,
        op_seed in 51u8..100,
        content_hash in any::<[u8; 32]>(),
        flip in 1u8..=255,
    ) {
        let record = make_facts(op_seed, 1);
        let digest = record.facts.digest_bytes();
        let world_subject = Subject::Endpoint { node_id: [8; 32], relay: None };

        let ann_bound = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            world_subject.clone(),
            Some(digest),
            BASE_NOW - 10,
            BASE_NOW + 3_600,
            1,
        );
        let err_missing =
            verify_listing(&ann_bound, None, ListingSource::Direct, BASE_NOW).unwrap_err();
        prop_assert_eq!(&err_missing, &ListingRefusal::FactsMissing);
        prop_assert_eq!(err_missing.code(), "listing.facts_missing");

        let ann_unbound = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            world_subject.clone(),
            None,
            BASE_NOW - 10,
            BASE_NOW + 3_600,
            2,
        );
        let err_unexpected =
            verify_listing(&ann_unbound, Some(&record), ListingSource::Direct, BASE_NOW)
                .unwrap_err();
        prop_assert_eq!(&err_unexpected, &ListingRefusal::FactsMismatch);
        prop_assert_eq!(err_unexpected.code(), "listing.facts_mismatch");

        let mut wrong_digest = digest;
        wrong_digest[0] ^= flip;
        let ann_wrong = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            world_subject,
            Some(wrong_digest),
            BASE_NOW - 10,
            BASE_NOW + 3_600,
            3,
        );
        let err_mismatch =
            verify_listing(&ann_wrong, Some(&record), ListingSource::Direct, BASE_NOW)
                .unwrap_err();
        prop_assert_eq!(err_mismatch, ListingRefusal::FactsMismatch);

        let mut bad_sig = record.clone();
        bad_sig.signature = [0u8; 64];
        let err_sig =
            verify_listing(&ann_bound, Some(&bad_sig), ListingSource::Direct, BASE_NOW)
                .unwrap_err();
        prop_assert_eq!(&err_sig, &ListingRefusal::FactsSignature);
        prop_assert_eq!(err_sig.code(), "listing.facts_signature");

        let ann_app_bad = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(digest),
            BASE_NOW - 10,
            BASE_NOW + 3_600,
            4,
        );
        let err_app =
            verify_listing(&ann_app_bad, Some(&record), ListingSource::Direct, BASE_NOW)
                .unwrap_err();
        prop_assert_eq!(&err_app, &ListingRefusal::FactsOnApp);
        prop_assert_eq!(err_app.code(), "listing.facts_on_app");

        let ann_app_ok = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            BASE_NOW - 10,
            BASE_NOW + 3_600,
            5,
        );
        let app_listing =
            verify_listing(&ann_app_ok, None, ListingSource::Registry, BASE_NOW).unwrap();
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(app_listing.facts, ListingFacts::Unbound);
    }

    #[test]
    fn expired_or_tampered_announcement_returns_announcement_refusal(
        world_seed in 1u8..60,
        past_expiry in 0u64..10_000,
        flip in 1u8..=255,
    ) {
        let ann = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id: [3; 32], relay: None },
            None,
            BASE_NOW - 100,
            BASE_NOW + 3_600,
            1,
        );
        let expired_now = BASE_NOW + 3_600 + past_expiry;
        let err_exp = verify_listing(&ann, None, ListingSource::Direct, expired_now).unwrap_err();
        prop_assert_eq!(err_exp.code(), "listing.announcement");

        let mut tampered = ann;
        tampered.signature[0] ^= flip;
        let err_sig = verify_listing(&tampered, None, ListingSource::Direct, BASE_NOW).unwrap_err();
        prop_assert_eq!(err_sig.code(), "listing.announcement");
    }
}
