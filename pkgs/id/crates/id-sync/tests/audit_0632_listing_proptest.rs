//! Property-based tests for `id_sync::listing` verification invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn build_facts(op_seed: [u8; 32], epoch: u64, issued_at: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&op_seed);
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
        &operator,
    )
}

fn sign_announcement(
    world_seed: [u8; 32],
    subject: Subject,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err:#}")))
}

fn arb_source() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn listed_world_with_bound_facts_verifies_and_commits_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..=1_000_000,
        source in arb_source(),
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let now = issued_at.saturating_add(lifetime / 2);
        let record = build_facts(op_seed, epoch, issued_at);
        let digest = record.facts.digest_bytes();

        let signed = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            Some(digest),
        )?;

        let Ok(listing) = verify_listing(&signed, Some(&record), source, now) else {
            return Err(TestCaseError::fail("expected valid listed world with bound facts"));
        };
        let Ok(packet) = signed.to_bytes() else {
            return Err(TestCaseError::fail("signed announcement must serialize"));
        };
        let expected_addr = *blake3::hash(&packet).as_bytes();
        let expected_world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        prop_assert_eq!(listing.world_id(), expected_world_id);
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        prop_assert_eq!(listing.content_address, expected_addr);
    }

    #[test]
    fn unlisted_world_refused_in_registry_and_allowed_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..=1_000_000,
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let now = issued_at;
        let signed = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Unlisted,
            issued_at,
            expires_at,
            seq,
            None,
        )?;

        let registry_res = verify_listing(&signed, None, ListingSource::Registry, now);
        prop_assert_eq!(registry_res, Err(ListingRefusal::UnlistedInRegistry));
        prop_assert_eq!(
            ListingRefusal::UnlistedInRegistry.code(),
            "listing.unlisted_in_registry"
        );

        let Ok(direct_listing) = verify_listing(&signed, None, ListingSource::Direct, now) else {
            return Err(TestCaseError::fail("expected direct unlisted world to verify"));
        };
        prop_assert_eq!(&direct_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct_listing.operator(), None);
        prop_assert_eq!(&direct_listing.subject, &ListingSubject::World { node_id });
    }

    #[test]
    fn bound_facts_missing_or_mismatched_refused_without_fallback(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        source in arb_source(),
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let now = issued_at;
        let record = build_facts(op_seed, epoch, issued_at);
        let digest = record.facts.digest_bytes();
        let mut wrong_digest = digest;
        wrong_digest[0] ^= 0xFF;

        let bound_signed = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            1,
            Some(digest),
        )?;
        let missing = verify_listing(&bound_signed, None, source, now);
        prop_assert_eq!(missing, Err(ListingRefusal::FactsMissing));
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        let wrong_bound = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            2,
            Some(wrong_digest),
        )?;
        let mismatch_hash = verify_listing(&wrong_bound, Some(&record), source, now);
        prop_assert_eq!(mismatch_hash, Err(ListingRefusal::FactsMismatch));
        prop_assert_eq!(ListingRefusal::FactsMismatch.code(), "listing.facts_mismatch");

        let unbound = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            3,
            None,
        )?;
        let extra_facts = verify_listing(&unbound, Some(&record), source, now);
        prop_assert_eq!(extra_facts, Err(ListingRefusal::FactsMismatch));
    }

    #[test]
    fn facts_signed_by_other_operator_key_refused(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        other_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        source in arb_source(),
    ) {
        prop_assume!(op_seed != other_op_seed);
        let expires_at = issued_at.saturating_add(3_600);
        let mut record = build_facts(op_seed, epoch, issued_at);
        let other_key = SigningKey::from_bytes(&other_op_seed);
        record.signature = SignedWorldFacts::sign(record.facts.clone(), &other_key).signature;

        let signed = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            1,
            Some(record.facts.digest_bytes()),
        )?;

        let res = verify_listing(&signed, Some(&record), source, issued_at);
        prop_assert_eq!(res, Err(ListingRefusal::FactsSignature));
        prop_assert_eq!(
            ListingRefusal::FactsSignature.code(),
            "listing.facts_signature"
        );
    }

    #[test]
    fn app_listing_forbids_facts_hash_and_maps_program_subject(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        source in arb_source(),
    ) {
        let expires_at = issued_at.saturating_add(3_600);
        let valid_app = sign_announcement(
            world_seed,
            Subject::Program { content_hash },
            Visibility::Listed,
            issued_at,
            expires_at,
            1,
            None,
        )?;
        let Ok(listing) = verify_listing(&valid_app, None, source, issued_at) else {
            return Err(TestCaseError::fail("expected valid app listing without facts"));
        };
        prop_assert_eq!(&listing.subject, &ListingSubject::App { content_hash });
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);

        let invalid_app = sign_announcement(
            world_seed,
            Subject::Program { content_hash },
            Visibility::Listed,
            issued_at,
            expires_at,
            2,
            Some(facts_hash),
        )?;
        let refusal = verify_listing(&invalid_app, None, source, issued_at);
        prop_assert_eq!(refusal, Err(ListingRefusal::FactsOnApp));
        prop_assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");
    }

    #[test]
    fn expired_announcement_is_refused_at_or_after_expiry(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        extra in 0u64..=10_000,
        source in arb_source(),
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let now = expires_at.saturating_add(extra);
        let signed = sign_announcement(
            world_seed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            expires_at,
            1,
            None,
        )?;

        let res = verify_listing(&signed, None, source, now);
        match res {
            Err(ref refusal @ ListingRefusal::Announcement(_)) => {
                prop_assert_eq!(refusal.code(), "listing.announcement");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected ListingRefusal::Announcement, got {other:?}"
                )));
            }
        }
    }
}
