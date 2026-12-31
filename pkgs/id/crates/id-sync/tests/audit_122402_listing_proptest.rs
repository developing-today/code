//! Property-based audit tests for `id_sync::listing` (Refs #18855).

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
    let operator = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "audit-world".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: BASE_NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn make_signed_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> Result<SignedAnnouncement, String> {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "audit-world".to_owned(),
        description: "audit test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: BASE_NOW.saturating_sub(60),
        expires_at: BASE_NOW.saturating_add(3_600),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, ann).map_err(|e| format!("{e:#}"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_listed_world_with_bound_facts_verifies_in_both_sources(
        world_seed in 1u8..100,
        op_seed in 101u8..200,
        node_seed in 201u8..250,
        epoch in 1u64..1_000,
        seq in 1u64..1_000,
    ) {
        let record = make_facts(op_seed, epoch);
        let node_id = SigningKey::from_bytes(&[node_seed; 32]).verifying_key().to_bytes();
        let Ok(ann) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record.facts.digest_bytes()),
            seq,
        ) else {
            return Err(TestCaseError::fail("sign announcement failed"));
        };
        let Ok(packet) = ann.to_bytes() else {
            return Err(TestCaseError::fail("to_bytes failed"));
        };
        let expected_addr = *blake3::hash(&packet).as_bytes();

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let Ok(listing) = verify_listing(&ann, Some(&record), source, BASE_NOW) else {
                return Err(TestCaseError::fail("verify_listing refused valid listed world"));
            };
            prop_assert_eq!(listing.world_id(), ann.announcement.world_id);
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(&listing.facts, &ListingFacts::Verified(record.clone()));
            prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
        }
    }

    #[test]
    fn prop_unlisted_world_refused_in_registry_and_allowed_direct(
        world_seed in 1u8..100,
        node_seed in 101u8..200,
        seq in 1u64..1_000,
    ) {
        let node_id = SigningKey::from_bytes(&[node_seed; 32]).verifying_key().to_bytes();
        let Ok(ann) = make_signed_announcement(
            world_seed,
            Visibility::Unlisted,
            Subject::Endpoint { node_id, relay: None },
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("sign announcement failed"));
        };

        let reg_res = verify_listing(&ann, None, ListingSource::Registry, BASE_NOW);
        prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));

        let Ok(direct) = verify_listing(&ann, None, ListingSource::Direct, BASE_NOW) else {
            return Err(TestCaseError::fail("direct unlisted world was refused"));
        };
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert!(direct.operator().is_none());
    }

    #[test]
    fn prop_facts_missing_and_mismatch_are_refused(
        world_seed in 1u8..100,
        op_seed in 101u8..200,
        node_seed in 201u8..250,
        epoch in 1u64..500,
    ) {
        let record_a = make_facts(op_seed, epoch);
        let record_b = make_facts(op_seed, epoch.saturating_add(1));
        let node_id = SigningKey::from_bytes(&[node_seed; 32]).verifying_key().to_bytes();

        // Bound facts_hash with None supplied -> FactsMissing.
        let Ok(bound_ann) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            Some(record_a.facts.digest_bytes()),
            1,
        ) else {
            return Err(TestCaseError::fail("bound_ann failed"));
        };
        prop_assert_eq!(
            verify_listing(&bound_ann, None, ListingSource::Direct, BASE_NOW),
            Err(ListingRefusal::FactsMissing)
        );
        // Bound facts_hash with different record -> FactsMismatch.
        prop_assert_eq!(
            verify_listing(&bound_ann, Some(&record_b), ListingSource::Direct, BASE_NOW),
            Err(ListingRefusal::FactsMismatch)
        );

        // Unbound announcement with facts supplied -> FactsMismatch.
        let Ok(unbound_ann) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            2,
        ) else {
            return Err(TestCaseError::fail("unbound_ann failed"));
        };
        prop_assert_eq!(
            verify_listing(&unbound_ann, Some(&record_a), ListingSource::Direct, BASE_NOW),
            Err(ListingRefusal::FactsMismatch)
        );
    }

    #[test]
    fn prop_app_listing_rejects_bound_facts_and_accepts_unbound(
        world_seed in 1u8..100,
        content_hash in any::<[u8; 32]>(),
        fake_facts_hash in any::<[u8; 32]>(),
        seq in 1u64..500,
    ) {
        let Ok(app_with_facts) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            Some(fake_facts_hash),
            seq,
        ) else {
            return Err(TestCaseError::fail("app_with_facts failed"));
        };
        prop_assert_eq!(
            verify_listing(&app_with_facts, None, ListingSource::Registry, BASE_NOW),
            Err(ListingRefusal::FactsOnApp)
        );

        let Ok(app_clean) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program { content_hash },
            None,
            seq,
        ) else {
            return Err(TestCaseError::fail("app_clean failed"));
        };
        let Ok(listing) = verify_listing(&app_clean, None, ListingSource::Registry, BASE_NOW) else {
            return Err(TestCaseError::fail("clean app listing refused"));
        };
        prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert!(listing.operator().is_none());
    }

    #[test]
    fn prop_expired_announcement_refused(
        world_seed in 1u8..100,
        node_seed in 101u8..200,
        extra_secs in 1u64..10_000,
    ) {
        let node_id = SigningKey::from_bytes(&[node_seed; 32]).verifying_key().to_bytes();
        let Ok(ann) = make_signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint { node_id, relay: None },
            None,
            1,
        ) else {
            return Err(TestCaseError::fail("ann failed"));
        };
        let after_expiry = ann.announcement.expires_at.saturating_add(extra_secs);
        let res = verify_listing(&ann, None, ListingSource::Direct, after_expiry);
        prop_assert!(matches!(res, Err(ListingRefusal::Announcement(_))));
    }
}

#[test]
fn boundary_listing_refusal_codes_and_display() {
    let refusals = [
        (
            ListingRefusal::Announcement("expired".to_owned()),
            "listing.announcement",
        ),
        (
            ListingRefusal::UnlistedInRegistry,
            "listing.unlisted_in_registry",
        ),
        (ListingRefusal::FactsMissing, "listing.facts_missing"),
        (ListingRefusal::FactsMismatch, "listing.facts_mismatch"),
        (ListingRefusal::FactsSignature, "listing.facts_signature"),
        (ListingRefusal::FactsOnApp, "listing.facts_on_app"),
    ];
    for (refusal, code) in refusals {
        assert_eq!(refusal.code(), code);
        assert!(!format!("{refusal}").is_empty());
    }
}
