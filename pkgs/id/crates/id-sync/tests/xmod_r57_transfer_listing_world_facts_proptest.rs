//! Cross-module property-based tests for `id-sync` `transfer`, `listing`,
//! and `world_facts_pkarr` (Run 57, `Refs #4406`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::transfer::{TransferOutcome, TransferReceipt};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use iroh_base::SecretKey;
use iroh_blobs::Hash;
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_facts(operator_seed: [u8; 32], world: String, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let body = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, body).unwrap()
}

proptest! {
    #[test]
    fn transfer_receipt_outcome_predicates_are_consistent(
        hash_bytes in any::<[u8; 32]>(),
        dest_seed in any::<[u8; 32]>(),
        source_name in "[a-z0-9._-]{1,24}",
        dest_name in "[a-z0-9._-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let dest = SecretKey::from_bytes(&dest_seed).public();
        let receipt = TransferReceipt {
            hash: Hash::from_bytes(hash_bytes),
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };

        let expected = if already_present {
            TransferOutcome::AlreadyPresent
        } else if replaced {
            TransferOutcome::Replaced
        } else {
            TransferOutcome::Copied
        };
        prop_assert_eq!(receipt.outcome(), expected);
        prop_assert_eq!(receipt.pushed_bytes(), !already_present);
        prop_assert_eq!(receipt.is_renamed(), source_name != dest_name);

        let label = expected.as_str();
        prop_assert!(matches!(label, "copied" | "already_present" | "replaced"));
    }

    #[test]
    fn listing_verification_visibility_and_facts_binding_invariants(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        seq in 1_u64..10_000,
        epoch in 1_u64..10_000,
        listed in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let visibility = if listed { Visibility::Listed } else { Visibility::Unlisted };
        let record = make_facts(operator_seed, "harbor".to_owned(), epoch);
        let digest = record.facts.digest_bytes();

        let world_ann = make_announcement(
            &world_key,
            Subject::Endpoint { node_id, relay: None },
            visibility,
            seq,
            Some(digest),
        );

        // Direct lookup always accepts Listed or Unlisted with matching facts.
        let direct = verify_listing(&world_ann, Some(&record), ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(direct.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(direct.subject, ListingSubject::World { node_id });
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Verified(record.clone()));
        prop_assert_eq!(direct.operator(), Some(&record.facts.operator));
        let packet = world_ann.to_bytes().unwrap();
        prop_assert_eq!(direct.content_address, *blake3::hash(&packet).as_bytes());

        // Registry refuses Unlisted worlds.
        let reg_res = verify_listing(&world_ann, Some(&record), ListingSource::Registry, NOW);
        if listed {
            prop_assert!(reg_res.is_ok());
        } else {
            prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
            prop_assert_eq!(ListingRefusal::UnlistedInRegistry.code(), "listing.unlisted_in_registry");
        }

        // Missing bound facts is refused.
        prop_assert_eq!(
            verify_listing(&world_ann, None, ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsMissing)
        );

        // App announcement binding facts is refused with FactsOnApp.
        let app_with_facts = make_announcement(
            &world_key,
            Subject::Program { content_hash },
            Visibility::Listed,
            seq,
            Some(digest),
        );
        prop_assert_eq!(
            verify_listing(&app_with_facts, Some(&record), ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn world_facts_pkarr_publish_and_resolve_roundtrip(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        other_world_seed in any::<[u8; 32]>(),
        epoch in 1_u64..10_000,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let other_pub = SigningKey::from_bytes(&other_world_seed).verifying_key().to_bytes();
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let record = make_facts(operator_seed, "harbor".to_owned(), epoch);
        let ann = Announcement {
            world_id: world_pub,
            name: "harbor".to_owned(),
            description: "pkarr facts roundtrip".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        };

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish_with_facts(&ann, &record, NOW * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) = resolve_with_facts(&world_pub, &payload, NOW + 30).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        prop_assert_eq!(resolved_facts, Some(record));

        // Wrong world key rejects the packet.
        if other_pub != world_pub {
            prop_assert!(resolve_facts(&other_pub, &payload).is_err());
        }

        // Absent facts publish resolves to Ok(None).
        let plain_item = publisher.publish(&ann, (NOW + 1) * 1_000_000).unwrap();
        let (_, no_facts) = resolve_with_facts(&world_pub, &plain_item.to_relay_payload(), NOW + 30).unwrap();
        prop_assert_eq!(no_facts, None);
    }
}
