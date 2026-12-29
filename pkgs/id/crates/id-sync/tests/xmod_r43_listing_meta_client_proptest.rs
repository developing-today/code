//! Cross-module property-based tests for `listing` and `meta_client`
//! (Run 43, `20261224-010829`, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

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
use id_sync::meta_client::{
    MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, capped_response_error, expect_ok,
};
use id_sync::protocol::MetaResponse;
use iroh::endpoint::ReadToEndError;
use proptest::prelude::*;

fn make_facts(operator_seed: [u8; 32], world_name: &str, epoch: u64, now: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-r43".to_owned(),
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
    world_seed: [u8; 32],
    name: String,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description: "property test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["r43".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, body).unwrap()
}

proptest! {
    #[test]
    fn listing_verified_world_with_bound_facts_binds_content_address_and_operator(
        world_seed in prop::array::uniform32(any::<u8>()),
        op_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        name in "[a-z][a-z0-9-]{2,15}",
        epoch in 1_u64..1_000,
        now in 1_000_000_u64..2_000_000_000,
        ttl in 60_u64..86_400,
        direct in any::<bool>(),
    ) {
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = make_facts(op_seed, &name, epoch, now);
        let announcement = make_announcement(
            world_seed,
            name,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(record.facts.digest_bytes()),
            now - 30,
            now + ttl,
        );
        let source = if direct {
            ListingSource::Direct
        } else {
            ListingSource::Registry
        };

        let listing = verify_listing(&announcement, Some(&record), source, now).unwrap();
        let expected_packet = announcement.to_bytes().unwrap();
        let expected_addr = *blake3::hash(&expected_packet).as_bytes();

        prop_assert_eq!(listing.content_address, expected_addr);
        prop_assert_eq!(listing.world_id(), announcement.announcement.world_id);
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.facts.clone(), ListingFacts::Verified(record.clone()));
        prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
    }

    #[test]
    fn listing_unlisted_world_refused_in_registry_but_allowed_direct(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        name in "[a-z][a-z0-9-]{2,15}",
        now in 1_000_000_u64..2_000_000_000,
    ) {
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let announcement = make_announcement(
            world_seed,
            name,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            now - 30,
            now + 3_600,
        );

        let reg_err = verify_listing(&announcement, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(reg_err.clone(), ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");

        let direct_ok = verify_listing(&announcement, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(direct_ok.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(direct_ok.operator(), None);
    }

    #[test]
    fn listing_facts_binding_and_app_rules_fail_closed(
        world_seed in prop::array::uniform32(any::<u8>()),
        op_seed in prop::array::uniform32(any::<u8>()),
        wrong_op_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        app_hash in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..2_000_000_000,
    ) {
        prop_assume!(op_seed != wrong_op_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let record = make_facts(op_seed, "world-a", 1, now);
        let digest = record.facts.digest_bytes();

        // Bound hash with missing facts -> FactsMissing.
        let bound_ann = make_announcement(
            world_seed,
            "world-a".to_owned(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(digest),
            now - 30,
            now + 3_600,
        );
        let missing = verify_listing(&bound_ann, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(missing.clone(), ListingRefusal::FactsMissing);
        prop_assert_eq!(missing.code(), "listing.facts_missing");

        // Unbound announcement with unsolicited facts -> FactsMismatch.
        let unbound_ann = make_announcement(
            world_seed,
            "world-a".to_owned(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            now - 30,
            now + 3_600,
        );
        let mismatch = verify_listing(&unbound_ann, Some(&record), ListingSource::Registry, now)
            .unwrap_err();
        prop_assert_eq!(mismatch.clone(), ListingRefusal::FactsMismatch);
        prop_assert_eq!(mismatch.code(), "listing.facts_mismatch");

        // Wrong operator signature on matching digest -> FactsSignature.
        let mut bad_sig = record.clone();
        bad_sig.signature = SignedWorldFacts::sign(
            bad_sig.facts.clone(),
            &SigningKey::from_bytes(&wrong_op_seed),
        )
        .signature;
        let sig_err = verify_listing(&bound_ann, Some(&bad_sig), ListingSource::Registry, now)
            .unwrap_err();
        prop_assert_eq!(sig_err.clone(), ListingRefusal::FactsSignature);
        prop_assert_eq!(sig_err.code(), "listing.facts_signature");

        // App binding facts -> FactsOnApp; app without facts -> Ok(Unbound).
        let app_with_facts = make_announcement(
            world_seed,
            "app-a".to_owned(),
            Visibility::Listed,
            Subject::Program {
                content_hash: app_hash,
            },
            Some(digest),
            now - 30,
            now + 3_600,
        );
        let app_err =
            verify_listing(&app_with_facts, Some(&record), ListingSource::Registry, now)
                .unwrap_err();
        prop_assert_eq!(app_err.clone(), ListingRefusal::FactsOnApp);
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");

        let app_unbound = make_announcement(
            world_seed,
            "app-a".to_owned(),
            Visibility::Listed,
            Subject::Program {
                content_hash: app_hash,
            },
            None,
            now - 30,
            now + 3_600,
        );
        let app_ok = verify_listing(&app_unbound, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(app_ok.subject, ListingSubject::App { content_hash: app_hash });
        prop_assert_eq!(app_ok.facts.clone(), ListingFacts::Unbound);
        prop_assert_eq!(app_ok.operator(), None);
    }

    #[test]
    fn listing_expired_or_tampered_announcement_fails_closed(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_seed in prop::array::uniform32(any::<u8>()),
        now in 1_000_000_u64..2_000_000_000,
        extra_secs in 0_u64..10_000,
    ) {
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let mut ann = make_announcement(
            world_seed,
            "world-exp".to_owned(),
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            now - 100,
            now + 100,
        );
        let expired_err =
            verify_listing(&ann, None, ListingSource::Direct, now + 100 + extra_secs).unwrap_err();
        prop_assert!(matches!(expired_err, ListingRefusal::Announcement(_)));
        prop_assert_eq!(expired_err.code(), "listing.announcement");

        ann.announcement.name = "tampered".to_owned();
        let tampered_err = verify_listing(&ann, None, ListingSource::Direct, now).unwrap_err();
        prop_assert!(matches!(tampered_err, ListingRefusal::Announcement(_)));
        prop_assert_eq!(tampered_err.code(), "listing.announcement");
    }

    #[test]
    fn meta_client_expect_ok_and_capped_response_error_invariants(
        msg in "[a-zA-Z0-9 _:-]{1,64}",
        flag in any::<bool>(),
    ) {
        let err = expect_ok(MetaResponse::Error {
            message: msg.clone(),
        })
        .unwrap_err();
        prop_assert!(err.to_string().contains(&msg));

        let ok_put = expect_ok(MetaResponse::Put { success: flag }).unwrap();
        prop_assert!(matches!(ok_put, MetaResponse::Put { success } if success == flag), "expected Put");

        let ok_del = expect_ok(MetaResponse::Delete { success: flag }).unwrap();
        prop_assert!(matches!(ok_del, MetaResponse::Delete { success } if success == flag), "expected Delete");

        let ok_list = expect_ok(MetaResponse::List { items: Vec::new() }).unwrap();
        prop_assert!(matches!(ok_list, MetaResponse::List { items } if items.is_empty()), "expected List");

        let too_long = capped_response_error(ReadToEndError::TooLong);
        let rendered = too_long.to_string();
        prop_assert!(rendered.contains("response too large"));
        prop_assert!(rendered.contains(&MAX_RESPONSE_BYTES.to_string()));
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));
    }
}
