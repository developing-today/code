//! Property-based tests for `id_sync::listing` (#18855, #6287, #4406).
//!
//! Run 148 (`gemini-id-sync-audit-r148`) producer-authored test suite.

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

const BASE_TIME: u64 = 1_763_500_000;

fn make_world_facts(operator: &SigningKey, epoch: u64, issued_at: u64) -> SignedWorldFacts {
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

fn make_announcement(
    world_key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Result<SignedAnnouncement, anyhow::Error> {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "a quiet test world".to_owned(),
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
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_world_listing_verified_facts_and_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        wrong_op_delta in 1u8..=255u8,
        node_id in any::<[u8; 32]>(),
        seq in 1u64..10_000u64,
        epoch in 1u64..1_000u64,
        is_direct in any::<bool>(),
        ttl in 60u64..86_400u64,
        now_offset in 0u64..59u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let mut wrong_op_seed = op_seed;
        wrong_op_seed[0] = wrong_op_seed[0].wrapping_add(wrong_op_delta);
        let wrong_op_key = SigningKey::from_bytes(&wrong_op_seed);

        let issued_at = BASE_TIME;
        let expires_at = issued_at.saturating_add(ttl);
        let now = issued_at.saturating_add(now_offset);
        let source = if is_direct {
            ListingSource::Direct
        } else {
            ListingSource::Registry
        };

        let facts = make_world_facts(&op_key, epoch, issued_at);
        let Ok(signed) = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            Some(facts.facts.digest_bytes()),
        ) else {
            prop_assert!(false, "signing valid listed world announcement must succeed");
            return Ok(());
        };

        let Ok(listing) = verify_listing(&signed, Some(&facts), source, now) else {
            prop_assert!(false, "verify_listing must accept valid announcement and matching facts");
            return Ok(());
        };

        let Ok(packet) = signed.to_bytes() else {
            prop_assert!(false, "serializing signed announcement must succeed");
            return Ok(());
        };

        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(listing.operator(), Some(&facts.facts.operator));
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());

        // Missing bound facts must refuse the entire listing.
        let missing = verify_listing(&signed, None, source, now);
        prop_assert_eq!(missing.as_ref().err(), Some(&ListingRefusal::FactsMissing));
        if let Err(err) = missing {
            prop_assert_eq!(err.code(), "listing.facts_missing");
        }

        // Facts signed by a different operator key must refuse with FactsSignature.
        let mut forged = facts.clone();
        forged.signature = SignedWorldFacts::sign(forged.facts.clone(), &wrong_op_key).signature;
        let bad_sig = verify_listing(&signed, Some(&forged), source, now);
        prop_assert_eq!(bad_sig.as_ref().err(), Some(&ListingRefusal::FactsSignature));
        if let Err(err) = bad_sig {
            prop_assert_eq!(err.code(), "listing.facts_signature");
        }
    }

    #[test]
    fn proptest_unlisted_visibility_and_expiry_refusal_matrix(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in 1u64..10_000u64,
        ttl in 60u64..86_400u64,
        past_delta in 0u64..10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let issued_at = BASE_TIME;
        let expires_at = issued_at.saturating_add(ttl);

        let Ok(signed) = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Unlisted,
            issued_at,
            expires_at,
            seq,
            None,
        ) else {
            prop_assert!(false, "signing valid unlisted world announcement must succeed");
            return Ok(());
        };

        // Direct lookup accepts an unlisted world with no bound facts.
        let Ok(direct_listing) = verify_listing(&signed, None, ListingSource::Direct, issued_at)
        else {
            prop_assert!(false, "direct lookup must accept live unlisted world");
            return Ok(());
        };
        prop_assert_eq!(&direct_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct_listing.operator(), None);

        // Registry source must refuse an unlisted world.
        let reg_res = verify_listing(&signed, None, ListingSource::Registry, issued_at);
        prop_assert_eq!(reg_res.as_ref().err(), Some(&ListingRefusal::UnlistedInRegistry));
        if let Err(err) = reg_res {
            prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
        }

        // At or after expires_at, even direct lookup must refuse with Announcement.
        let expired_now = expires_at.saturating_add(past_delta);
        let exp_res = verify_listing(&signed, None, ListingSource::Direct, expired_now);
        match exp_res {
            Err(err @ ListingRefusal::Announcement(_)) => {
                prop_assert_eq!(err.code(), "listing.announcement");
            }
            other => {
                prop_assert!(false, "expected Announcement refusal for expired listing, got {other:?}");
            }
        }
    }

    #[test]
    fn proptest_app_listing_and_facts_binding_refusals(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in 1u64..10_000u64,
        hash_flip in 1u8..=255u8,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let issued_at = BASE_TIME;
        let expires_at = issued_at.saturating_add(3_600);
        let facts = make_world_facts(&op_key, 1, issued_at);

        // Valid app listing without facts succeeds.
        let Ok(app_unbound) = make_announcement(
            &world_key,
            Subject::Program { content_hash },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            None,
        ) else {
            prop_assert!(false, "signing valid app announcement must succeed");
            return Ok(());
        };
        let Ok(app_listing) = verify_listing(&app_unbound, None, ListingSource::Registry, issued_at)
        else {
            prop_assert!(false, "verify_listing must accept unbound app announcement");
            return Ok(());
        };
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&app_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(app_listing.operator(), None);

        // App announcement binding a facts_hash must be refused with FactsOnApp.
        let Ok(app_with_hash) = make_announcement(
            &world_key,
            Subject::Program { content_hash },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq.saturating_add(1),
            Some(facts.facts.digest_bytes()),
        ) else {
            prop_assert!(false, "signing app announcement with facts_hash must succeed");
            return Ok(());
        };
        let app_err_some = verify_listing(&app_with_hash, Some(&facts), ListingSource::Direct, issued_at);
        prop_assert_eq!(app_err_some.as_ref().err(), Some(&ListingRefusal::FactsOnApp));
        if let Err(err) = app_err_some {
            prop_assert_eq!(err.code(), "listing.facts_on_app");
        }
        let app_err_none = verify_listing(&app_with_hash, None, ListingSource::Direct, issued_at);
        prop_assert_eq!(app_err_none.as_ref().err(), Some(&ListingRefusal::FactsOnApp));

        // Unbound world announcement given an unsolicited facts record must refuse with FactsMismatch.
        let Ok(world_unbound) = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            None,
        ) else {
            prop_assert!(false, "signing unbound world announcement must succeed");
            return Ok(());
        };
        let extra_facts_err =
            verify_listing(&world_unbound, Some(&facts), ListingSource::Registry, issued_at);
        prop_assert_eq!(extra_facts_err.as_ref().err(), Some(&ListingRefusal::FactsMismatch));
        if let Err(err) = extra_facts_err {
            prop_assert_eq!(err.code(), "listing.facts_mismatch");
        }

        // World announcement binding a mismatched digest must refuse with FactsMismatch.
        let mut wrong_digest = facts.facts.digest_bytes();
        wrong_digest[0] ^= hash_flip;
        let Ok(world_wrong_hash) = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq.saturating_add(2),
            Some(wrong_digest),
        ) else {
            prop_assert!(false, "signing world announcement with wrong digest must succeed");
            return Ok(());
        };
        let mismatch_err =
            verify_listing(&world_wrong_hash, Some(&facts), ListingSource::Registry, issued_at);
        prop_assert_eq!(mismatch_err.as_ref().err(), Some(&ListingRefusal::FactsMismatch));
    }
}
