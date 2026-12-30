//! Property-based tests for `id_sync::listing` (world & app listings).
//!
//! Covers verified world listings with bound facts, blake3 content-address
//! determinism, unlisted-in-registry refusal vs direct allowance, missing /
//! mismatched / forged facts refusal, app listing unbound vs facts-on-app
//! refusal, expiry enforcement, and refusal code/display invariants.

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

fn distinct_seed(mut seed: [u8; 32], bump: u8) -> [u8; 32] {
    seed[0] = seed[0].wrapping_add(bump);
    seed
}

fn make_facts(op_sk: &SigningKey, epoch: u64, issued_at: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: String::from("harbor"),
            operator: ProviderIdentity::from_verifying_key(&op_sk.verifying_key()),
            epoch,
            ruleset: String::from("harbor-rules"),
            exercised_capabilities: vec![String::from("chat.say")],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        op_sk,
    )
}

fn make_announcement(
    world_sk: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Option<SignedAnnouncement> {
    let ann = Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::from("quiet test world"),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("calm")],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_sk, ann).ok()
}

fn arb_source() -> impl Strategy<Value = ListingSource> {
    prop_oneof![Just(ListingSource::Registry), Just(ListingSource::Direct)]
}

proptest! {
    #[test]
    fn prop_listed_world_with_bound_facts_verifies_and_matches_blake3_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000u64,
        seq in 1u64..=100_000u64,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        frac in 0u64..=1_000u64,
        source in arb_source(),
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let expires_at = issued_at + lifetime;
        let now = issued_at + (frac % lifetime);

        let record = make_facts(&op_sk, epoch, issued_at);
        let signed = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            expires_at,
            seq,
            Some(record.facts.digest_bytes()),
        );
        prop_assert!(signed.is_some());
        if let Some(ann) = signed {
            let packet = ann.to_bytes();
            prop_assert!(packet.is_ok());
            let listing = verify_listing(&ann, Some(&record), source, now);
            prop_assert!(listing.is_ok());
            if let (Ok(bytes), Ok(l)) = (packet, listing) {
                prop_assert_eq!(l.world_id(), world_sk.verifying_key().to_bytes());
                prop_assert_eq!(
                    l.operator(),
                    Some(&ProviderIdentity::from_verifying_key(&op_sk.verifying_key()))
                );
                prop_assert_eq!(l.subject, ListingSubject::World { node_id });
                prop_assert_eq!(l.facts, ListingFacts::Verified(record));
                prop_assert_eq!(l.content_address, *blake3::hash(&bytes).as_bytes());
            }
        }
    }

    #[test]
    fn prop_unlisted_world_refused_in_registry_allowed_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let now = issued_at + 1;
        let signed = make_announcement(
            &world_sk,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + lifetime,
            1,
            None,
        );
        prop_assert!(signed.is_some());
        if let Some(ann) = signed {
            let reg_res = verify_listing(&ann, None, ListingSource::Registry, now);
            prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
            prop_assert_eq!(
                ListingRefusal::UnlistedInRegistry.code(),
                "listing.unlisted_in_registry"
            );

            let dir_res = verify_listing(&ann, None, ListingSource::Direct, now);
            prop_assert!(dir_res.is_ok());
            if let Ok(listing) = dir_res {
                prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
                prop_assert_eq!(listing.operator(), None);
            }
        }
    }

    #[test]
    fn prop_facts_binding_missing_mismatch_and_forged_signature_refused(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        epoch in 1u64..=10_000u64,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let wrong_op_sk = SigningKey::from_bytes(&distinct_seed(op_seed, 1));
        prop_assume!(op_sk.verifying_key() != wrong_op_sk.verifying_key());

        let now = issued_at + 5;
        let record = make_facts(&op_sk, epoch, issued_at);
        let other = make_facts(&op_sk, epoch + 1, issued_at);

        let bound_ann = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 3_600,
            1,
            Some(record.facts.digest_bytes()),
        );
        prop_assert!(bound_ann.is_some());
        if let Some(ann) = bound_ann {
            prop_assert_eq!(
                verify_listing(&ann, None, ListingSource::Registry, now),
                Err(ListingRefusal::FactsMissing)
            );
            prop_assert_eq!(
                verify_listing(&ann, Some(&other), ListingSource::Registry, now),
                Err(ListingRefusal::FactsMismatch)
            );

            let mut forged = record.clone();
            forged.signature = SignedWorldFacts::sign(forged.facts.clone(), &wrong_op_sk).signature;
            prop_assert_eq!(
                verify_listing(&ann, Some(&forged), ListingSource::Registry, now),
                Err(ListingRefusal::FactsSignature)
            );
        }

        let unbound_ann = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 3_600,
            2,
            None,
        );
        prop_assert!(unbound_ann.is_some());
        if let Some(ann) = unbound_ann {
            prop_assert_eq!(
                verify_listing(&ann, Some(&record), ListingSource::Registry, now),
                Err(ListingRefusal::FactsMismatch)
            );
        }
    }

    #[test]
    fn prop_app_listing_allows_unbound_and_refuses_bound_facts(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        source in arb_source(),
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let now = issued_at + 10;
        let record = make_facts(&op_sk, 1, issued_at);

        let unbound_app = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Program { content_hash },
            issued_at,
            issued_at + 3_600,
            1,
            None,
        );
        prop_assert!(unbound_app.is_some());
        if let Some(ann) = unbound_app {
            let res = verify_listing(&ann, None, source, now);
            prop_assert!(res.is_ok());
            if let Ok(listing) = res {
                prop_assert_eq!(listing.subject, ListingSubject::App { content_hash });
                prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
                prop_assert_eq!(listing.operator(), None);
            }
        }

        let bound_app = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Program { content_hash },
            issued_at,
            issued_at + 3_600,
            2,
            Some(record.facts.digest_bytes()),
        );
        prop_assert!(bound_app.is_some());
        if let Some(ann) = bound_app {
            prop_assert_eq!(
                verify_listing(&ann, None, source, now),
                Err(ListingRefusal::FactsOnApp)
            );
            prop_assert_eq!(
                verify_listing(&ann, Some(&record), source, now),
                Err(ListingRefusal::FactsOnApp)
            );
        }
    }

    #[test]
    fn prop_expired_announcement_refused_at_and_after_expires_at(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 1u64..=3_600u64,
        past in 0u64..=10_000u64,
        source in arb_source(),
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let expires_at = issued_at + lifetime;
        let signed = make_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            expires_at,
            1,
            None,
        );
        prop_assert!(signed.is_some());
        if let Some(ann) = signed {
            let res = verify_listing(&ann, None, source, expires_at + past);
            prop_assert!(matches!(res, Err(ListingRefusal::Announcement(_))), "expected Err(ListingRefusal::Announcement)");
            if let Err(err) = res {
                prop_assert_eq!(err.code(), "listing.announcement");
            }
        }
    }

    #[test]
    fn prop_refusal_codes_and_display_non_empty(msg in "[a-z0-9 ]{1,32}") {
        let refusals = [
            ListingRefusal::Announcement(msg),
            ListingRefusal::UnlistedInRegistry,
            ListingRefusal::FactsMissing,
            ListingRefusal::FactsMismatch,
            ListingRefusal::FactsSignature,
            ListingRefusal::FactsOnApp,
        ];
        let mut codes = Vec::with_capacity(refusals.len());
        for refusal in &refusals {
            let code = refusal.code();
            prop_assert!(code.starts_with("listing."));
            prop_assert!(!format!("{refusal}").is_empty(), "condition must hold");
            prop_assert!(!codes.contains(&code));
            codes.push(code);
        }
    }
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn build_signed(
    key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Option<SignedAnnouncement> {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: String::from("Listing Prop"),
        description: String::from("property test listing"),
        subject,
        occupancy,
        tags: Vec::new(),
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(key, ann).ok()
}
