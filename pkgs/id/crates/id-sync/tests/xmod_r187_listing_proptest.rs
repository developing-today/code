//! Property-based tests for `id_sync::listing` verification invariants (Refs #18855, #6287).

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

fn make_facts(operator: &SigningKey, epoch: u64, now: u64) -> SignedWorldFacts {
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
            issued_at: now,
            expires_at: None,
        },
        operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    now: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at: now.saturating_sub(60),
        expires_at: now.saturating_add(3_600),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body)
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err:#}")))
}

proptest! {
    #[test]
    fn listed_world_with_bound_facts_verifies_and_commits_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        seq in 1u64..=10_000,
        now in 1_000u64..=2_000_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, epoch, now);
        let announcement = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            now,
            seq,
        )?;
        let expected_packet = announcement
            .to_bytes()
            .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err:#}")))?;
        let expected_address = *blake3::hash(&expected_packet).as_bytes();
        let expected_op = ProviderIdentity::from_verifying_key(&op_key.verifying_key());

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&announcement, Some(&record), source, now)
                .map_err(|err| TestCaseError::fail(format!("verify_listing failed: {err}")))?;
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
            prop_assert_eq!(listing.operator(), Some(&expected_op));
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.facts, ListingFacts::Verified(record.clone()));
            prop_assert_eq!(listing.content_address, expected_address);
        }
    }

    #[test]
    fn unlisted_world_refused_in_registry_but_accepted_directly(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        now in 1_000u64..=2_000_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let announcement = make_announcement(
            &world_key,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            now,
            seq,
        )?;

        let reg_res = verify_listing(&announcement, None, ListingSource::Registry, now);
        prop_assert_eq!(&reg_res, &Err(ListingRefusal::UnlistedInRegistry));
        if let Err(refusal) = reg_res {
            prop_assert_eq!(refusal.code(), "listing.unlisted_in_registry");
        }

        let direct = verify_listing(&announcement, None, ListingSource::Direct, now)
            .map_err(|err| TestCaseError::fail(format!("direct verify failed: {err}")))?;
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
        prop_assert_eq!(&direct.subject, &ListingSubject::World { node_id });
    }

    #[test]
    fn facts_binding_mismatches_missing_and_wrong_signer_always_refuse(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        epoch in 1u64..=5_000,
        now in 1_000u64..=2_000_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let mut wrong_op_seed = op_seed;
        wrong_op_seed[0] ^= 0xff;
        let wrong_op_key = SigningKey::from_bytes(&wrong_op_seed);

        let record = make_facts(&op_key, epoch, now);
        let other_record = make_facts(&op_key, epoch.saturating_add(1), now);
        let mut bad_sig_record = record.clone();
        bad_sig_record.signature =
            SignedWorldFacts::sign(record.facts.clone(), &wrong_op_key).signature;

        let bound_world = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            now,
            1,
        )?;
        let unbound_world = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            now,
            2,
        )?;
        let app_with_facts = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(record.facts.digest_bytes()),
            now,
            3,
        )?;

        let missing = verify_listing(&bound_world, None, ListingSource::Registry, now);
        prop_assert_eq!(missing, Err(ListingRefusal::FactsMissing));
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        let unexpected = verify_listing(&unbound_world, Some(&record), ListingSource::Registry, now);
        prop_assert_eq!(unexpected, Err(ListingRefusal::FactsMismatch));
        prop_assert_eq!(ListingRefusal::FactsMismatch.code(), "listing.facts_mismatch");

        let wrong_digest =
            verify_listing(&bound_world, Some(&other_record), ListingSource::Registry, now);
        prop_assert_eq!(wrong_digest, Err(ListingRefusal::FactsMismatch));

        let bad_sig =
            verify_listing(&bound_world, Some(&bad_sig_record), ListingSource::Registry, now);
        prop_assert_eq!(bad_sig, Err(ListingRefusal::FactsSignature));
        prop_assert_eq!(ListingRefusal::FactsSignature.code(), "listing.facts_signature");

        let on_app = verify_listing(&app_with_facts, Some(&record), ListingSource::Registry, now);
        prop_assert_eq!(on_app, Err(ListingRefusal::FactsOnApp));
        prop_assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");
    }

    #[test]
    fn app_listing_without_facts_preserves_content_hash_and_unbound_facts(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        now in 1_000u64..=2_000_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let announcement = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            now,
            seq,
        )?;
        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&announcement, None, source, now)
                .map_err(|err| TestCaseError::fail(format!("app verify failed: {err}")))?;
            prop_assert_eq!(&listing.subject, &ListingSubject::App { content_hash });
            prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
            prop_assert_eq!(listing.operator(), None);
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        }
    }
}
