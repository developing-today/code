//! Property-based tests for `id_sync::listing` (`verify_listing`, visibility
//! source rules, `SignedWorldFacts` digest/signature binding, app subject
//! constraints, and content-address determinism).
//!
//! Producer batch: Run 154 (`id-sync-audit-143453-listing-v1`,
//! seed `32bba820bc6be4a6`).
//! Refs #18855.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_facts(operator_key: &SigningKey, world_name: &str, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator_key.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        operator_key,
    )
}

fn make_signed_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["test".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_key, ann).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn listed_world_with_bound_facts_verifies_and_commits_content_address(
        world_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        name in "[a-z][a-z0-9-]{1,18}",
        epoch in 1u64..=1_000u64,
        seq in 1u64..=10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();

        let record = make_facts(&op_key, &name, epoch);
        let ann = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(record.facts.digest_bytes()),
            seq,
        );

        let expected_addr = *blake3::hash(&ann.to_bytes().unwrap()).as_bytes();
        let expected_op = ProviderIdentity::from_verifying_key(&op_key.verifying_key());

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = verify_listing(&ann, Some(&record), source, NOW).unwrap();
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
            prop_assert_eq!(listing.operator(), Some(&expected_op));
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(listing.facts, ListingFacts::Verified(record.clone()));
        }
    }

    #[test]
    fn unlisted_world_is_refused_in_registry_and_accepted_direct(
        world_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        name in "[a-z][a-z0-9]{2,14}",
        seq in 1u64..=1_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let ann = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            seq,
        );

        let err = verify_listing(&ann, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
        prop_assert_eq!(err, ListingRefusal::UnlistedInRegistry);

        let direct = verify_listing(&ann, None, ListingSource::Direct, NOW).unwrap();
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn facts_binding_missing_mismatch_and_bad_signature_are_refused(
        world_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        wrong_op_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        name in "[a-z][a-z0-9]{2,12}",
        epoch in 1u64..=500u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let subject = Subject::Endpoint {
            node_id,
            relay: None,
        };

        let record = make_facts(&op_key, &name, epoch);
        let other_record = make_facts(&op_key, &name, epoch + 1);

        // Bound facts_hash with None supplied -> FactsMissing.
        let bound_ann = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject.clone(),
            Some(record.facts.digest_bytes()),
            1,
        );
        let missing = verify_listing(&bound_ann, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(missing.code(), "listing.facts_missing");
        prop_assert_eq!(missing, ListingRefusal::FactsMissing);

        // Bound facts_hash with different record -> FactsMismatch.
        let mismatch =
            verify_listing(&bound_ann, Some(&other_record), ListingSource::Registry, NOW)
                .unwrap_err();
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");
        prop_assert_eq!(mismatch, ListingRefusal::FactsMismatch);

        // Unbound announcement with supplied record -> FactsMismatch.
        let unbound_ann = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            subject,
            None,
            2,
        );
        let extra =
            verify_listing(&unbound_ann, Some(&record), ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(extra, ListingRefusal::FactsMismatch);

        // Bound facts_hash with signature from a different operator key -> FactsSignature.
        if op_seed != wrong_op_seed {
            let wrong_key = SigningKey::from_bytes(&wrong_op_seed);
            let mut forged = record.clone();
            forged.signature = SignedWorldFacts::sign(record.facts.clone(), &wrong_key).signature;
            let bad_sig =
                verify_listing(&bound_ann, Some(&forged), ListingSource::Registry, NOW)
                    .unwrap_err();
            prop_assert_eq!(bad_sig.code(), "listing.facts_signature");
            prop_assert_eq!(bad_sig, ListingRefusal::FactsSignature);
        }
    }

    #[test]
    fn app_listing_preserves_content_hash_and_forbids_world_facts(
        world_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        content_hash in arb_bytes32(),
        name in "[a-z][a-z0-9]{2,12}",
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let app_subject = Subject::Program { content_hash };

        let unbound_app = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            app_subject.clone(),
            None,
            1,
        );
        let listing = verify_listing(&unbound_app, None, ListingSource::Registry, NOW).unwrap();
        prop_assert_eq!(&listing.subject, &ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        // Binding any facts_hash on an app listing always fails with FactsOnApp.
        let record = make_facts(&op_key, &name, 1);
        let bound_app = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            app_subject,
            Some(record.facts.digest_bytes()),
            2,
        );
        let err_with_record =
            verify_listing(&bound_app, Some(&record), ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(err_with_record.code(), "listing.facts_on_app");
        prop_assert_eq!(err_with_record, ListingRefusal::FactsOnApp);

        let err_without_record =
            verify_listing(&bound_app, None, ListingSource::Direct, NOW).unwrap_err();
        prop_assert_eq!(err_without_record, ListingRefusal::FactsOnApp);
    }

    #[test]
    fn tampered_or_expired_announcement_is_refused(
        world_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        name in "[a-z]{3,12}",
        past_expiry_delta in 1u64..=10_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let ann = make_signed_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            1,
        );

        // Tampered announcement name fails verification.
        let mut tampered = ann.clone();
        tampered.announcement.name.push('x');
        let err_tampered =
            verify_listing(&tampered, None, ListingSource::Registry, NOW).unwrap_err();
        prop_assert_eq!(err_tampered.code(), "listing.announcement");
        prop_assert!(matches!(err_tampered, ListingRefusal::Announcement(_)));

        // Expired announcement fails verification.
        let after_expiry = ann.announcement.expires_at.saturating_add(past_expiry_delta);
        let err_expired =
            verify_listing(&ann, None, ListingSource::Direct, after_expiry).unwrap_err();
        prop_assert_eq!(err_expired.code(), "listing.announcement");
        prop_assert!(matches!(err_expired, ListingRefusal::Announcement(_)));
    }
}
