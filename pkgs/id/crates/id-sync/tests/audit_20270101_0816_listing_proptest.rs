//! Property-based audit suite for `id_sync::listing` (#4406, #25105).
//!
//! Covers:
//! - Listed world with bound facts verifying operator identity, `ListingSubject::World`, and BLAKE3 `content_address`
//! - Unbound worlds and `Visibility::Unlisted` enforcement (`UnlistedInRegistry` vs `ListingSource::Direct`)
//! - `FactsMissing`, `FactsMismatch`, and `FactsSignature` refusals
//! - App listings (`Subject::Program`) carrying `content_hash` and refusing world facts (`FactsOnApp`)
//! - Expired and tampered announcements failing with `ListingRefusal::Announcement`
//! - Distinct sequences yielding distinct `content_address` digests and stable refusal machine codes

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn make_facts(op_seed: &[u8; 32], world_name: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(op_seed);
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
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn sign_announcement(
    world_key: &SigningKey,
    world_name: &str,
    visibility: Visibility,
    subject: Subject,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Result<SignedAnnouncement, TestCaseError> {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "listing audit world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: NOW.saturating_sub(60),
        expires_at: NOW.saturating_add(3_600),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body)
        .map_err(|e| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {e}")))
}

proptest! {
    #[test]
    fn listed_world_with_bound_facts_verifies_operator_and_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        epoch in 1u64..10_000,
        seq in 1u64..10_000,
        from_registry in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_seed, &world_name, epoch);
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let signed = sign_announcement(
            &world_key,
            &world_name,
            Visibility::Listed,
            subject,
            seq,
            Some(record.facts.digest_bytes()),
        )?;

        let source = if from_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };
        let listing = verify_listing(&signed, Some(&record), source, NOW)
            .map_err(|e| TestCaseError::fail(format!("verify_listing failed: {e}")))?;

        let packet = signed
            .to_bytes()
            .map_err(|e| TestCaseError::fail(format!("to_bytes failed: {e}")))?;
        let expected_op = ProviderIdentity::from_verifying_key(&op_key.verifying_key());

        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.operator(), Some(&expected_op));
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
    }

    #[test]
    fn unlisted_visibility_rejected_for_registry_and_allowed_for_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        world_name in "[a-z]{3,12}",
        seq in 1u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let unlisted = sign_announcement(
            &world_key,
            &world_name,
            Visibility::Unlisted,
            subject,
            seq,
            None,
        )?;

        let reg_res = verify_listing(&unlisted, None, ListingSource::Registry, NOW);
        prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
        prop_assert_eq!(
            ListingRefusal::UnlistedInRegistry.code(),
            "listing.unlisted_in_registry"
        );

        let direct = verify_listing(&unlisted, None, ListingSource::Direct, NOW)
            .map_err(|e| TestCaseError::fail(format!("direct verify_listing failed: {e}")))?;
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn missing_mismatched_and_forged_facts_refuse_entire_listing(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..10_000,
        flip_idx in 0usize..64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let record = make_facts(&op_seed, "harbor", epoch);
        let other_record = make_facts(&op_seed, "harbor", epoch.saturating_add(1));

        let bound = sign_announcement(
            &world_key,
            "harbor",
            Visibility::Listed,
            subject.clone(),
            1,
            Some(record.facts.digest_bytes()),
        )?;
        let unbound = sign_announcement(
            &world_key,
            "harbor",
            Visibility::Listed,
            subject,
            2,
            None,
        )?;

        // Bound hash with no supplied record -> FactsMissing.
        let missing = verify_listing(&bound, None, ListingSource::Registry, NOW);
        prop_assert_eq!(missing, Err(ListingRefusal::FactsMissing));
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        // Unbound announcement with supplied record -> FactsMismatch.
        let unexpected = verify_listing(&unbound, Some(&record), ListingSource::Registry, NOW);
        prop_assert_eq!(unexpected, Err(ListingRefusal::FactsMismatch));
        prop_assert_eq!(ListingRefusal::FactsMismatch.code(), "listing.facts_mismatch");

        // Bound hash with different record -> FactsMismatch.
        let wrong = verify_listing(&bound, Some(&other_record), ListingSource::Registry, NOW);
        prop_assert_eq!(wrong, Err(ListingRefusal::FactsMismatch));

        // Bound hash with forged operator signature -> FactsSignature.
        let mut forged = record;
        forged.signature[flip_idx] ^= 0x01;
        let bad_sig = verify_listing(&bound, Some(&forged), ListingSource::Registry, NOW);
        prop_assert_eq!(bad_sig, Err(ListingRefusal::FactsSignature));
        prop_assert_eq!(
            ListingRefusal::FactsSignature.code(),
            "listing.facts_signature"
        );
    }

    #[test]
    fn app_listing_preserves_content_hash_and_forbids_world_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        seq in 1u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let app_subject = Subject::Program { content_hash };
        let clean_app = sign_announcement(
            &world_key,
            "appworld",
            Visibility::Listed,
            app_subject.clone(),
            seq,
            None,
        )?;

        let listing = verify_listing(&clean_app, None, ListingSource::Registry, NOW)
            .map_err(|e| TestCaseError::fail(format!("app verify_listing failed: {e}")))?;
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let record = make_facts(&op_seed, "appworld", 1);
        let bound_app = sign_announcement(
            &world_key,
            "appworld",
            Visibility::Listed,
            app_subject,
            seq.saturating_add(1),
            Some(record.facts.digest_bytes()),
        )?;
        prop_assert_eq!(
            verify_listing(&bound_app, Some(&record), ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
        prop_assert_eq!(
            verify_listing(&bound_app, None, ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
        prop_assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");
    }

    #[test]
    fn expired_and_tampered_announcements_fail_with_announcement_refusal(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        extra_secs in 1u64..100_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let signed = sign_announcement(
            &world_key,
            "harbor",
            Visibility::Listed,
            subject,
            1,
            None,
        )?;

        let expired_now = signed.announcement.expires_at.saturating_add(extra_secs);
        let exp_res = verify_listing(&signed, None, ListingSource::Registry, expired_now);
        let exp_debug = format!("{exp_res:?}");
        let Err(refusal @ ListingRefusal::Announcement(_)) = exp_res else {
            return Err(TestCaseError::fail(format!(
                "expected ListingRefusal::Announcement for expired listing, got {exp_debug}"
            )));
        };
        prop_assert_eq!(refusal.code(), "listing.announcement");
        prop_assert!(!refusal.to_string().is_empty());

        let mut tampered = signed;
        tampered.announcement.seq = tampered.announcement.seq.saturating_add(1);
        let tam_res = verify_listing(&tampered, None, ListingSource::Direct, NOW);
        prop_assert!(matches!(tam_res, Err(ListingRefusal::Announcement(_))));
    }

    #[test]
    fn distinct_sequences_yield_distinct_content_addresses(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq_a in 1u64..50_000,
        seq_b in 50_001u64..100_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };
        let a = sign_announcement(&world_key, "harbor", Visibility::Listed, subject.clone(), seq_a, None)?;
        let b = sign_announcement(&world_key, "harbor", Visibility::Listed, subject, seq_b, None)?;

        let la = verify_listing(&a, None, ListingSource::Registry, NOW)
            .map_err(|e| TestCaseError::fail(format!("listing A failed: {e}")))?;
        let lb = verify_listing(&b, None, ListingSource::Registry, NOW)
            .map_err(|e| TestCaseError::fail(format!("listing B failed: {e}")))?;

        prop_assert_ne!(la.content_address, lb.content_address);
    }
}
