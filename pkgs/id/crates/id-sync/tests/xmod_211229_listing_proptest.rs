//! Property-based tests for verified world and app listings
//! (`id_sync::listing`, Refs #18855).
//!
//! Covers verified world listings with bound `SignedWorldFacts`, unbound
//! world listings, `blake3` packet content-address commitment, registry vs.
//! direct visibility enforcement, app listing fact-binding prohibitions,
//! missing/mismatched/bad-signature facts refusals, tampered/expired
//! announcement refusals, and refusal precedence and machine codes.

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

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,15}"
}

fn source_strategy() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

fn build_facts(operator: &SigningKey, world: &str, epoch: u64, now: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: format!("{world}-rules"),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: now,
            expires_at: None,
        },
        operator,
    )
}

fn build_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    now: u64,
    ttl: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at: now.saturating_sub(60),
        expires_at: now.saturating_add(ttl),
        seq,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_listed_world_with_bound_facts_verifies_and_commits_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        epoch in 1u64..10_000u64,
        seq in 1u64..100_000u64,
        now in 1_700_000_000u64..1_900_000_000u64,
        ttl in 60u64..=3_600u64,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = build_facts(&op_key, &name, epoch, now);
        let body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            ttl,
            seq,
            Some(record.facts.digest_bytes()),
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            prop_assert!(false, "valid announcement must sign");
            return Ok(());
        };
        let Ok(packet) = signed.to_bytes() else {
            prop_assert!(false, "signed announcement must serialize");
            return Ok(());
        };

        let Ok(listing) = verify_listing(&signed, Some(&record), source, now) else {
            prop_assert!(false, "valid listed world with bound facts must verify");
            return Ok(());
        };
        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_key.verifying_key()))
        );
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
    }

    #[test]
    fn prop_unbound_world_lists_without_operator_and_seq_changes_content_address(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        seq in 1u64..100_000u64,
        now in 1_700_000_000u64..1_900_000_000u64,
        ttl in 60u64..=3_600u64,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let body_a = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            ttl,
            seq,
            None,
        );
        let body_b = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            ttl,
            seq + 1,
            None,
        );
        let Ok(signed_a) = SignedAnnouncement::sign(&world_key, body_a) else {
            prop_assert!(false, "sign body_a");
            return Ok(());
        };
        let Ok(signed_b) = SignedAnnouncement::sign(&world_key, body_b) else {
            prop_assert!(false, "sign body_b");
            return Ok(());
        };

        let Ok(listing_a) = verify_listing(&signed_a, None, source, now) else {
            prop_assert!(false, "verify listing_a");
            return Ok(());
        };
        let Ok(listing_b) = verify_listing(&signed_b, None, source, now) else {
            prop_assert!(false, "verify listing_b");
            return Ok(());
        };
        prop_assert_eq!(&listing_a.facts, &ListingFacts::Unbound);
        prop_assert!(listing_a.operator().is_none());
        prop_assert_ne!(listing_a.content_address, listing_b.content_address);
    }

    #[test]
    fn prop_unlisted_world_refused_in_registry_and_accepted_direct(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        with_facts in any::<bool>(),
        now in 1_700_000_000u64..1_900_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = build_facts(&op_key, &name, 1, now);
        let (facts_hash, supplied) = if with_facts {
            (Some(record.facts.digest_bytes()), Some(&record))
        } else {
            (None, None)
        };
        let body = build_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            now,
            600,
            1,
            facts_hash,
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            prop_assert!(false, "sign unlisted");
            return Ok(());
        };

        let reg_res = verify_listing(&signed, supplied, ListingSource::Registry, now);
        prop_assert_eq!(&reg_res, &Err(ListingRefusal::UnlistedInRegistry));
        if let Err(err) = reg_res {
            prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
        }

        let direct_res = verify_listing(&signed, supplied, ListingSource::Direct, now);
        prop_assert!(direct_res.is_ok());
    }

    #[test]
    fn prop_app_listing_rejects_bound_facts_and_accepts_unbound(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in world_name_strategy(),
        now in 1_700_000_000u64..1_900_000_000u64,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = build_facts(&op_key, &name, 1, now);

        // Unbound app listing with no facts succeeds.
        let unbound_body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Program { content_hash },
            now,
            600,
            1,
            None,
        );
        let Ok(unbound_signed) = SignedAnnouncement::sign(&world_key, unbound_body) else {
            prop_assert!(false, "sign unbound app");
            return Ok(());
        };
        let Ok(listing) = verify_listing(&unbound_signed, None, source, now) else {
            prop_assert!(false, "unbound app listing must verify");
            return Ok(());
        };
        prop_assert_eq!(&listing.subject, &ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert!(listing.operator().is_none());

        // Unbound app with unsolicited facts returns FactsMismatch.
        prop_assert_eq!(
            verify_listing(&unbound_signed, Some(&record), source, now),
            Err(ListingRefusal::FactsMismatch)
        );

        // App binding a facts_hash is always refused with FactsOnApp (with or without record).
        let bound_body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Program { content_hash },
            now,
            600,
            2,
            Some(record.facts.digest_bytes()),
        );
        let Ok(bound_signed) = SignedAnnouncement::sign(&world_key, bound_body) else {
            prop_assert!(false, "sign bound app");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&bound_signed, Some(&record), source, now),
            Err(ListingRefusal::FactsOnApp)
        );
        prop_assert_eq!(
            verify_listing(&bound_signed, None, source, now),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn prop_facts_missing_and_mismatch_refusals(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        epoch in 1u64..10_000u64,
        now in 1_700_000_000u64..1_900_000_000u64,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record_a = build_facts(&op_key, &name, epoch, now);
        let record_b = build_facts(&op_key, &name, epoch + 1, now);

        let bound_body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            600,
            1,
            Some(record_a.facts.digest_bytes()),
        );
        let Ok(bound_signed) = SignedAnnouncement::sign(&world_key, bound_body) else {
            prop_assert!(false, "sign bound");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&bound_signed, None, source, now),
            Err(ListingRefusal::FactsMissing)
        );
        prop_assert_eq!(
            verify_listing(&bound_signed, Some(&record_b), source, now),
            Err(ListingRefusal::FactsMismatch)
        );

        let unbound_body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            600,
            2,
            None,
        );
        let Ok(unbound_signed) = SignedAnnouncement::sign(&world_key, unbound_body) else {
            prop_assert!(false, "sign unbound");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&unbound_signed, Some(&record_a), source, now),
            Err(ListingRefusal::FactsMismatch)
        );
    }

    #[test]
    fn prop_facts_forged_signature_is_refused(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        now in 1_700_000_000u64..1_900_000_000u64,
        source in source_strategy(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let other_op_key = SigningKey::from_bytes(&other_op_seed);
        prop_assume!(op_key.verifying_key() != other_op_key.verifying_key());

        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let mut forged = build_facts(&op_key, &name, 1, now);
        forged.signature = SignedWorldFacts::sign(forged.facts.clone(), &other_op_key).signature;

        let body = build_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            now,
            600,
            1,
            Some(forged.facts.digest_bytes()),
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            prop_assert!(false, "sign announcement");
            return Ok(());
        };

        let res = verify_listing(&signed, Some(&forged), source, now);
        prop_assert_eq!(&res, &Err(ListingRefusal::FactsSignature));
        if let Err(err) = res {
            prop_assert_eq!(err.code(), "listing.facts_signature");
        }
    }

    #[test]
    fn prop_tampered_or_expired_announcement_refused_before_visibility_and_facts(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in world_name_strategy(),
        now in 1_700_000_000u64..1_900_000_000u64,
        ttl in 60u64..=3_600u64,
        overdue in 1u64..10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let body = build_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            now,
            ttl,
            1,
            Some([0xAA; 32]),
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            prop_assert!(false, "sign announcement");
            return Ok(());
        };

        // Tampered announcement fails with Announcement even for Unlisted + Registry + missing facts.
        let mut tampered = signed.clone();
        tampered.announcement.name = format!("{name}x");
        let tamper_res = verify_listing(&tampered, None, ListingSource::Registry, now);
        prop_assert!(matches!(tamper_res, Err(ListingRefusal::Announcement(_))));
        if let Err(err) = tamper_res {
            prop_assert_eq!(err.code(), "listing.announcement");
        }

        // Expired announcement fails with Announcement before UnlistedInRegistry or FactsMissing.
        let expired_res = verify_listing(
            &signed,
            None,
            ListingSource::Registry,
            now.saturating_add(ttl).saturating_add(overdue),
        );
        prop_assert!(matches!(expired_res, Err(ListingRefusal::Announcement(_))));
    }

    #[test]
    fn prop_unlisted_registry_takes_precedence_over_facts_refusals(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        name in world_name_strategy(),
        now in 1_700_000_000u64..1_900_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let body = build_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            Subject::Program { content_hash },
            now,
            600,
            1,
            Some(facts_hash),
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, body) else {
            prop_assert!(false, "sign unlisted app");
            return Ok(());
        };

        // Registry rejects UnlistedInRegistry before checking FactsOnApp.
        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Registry, now),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        // Direct passes visibility and hits FactsOnApp.
        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Direct, now),
            Err(ListingRefusal::FactsOnApp)
        );
    }
}

#[test]
fn refusal_codes_are_unique_and_well_formed() {
    let variants = [
        ListingRefusal::Announcement("expired".to_owned()),
        ListingRefusal::UnlistedInRegistry,
        ListingRefusal::FactsMissing,
        ListingRefusal::FactsMismatch,
        ListingRefusal::FactsSignature,
        ListingRefusal::FactsOnApp,
    ];
    let mut codes = std::collections::BTreeSet::new();
    for v in &variants {
        let code = v.code();
        assert!(code.starts_with("listing."));
        assert!(codes.insert(code));
        assert!(!v.to_string().is_empty());
    }
    assert_eq!(codes.len(), variants.len());
}
