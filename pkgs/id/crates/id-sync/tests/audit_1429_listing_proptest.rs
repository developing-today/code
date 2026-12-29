//! Property-based tests for `id_sync::listing` verification and refusal invariants.
//!
//! Covers `verify_listing`, `Listing::{world_id, operator}`, `ListingSource`,
//! `ListingSubject`, `ListingFacts`, and every `ListingRefusal` variant and
//! machine code (`Refs #4406`, `Refs #25105`).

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

fn make_signed_facts(
    operator_bytes: [u8; 32],
    world: &str,
    epoch: u64,
    now: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_bytes);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: now,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    now: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "audit listing test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: now.saturating_sub(60),
        expires_at: now.saturating_add(3_600),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body)
        .map_err(|err| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {err}")))
}

proptest! {
    #[test]
    fn proptest_world_listing_with_bound_facts_and_refusals(
        world_key_bytes in any::<[u8; 32]>(),
        operator_key_bytes in any::<[u8; 32]>(),
        node_key_bytes in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        seq in 1u64..10_000u64,
        epoch in 1u64..1_000u64,
        now in 1_000u64..1_900_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_key_bytes);
        let node_id = SigningKey::from_bytes(&node_key_bytes).verifying_key().to_bytes();
        let facts = make_signed_facts(operator_key_bytes, &name, epoch, now);
        let bound_hash = facts.facts.digest_bytes();

        let signed = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(bound_hash),
            now,
            seq,
        )?;

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&signed, Some(&facts), source, now)
                .map_err(|err| TestCaseError::fail(format!("verify_listing failed: {err}")))?;
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.facts.clone(), ListingFacts::Verified(facts.clone()));
            prop_assert_eq!(listing.operator(), Some(&facts.facts.operator));
            let packet = signed
                .to_bytes()
                .map_err(|err| TestCaseError::fail(format!("to_bytes failed: {err}")))?;
            prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
        }

        // Missing bound facts refused.
        let missing = verify_listing(&signed, None, ListingSource::Direct, now);
        prop_assert_eq!(missing.clone(), Err(ListingRefusal::FactsMissing));
        if let Err(err) = missing {
            prop_assert_eq!(err.code(), "listing.facts_missing");
        }

        // Mismatched facts digest refused.
        let other_facts = make_signed_facts(operator_key_bytes, &name, epoch + 1, now);
        let mismatch = verify_listing(&signed, Some(&other_facts), ListingSource::Direct, now);
        prop_assert_eq!(mismatch.clone(), Err(ListingRefusal::FactsMismatch));
        if let Err(err) = mismatch {
            prop_assert_eq!(err.code(), "listing.facts_mismatch");
        }

        // Forged operator signature refused.
        let mut forged = facts;
        forged.signature[0] ^= 0x01;
        let bad_sig = verify_listing(&signed, Some(&forged), ListingSource::Direct, now);
        prop_assert_eq!(bad_sig.clone(), Err(ListingRefusal::FactsSignature));
        if let Err(err) = bad_sig {
            prop_assert_eq!(err.code(), "listing.facts_signature");
        }

        // Expired announcement refused.
        let expired = verify_listing(&signed, None, ListingSource::Direct, now.saturating_add(3_600));
        prop_assert!(matches!(expired, Err(ListingRefusal::Announcement(_))));
        if let Err(err) = expired {
            prop_assert_eq!(err.code(), "listing.announcement");
        }
    }

    #[test]
    fn proptest_unlisted_world_direct_only_and_unbound_facts(
        world_key_bytes in any::<[u8; 32]>(),
        operator_key_bytes in any::<[u8; 32]>(),
        node_key_bytes in any::<[u8; 32]>(),
        now in 1_000u64..1_900_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_key_bytes);
        let node_id = SigningKey::from_bytes(&node_key_bytes).verifying_key().to_bytes();
        let signed = make_announcement(
            &world_key,
            "quiet-world",
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            now,
            1,
        )?;

        let direct = verify_listing(&signed, None, ListingSource::Direct, now)
            .map_err(|err| TestCaseError::fail(format!("direct unlisted failed: {err}")))?;
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);

        let reg = verify_listing(&signed, None, ListingSource::Registry, now);
        prop_assert_eq!(reg.clone(), Err(ListingRefusal::UnlistedInRegistry));
        if let Err(err) = reg {
            prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
        }

        let unsolicited = make_signed_facts(operator_key_bytes, "quiet-world", 1, now);
        prop_assert_eq!(
            verify_listing(&signed, Some(&unsolicited), ListingSource::Direct, now),
            Err(ListingRefusal::FactsMismatch)
        );
    }

    #[test]
    fn proptest_app_listing_rejects_facts_hash(
        world_key_bytes in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        now in 1_000u64..1_900_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_key_bytes);

        let clean_app = make_announcement(
            &world_key,
            "sample-app",
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            now,
            1,
        )?;
        let listing = verify_listing(&clean_app, None, ListingSource::Registry, now)
            .map_err(|err| TestCaseError::fail(format!("clean app listing failed: {err}")))?;
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(listing.facts, ListingFacts::Unbound);

        let bad_app = make_announcement(
            &world_key,
            "sample-app",
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(facts_hash),
            now,
            2,
        )?;
        let err = verify_listing(&bad_app, None, ListingSource::Direct, now);
        prop_assert_eq!(err.clone(), Err(ListingRefusal::FactsOnApp));
        if let Err(refusal) = err {
            prop_assert_eq!(refusal.code(), "listing.facts_on_app");
        }
    }
}
