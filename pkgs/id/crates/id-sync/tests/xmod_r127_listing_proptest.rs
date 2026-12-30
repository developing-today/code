//! Property-based tests for `id_sync::listing` (Run 127 audit, Refs #18855, #4406).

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

fn make_facts(op_key: &SigningKey, epoch: u64, now: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-r127".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&op_key.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: now,
            expires_at: None,
        },
        op_key,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor-r127".to_owned(),
        description: "property-tested world listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn world_listing_verification_and_content_address_invariants(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq in any::<u64>(),
        epoch in any::<u64>(),
        bind_facts in any::<bool>(),
        listed in any::<bool>(),
        now in 1_000_000u64..2_000_000_000u64,
        ttl in 60u64..600_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, epoch, now);
        let visibility = if listed { Visibility::Listed } else { Visibility::Unlisted };
        let facts_hash = bind_facts.then(|| record.facts.digest_bytes());
        let body = make_announcement(
            &world_key,
            visibility,
            Subject::Endpoint { node_id, relay: None },
            facts_hash,
            now.saturating_sub(10),
            now.saturating_add(ttl),
            seq,
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("valid announcement must sign"));
        };
        let Ok(packet) = signed.to_bytes() else {
            return Err(TestCaseError::fail("signed announcement must serialize"));
        };
        let expected_addr = *blake3::hash(&packet).as_bytes();
        let supplied = bind_facts.then_some(&record);

        let direct = verify_listing(&signed, supplied, ListingSource::Direct, now);
        let Ok(listing) = direct else {
            return Err(TestCaseError::fail("direct world listing must verify"));
        };
        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.content_address, expected_addr);
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        if bind_facts {
            prop_assert_eq!(listing.facts.clone(), ListingFacts::Verified(record.clone()));
            let expected_op = ProviderIdentity::from_verifying_key(&op_key.verifying_key());
            prop_assert_eq!(listing.operator(), Some(&expected_op));
        } else {
            prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
            prop_assert_eq!(listing.operator(), None);
        }

        let registry = verify_listing(&signed, supplied, ListingSource::Registry, now);
        if listed {
            let Ok(reg_listing) = registry else {
                return Err(TestCaseError::fail("listed world must verify via registry"));
            };
            prop_assert_eq!(reg_listing, listing);
        } else {
            prop_assert_eq!(&registry, &Err(ListingRefusal::UnlistedInRegistry));
            if let Err(err) = registry {
                prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
            }
        }
    }

    #[test]
    fn facts_binding_refusal_invariants(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        flip_idx in 0usize..32usize,
        now in 1_000_000u64..2_000_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, epoch, now);
        let digest = record.facts.digest_bytes();

        let bound_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(digest),
            now.saturating_sub(10),
            now.saturating_add(3_600),
            1,
        );
        let Ok(bound_signed) = SignedAnnouncement::sign(&world_key, bound_body) else {
            return Err(TestCaseError::fail("bound announcement must sign"));
        };
        let missing = verify_listing(&bound_signed, None, ListingSource::Registry, now);
        prop_assert_eq!(missing.as_ref().err(), Some(&ListingRefusal::FactsMissing));
        if let Err(err) = missing {
            prop_assert_eq!(err.code(), "listing.facts_missing");
        }

        let unbound_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            now.saturating_sub(10),
            now.saturating_add(3_600),
            2,
        );
        let Ok(unbound_signed) = SignedAnnouncement::sign(&world_key, unbound_body) else {
            return Err(TestCaseError::fail("unbound announcement must sign"));
        };
        let unsolicited = verify_listing(&unbound_signed, Some(&record), ListingSource::Direct, now);
        prop_assert_eq!(unsolicited.as_ref().err(), Some(&ListingRefusal::FactsMismatch));
        if let Err(err) = unsolicited {
            prop_assert_eq!(err.code(), "listing.facts_mismatch");
        }

        let mut bad_digest = digest;
        if let Some(byte) = bad_digest.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        let wrong_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(bad_digest),
            now.saturating_sub(10),
            now.saturating_add(3_600),
            3,
        );
        let Ok(wrong_signed) = SignedAnnouncement::sign(&world_key, wrong_body) else {
            return Err(TestCaseError::fail("wrong-digest announcement must sign"));
        };
        let mismatch = verify_listing(&wrong_signed, Some(&record), ListingSource::Direct, now);
        prop_assert_eq!(mismatch, Err(ListingRefusal::FactsMismatch));
    }

    #[test]
    fn app_listing_and_expiry_refusal_invariants(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        fake_facts_hash in any::<[u8; 32]>(),
        now in 1_000_000u64..2_000_000_000u64,
        ttl in 60u64..600_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let expires_at = now.saturating_add(ttl);

        let app_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            now.saturating_sub(10),
            expires_at,
            1,
        );
        let Ok(app_signed) = SignedAnnouncement::sign(&world_key, app_body) else {
            return Err(TestCaseError::fail("app announcement must sign"));
        };
        let Ok(app_listing) = verify_listing(&app_signed, None, ListingSource::Registry, now) else {
            return Err(TestCaseError::fail("valid app listing must verify"));
        };
        prop_assert_eq!(&app_listing.subject, &ListingSubject::App { content_hash });
        prop_assert_eq!(&app_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(app_listing.operator(), None);

        let expired = verify_listing(
            &app_signed,
            None,
            ListingSource::Registry,
            expires_at.saturating_add(1),
        );
        prop_assert!(matches!(expired, Err(ListingRefusal::Announcement(_))));
        if let Err(err) = expired {
            prop_assert_eq!(err.code(), "listing.announcement");
        }

        let bad_app_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(fake_facts_hash),
            now.saturating_sub(10),
            expires_at,
            2,
        );
        let Ok(bad_app_signed) = SignedAnnouncement::sign(&world_key, bad_app_body) else {
            return Err(TestCaseError::fail("app-with-facts announcement must sign"));
        };
        let refused = verify_listing(&bad_app_signed, None, ListingSource::Direct, now);
        prop_assert_eq!(refused.as_ref().err(), Some(&ListingRefusal::FactsOnApp));
        if let Err(err) = refused {
            prop_assert_eq!(err.code(), "listing.facts_on_app");
        }
    }
}
