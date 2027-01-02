//! Property-based tests for `id_sync::listing`.
//!
//! Covers verified world and app listings, `blake3` content addressing,
//! `UnlistedInRegistry` vs `Direct` policy, the facts-binding refusal matrix
//! (`FactsMissing`, `FactsMismatch`, `FactsSignature`, `FactsOnApp`), and
//! stable machine refusal codes.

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

fn build_facts(op_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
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
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn build_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "property test listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq,
        facts_hash,
    }
}

#[test]
fn refusal_codes_are_distinct_and_prefixed() {
    let codes = [
        ListingRefusal::Announcement("bad".to_owned()).code(),
        ListingRefusal::UnlistedInRegistry.code(),
        ListingRefusal::FactsMissing.code(),
        ListingRefusal::FactsMismatch.code(),
        ListingRefusal::FactsSignature.code(),
        ListingRefusal::FactsOnApp.code(),
    ];
    for code in codes {
        assert!(code.starts_with("listing."));
    }
    let unique: std::collections::BTreeSet<&str> = codes.into_iter().collect();
    assert_eq!(unique.len(), 6);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn listed_world_with_bound_facts_verifies_and_matches_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000,
        seq in 1u64..10_000,
        from_registry in any::<bool>(),
        world_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = build_facts(op_seed, &world_name, epoch);
        let announcement = build_announcement(
            &world_key,
            &world_name,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            seq,
            Some(record.facts.digest_bytes()),
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, announcement) else {
            prop_assert!(false, "SignedAnnouncement::sign failed");
            return Ok(());
        };
        let source = if from_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };
        let Ok(listing) = verify_listing(&signed, Some(&record), source, NOW) else {
            prop_assert!(false, "verify_listing failed");
            return Ok(());
        };
        let Ok(packet) = signed.to_bytes() else {
            prop_assert!(false, "to_bytes failed");
            return Ok(());
        };

        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
    }

    #[test]
    fn unlisted_world_refused_in_registry_but_accepted_direct(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let announcement = build_announcement(
            &world_key,
            "harbor",
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            1,
            None,
        );
        let Ok(signed) = SignedAnnouncement::sign(&world_key, announcement) else {
            prop_assert!(false, "SignedAnnouncement::sign failed");
            return Ok(());
        };

        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Registry, NOW),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        let Ok(listing) = verify_listing(&signed, None, ListingSource::Direct, NOW) else {
            prop_assert!(false, "direct unlisted verify_listing failed");
            return Ok(());
        };
        prop_assert_eq!(listing.facts, ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);
    }

    #[test]
    fn facts_binding_refusal_matrix(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
    ) {
        let op_key = SigningKey::from_bytes(&op_seed);
        let other_op_key = SigningKey::from_bytes(&other_op_seed);
        prop_assume!(op_key.verifying_key().to_bytes() != other_op_key.verifying_key().to_bytes());

        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = build_facts(op_seed, "harbor", 1);
        let digest = record.facts.digest_bytes();

        // Bound facts missing -> FactsMissing
        let Ok(bound_signed) = SignedAnnouncement::sign(
            &world_key,
            build_announcement(
                &world_key,
                "harbor",
                Visibility::Listed,
                Subject::Endpoint { node_id, relay: None },
                1,
                Some(digest),
            ),
        ) else {
            prop_assert!(false, "sign bound failed");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&bound_signed, None, ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsMissing)
        );

        // Unbound announcement with supplied facts -> FactsMismatch
        let Ok(unbound_signed) = SignedAnnouncement::sign(
            &world_key,
            build_announcement(
                &world_key,
                "harbor",
                Visibility::Listed,
                Subject::Endpoint { node_id, relay: None },
                2,
                None,
            ),
        ) else {
            prop_assert!(false, "sign unbound failed");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&unbound_signed, Some(&record), ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsMismatch)
        );

        // Forged operator signature on matching digest -> FactsSignature
        let mut forged = record.clone();
        forged.signature = SignedWorldFacts::sign(record.facts.clone(), &other_op_key).signature;
        prop_assert_eq!(
            verify_listing(&bound_signed, Some(&forged), ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsSignature)
        );

        // App announcement binding world facts -> FactsOnApp
        let Ok(app_with_facts) = SignedAnnouncement::sign(
            &world_key,
            build_announcement(
                &world_key,
                "harbor-app",
                Visibility::Listed,
                Subject::Program { content_hash },
                3,
                Some(digest),
            ),
        ) else {
            prop_assert!(false, "sign app failed");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&app_with_facts, Some(&record), ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn app_listing_without_facts_verifies_with_content_hash(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let Ok(signed) = SignedAnnouncement::sign(
            &world_key,
            build_announcement(
                &world_key,
                "harbor-app",
                Visibility::Listed,
                Subject::Program { content_hash },
                1,
                None,
            ),
        ) else {
            prop_assert!(false, "sign app failed");
            return Ok(());
        };
        let Ok(listing) = verify_listing(&signed, None, ListingSource::Registry, NOW) else {
            prop_assert!(false, "verify app failed");
            return Ok(());
        };
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(listing.facts, ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);
    }
}
