//! Property-based integration tests for `listing`, `namespace_refresh`, and
//! `transport_negotiation` in `id-sync`.
//!
//! Covers `verify_listing` world/app/visibility/facts-binding enforcement and
//! `ListingRefusal` codes, `refresh_at` deterministic jitter bounds,
//! `Singleflight` Lead/Wait/land ordering, `offline_answer` `WithinLease` vs
//! `Stale` badging, and `PeerMemory` + `Negotiation` fallback, backoff,
//! deadline, and probe-budget invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::namespace_refresh::{
    Flight, Singleflight, Staleness, Verified, offline_answer, refresh_at,
};
use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn make_facts(operator: &SigningKey, world: &str, issued_at: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch: 1,
            ruleset: "default".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "11".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn verify_listing_enforces_visibility_world_facts_and_app_rules(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-z0-9-]{2,16}",
        issued_at in 1_700_000_000_u64..1_900_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_id = node_key.verifying_key().to_bytes();
        let facts = make_facts(&operator_key, &name, issued_at);
        let digest = facts.facts.digest_bytes();

        // 1. Listed world with bound verified facts succeeds for both Registry and Direct.
        let ann_with_facts = Announcement {
            world_id,
            name: name.clone(),
            description: "listed world".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: vec!["tag".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 3600,
            seq: 1,
            facts_hash: Some(digest),
        };
        let signed = SignedAnnouncement::sign(&world_key, ann_with_facts).unwrap();
        let listing = verify_listing(&signed, Some(&facts), ListingSource::Registry, issued_at + 10).unwrap();
        prop_assert_eq!(listing.world_id(), world_id);
        prop_assert_eq!(&listing.subject, &ListingSubject::World { node_id });
        prop_assert_eq!(&listing.facts, &ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(listing.operator(), Some(&facts.facts.operator));

        // Missing bound facts is refused as FactsMissing.
        prop_assert_eq!(
            verify_listing(&signed, None, ListingSource::Direct, issued_at + 10),
            Err(ListingRefusal::FactsMissing)
        );
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        // Expired listing is refused as Announcement(_).
        prop_assert!(matches!(
            verify_listing(&signed, Some(&facts), ListingSource::Direct, issued_at + 3600),
            Err(ListingRefusal::Announcement(_))
        ));

        // 2. Unlisted world is refused in Registry, allowed on Direct.
        let unlisted_ann = Announcement {
            world_id,
            name: name.clone(),
            description: "unlisted world".to_owned(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::NearFull,
            tags: vec![],
            visibility: Visibility::Unlisted,
            issued_at,
            expires_at: issued_at + 3600,
            seq: 2,
            facts_hash: None,
        };
        let signed_unlisted = SignedAnnouncement::sign(&world_key, unlisted_ann).unwrap();
        prop_assert_eq!(
            verify_listing(&signed_unlisted, None, ListingSource::Registry, issued_at + 10),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        let direct_listing =
            verify_listing(&signed_unlisted, None, ListingSource::Direct, issued_at + 10).unwrap();
        prop_assert_eq!(&direct_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct_listing.operator(), None);

        // Supplying facts when unbound is refused as FactsMismatch.
        prop_assert_eq!(
            verify_listing(&signed_unlisted, Some(&facts), ListingSource::Direct, issued_at + 10),
            Err(ListingRefusal::FactsMismatch)
        );

        // 3. App announcement with facts_hash is refused as FactsOnApp.
        let app_with_facts = Announcement {
            world_id,
            name,
            description: "app".to_owned(),
            subject: Subject::Program { content_hash },
            occupancy: Occupancy::Full,
            tags: vec![],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at + 3600,
            seq: 3,
            facts_hash: Some(digest),
        };
        let signed_app = SignedAnnouncement::sign(&world_key, app_with_facts).unwrap();
        prop_assert_eq!(
            verify_listing(&signed_app, Some(&facts), ListingSource::Registry, issued_at + 10),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    #[test]
    fn namespace_refresh_jitter_bounds_and_determinism(
        granted_at in 0_u64..10_000_000_000_u64,
        ttl_ms in 2_u64..1_000_000_000_u64,
        requester in any::<[u8; 32]>(),
        name in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let r1 = refresh_at(granted_at, ttl_ms, &requester, &name);
        let r2 = refresh_at(granted_at, ttl_ms, &requester, &name);
        prop_assert_eq!(r1, r2);
        prop_assert!(r1 >= granted_at);
        prop_assert!(r1 < granted_at.saturating_add(ttl_ms));

        // Saturating safety near u64::MAX.
        let near_max = refresh_at(u64::MAX - 10, ttl_ms, &requester, &name);
        prop_assert!(near_max >= u64::MAX - 10);
    }

    #[test]
    fn singleflight_lead_wait_and_land_arrival_order(
        key in "[a-z0-9]{1,12}",
        waiters_count in 0_usize..16_usize,
    ) {
        let mut sf: Singleflight<String> = Singleflight::new();
        prop_assert!(sf.is_empty());
        prop_assert!(!sf.in_flight(&key));

        prop_assert_eq!(sf.join(&key), Flight::Lead);
        prop_assert!(sf.in_flight(&key));
        prop_assert_eq!(sf.len(), 1);

        let mut expected_waiters = Vec::with_capacity(waiters_count);
        for _ in 0..waiters_count {
            match sf.join(&key) {
                Flight::Wait(id) => expected_waiters.push(id),
                Flight::Lead => return Err(TestCaseError::fail("expected Wait while flight is active")),
            }
        }
        let landed = sf.land(&key);
        prop_assert_eq!(landed, expected_waiters);
        prop_assert!(!sf.in_flight(&key));
        prop_assert!(sf.is_empty());

        // Subsequent join starts a new flight as Lead.
        prop_assert_eq!(sf.join(&key), Flight::Lead);
    }

    #[test]
    fn offline_answer_badges_within_lease_and_stale_accurately(
        value in any::<u64>(),
        verified_at in 0_u64..1_000_000_u64,
        ttl_ms in 1_u64..100_000_u64,
        extra in 0_u64..50_000_u64,
    ) {
        prop_assert_eq!(offline_answer::<u64>(None, verified_at), None);

        let verified = Verified {
            value,
            verified_at,
            ttl_ms,
        };
        let fresh = offline_answer(Some(&verified), verified_at + ttl_ms - 1).unwrap();
        prop_assert_eq!(fresh.value, value);
        prop_assert_eq!(
            fresh.staleness,
            Staleness::WithinLease { age_ms: ttl_ms - 1 }
        );

        let stale = offline_answer(Some(&verified), verified_at + ttl_ms + extra).unwrap();
        prop_assert_eq!(stale.value, value);
        prop_assert_eq!(
            stale.staleness,
            Staleness::Stale {
                age_ms: ttl_ms + extra
            }
        );
    }

    #[test]
    fn transport_negotiation_memory_backoff_and_budget_bounds(
        peer in "[a-z0-9]{4,12}",
        start_now in 1_000_u64..1_000_000_u64,
        probe_deadline_ms in 10_u64..500_u64,
        total_budget_ms in 20_u64..2_000_u64,
        max_probes in 1_usize..=5_usize,
        memory_ttl_ms in 100_u64..10_000_u64,
        backoff_base_ms in 50_u64..500_u64,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                "direct".to_owned(),
                "relay".to_owned(),
                "wss".to_owned(),
                "direct".to_owned(), // duplicate ignored
            ],
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            memory_ttl_ms,
            backoff_base_ms,
            backoff_cap_ms: backoff_base_ms.saturating_mul(8),
        };
        let mut memory = PeerMemory::new();

        // 1. Fresh remembered success short-circuits plan to that single transport.
        memory.remember_success(&peer, "wss", start_now);
        prop_assert_eq!(memory.fresh_success(&peer, &policy, start_now), Some("wss"));
        prop_assert_eq!(memory.plan(&peer, &policy, start_now), vec!["wss".to_owned()]);

        // 2. Failing remembered transport forgets it and backs it off; negotiation falls back.
        let mut neg = Negotiation::start(&peer, &policy, &memory, start_now);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        let first = neg.next_probe(start_now).unwrap();
        prop_assert_eq!(first.transport.as_str(), "wss");
        prop_assert!(first.deadline <= start_now.saturating_add(total_budget_ms));

        // Report late connection (past deadline) -> counts as failure.
        let late_at = first.deadline.saturating_add(1);
        neg.report(&first, ProbeResult::Connected, late_at, &mut memory);
        prop_assert_eq!(memory.fresh_success(&peer, &policy, late_at), None);
        prop_assert_eq!(
            memory.ready_at(&peer, "wss", &policy),
            late_at.saturating_add(backoff_base_ms)
        );

        // Drain remaining probes and confirm max_probes and budget are never exceeded.
        let mut cursor = late_at;
        while let Some(probe) = neg.next_probe(cursor) {
            prop_assert!(neg.probes() <= max_probes);
            prop_assert!(probe.deadline <= start_now.saturating_add(total_budget_ms));
            neg.report(&probe, ProbeResult::Failed, cursor, &mut memory);
            cursor = cursor.saturating_add(1);
        }
        prop_assert!(neg.probes() <= max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);

        // 3. Even if every transport is backing off, plan still returns 1 soonest-ready transport.
        for t in ["direct", "relay", "wss"] {
            memory.remember_failure(&peer, t, cursor);
        }
        let all_backoff_plan = memory.plan(&peer, &policy, cursor);
        prop_assert_eq!(all_backoff_plan.len(), 1);
    }
}
