//! Cross-module property-based tests for `listing` x `fanout_answer` x `negative_cache`.
//!
//! Covers:
//! - `verify_listing` fail-closed refusal matrix paired with `NegativeResolutionCache` TTL & budget
//! - `FanoutCollector` completeness, deadline enforcement, and provenance over verified listings
//! - `finish_at_limit` exclusion of unasked remotes, duplicate/status error paths, and JSON round-trip
//! - `ListingRefusal::code` invariants and `Listing::content_address` BLAKE3 determinism

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signed_facts(op_seed: u8, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[op_seed.max(1); 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: format!("world-op-{op_seed}"),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "bb".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn signed_announcement(
    world_seed: u8,
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed.max(1); 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("world-{world_seed}"),
        description: "listing fanout test".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, ann).expect("announcement signs")
}

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_listing_verification_and_negative_cache_miss_gating(
        world_seed in 1u8..=100u8,
        op_seed in 101u8..=200u8,
        is_registry in any::<bool>(),
        is_listed in any::<bool>(),
        bind_facts in any::<bool>(),
        supply_facts in any::<bool>(),
        ttl_secs in 0u64..120u64,
        probe_offset in 0u64..200u64,
    ) {
        let visibility = if is_listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let source = if is_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };
        let facts = signed_facts(op_seed, 1);
        let facts_hash = bind_facts.then(|| facts.facts.digest_bytes());
        let ann = signed_announcement(
            world_seed,
            visibility,
            Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: None,
            },
            facts_hash,
            1,
        );

        let supplied = supply_facts.then_some(&facts);
        let verdict = verify_listing(&ann, supplied, source, NOW);

        let mut cache = NegativeResolutionCache::new();
        let key = ann.announcement.world_id;

        match (is_registry && !is_listed, bind_facts, supply_facts) {
            (true, _, _) => {
                prop_assert_eq!(verdict, Err(ListingRefusal::UnlistedInRegistry));
                cache.insert(key, NOW, ttl_secs);
            }
            (false, true, false) => {
                prop_assert_eq!(verdict, Err(ListingRefusal::FactsMissing));
                cache.insert(key, NOW, ttl_secs);
            }
            (false, false, true) => {
                prop_assert_eq!(verdict, Err(ListingRefusal::FactsMismatch));
                cache.insert(key, NOW, ttl_secs);
            }
            (false, true, true) => {
                let listing = verdict.expect("bound world with matching facts verifies");
                prop_assert_eq!(listing.world_id(), key);
                prop_assert!(matches!(listing.facts, ListingFacts::Verified(_)));
                prop_assert!(listing.operator().is_some());
            }
            (false, false, false) => {
                let listing = verdict.expect("unbound world without facts verifies");
                prop_assert_eq!(listing.world_id(), key);
                prop_assert_eq!(listing.facts.clone(), ListingFacts::Unbound);
                prop_assert!(listing.operator().is_none());
            }
        }

        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        if cache.payload_bytes() > 0 {
            let probe_time = NOW.saturating_add(probe_offset);
            let expected_hit = ttl_secs > 0 && probe_time < NOW.saturating_add(ttl_secs);
            prop_assert_eq!(cache.contains(&key, probe_time), expected_hit);
        } else {
            prop_assert!(!cache.contains(&key, NOW));
        }
    }

    #[test]
    fn prop_fanout_collector_with_verified_listings_completeness_and_provenance(
        outcomes in prop::collection::vec((arb_hop_status(), 0u64..1500u64), 1..=8),
        deadline in 500u64..1000u64,
    ) {
        let local_ann = signed_announcement(
            1,
            Visibility::Listed,
            Subject::Endpoint {
                node_id: [1u8; 32],
                relay: None,
            },
            None,
            1,
        );
        let local_listing = verify_listing(&local_ann, None, ListingSource::Registry, NOW)
            .expect("local listing verifies");

        let mut collector = FanoutCollector::new(
            "peer-local".to_owned(),
            vec![local_listing.content_address],
            100,
            deadline,
        );

        let mut expected_unanswered = Vec::new();
        let mut expected_results = vec![local_listing.content_address];

        for (idx, (status, arrival)) in outcomes.iter().enumerate() {
            let peer_id = format!("peer-{idx}");
            collector
                .plan(&peer_id, vec!["peer-local".to_owned(), peer_id.clone()])
                .expect("unique peer plan");

            if status.is_answer() {
                let seed = u8::try_from((idx % 200) + 2).expect("seed");
                let remote_ann = signed_announcement(
                    seed,
                    Visibility::Listed,
                    Subject::Endpoint {
                        node_id: [seed; 32],
                        relay: None,
                    },
                    None,
                    1,
                );
                let remote_listing =
                    verify_listing(&remote_ann, None, ListingSource::Registry, NOW)
                        .expect("remote listing verifies");
                let items = if *status == HopStatus::Answered {
                    vec![remote_listing.content_address]
                } else {
                    Vec::new()
                };
                collector
                    .record_answer(&peer_id, items.clone(), format!("sig-{idx}"), None, *arrival)
                    .expect("record answer");

                if *arrival >= deadline {
                    expected_unanswered.push(peer_id);
                } else {
                    expected_results.extend(items);
                }
            } else {
                collector
                    .record_status(&peer_id, *status, *arrival)
                    .expect("record non-answer status");
                if status.leaves_partial() {
                    expected_unanswered.push(peer_id);
                }
            }
        }

        let answer = collector.finish();
        prop_assert_eq!(answer.results, expected_results);
        prop_assert_eq!(answer.unanswered_peers, expected_unanswered.clone());
        prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);
        let expected_completeness = if expected_unanswered.is_empty() {
            Completeness::Complete
        } else {
            Completeness::Partial
        };
        prop_assert_eq!(answer.completeness, Some(expected_completeness));
    }

    #[test]
    fn prop_fanout_stop_at_limit_excludes_unasked_peers_and_json_round_trips(
        answered_count in 1usize..=4usize,
        unasked_count in 1usize..=4usize,
    ) {
        let mut collector = FanoutCollector::new("origin".to_owned(), vec![[0u8; 32]], 10, 1000);
        let total = answered_count + unasked_count;

        for i in 0..total {
            let pid = format!("remote-{i}");
            collector.plan(&pid, vec!["origin".to_owned(), pid.clone()]).expect("plan");
            prop_assert_eq!(
                collector.plan(&pid, vec!["origin".to_owned()]),
                Err(FanoutError::DuplicatePeer(pid))
            );
        }

        // Non-answer API must reject Answered / Empty.
        prop_assert_eq!(
            collector.record_status("remote-0", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("remote-0", HopStatus::Empty, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        for i in 0..answered_count {
            let pid = format!("remote-{i}");
            let b = u8::try_from(i + 1).expect("u8");
            collector
                .record_answer(&pid, vec![[b; 32]], format!("sig-{i}"), None, 100)
                .expect("record answer");
            prop_assert_eq!(
                collector.record_status(&pid, HopStatus::Timeout, 200),
                Err(FanoutError::AlreadyRecorded(pid))
            );
        }

        let answer = collector.finish_at_limit();
        prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
        prop_assert!(answer.unanswered_peers.is_empty());
        prop_assert_eq!(answer.provenance.len(), answered_count + 1);

        let json = serde_json::to_string(&answer).expect("serialize FanoutAnswer");
        let round_trip: FanoutAnswer<[u8; 32]> =
            serde_json::from_str(&json).expect("deserialize FanoutAnswer");
        prop_assert_eq!(round_trip, answer);
    }

    #[test]
    fn prop_listing_app_vs_world_facts_refusal_codes_and_content_address(
        world_seed in 1u8..=100u8,
        content_byte in any::<u8>(),
        op_seed in 101u8..=200u8,
    ) {
        let facts = signed_facts(op_seed, 2);
        let app_with_facts = signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program {
                content_hash: [content_byte; 32],
            },
            Some(facts.facts.digest_bytes()),
            1,
        );
        let refusal = verify_listing(&app_with_facts, Some(&facts), ListingSource::Direct, NOW)
            .expect_err("app with facts must be refused");
        prop_assert_eq!(refusal.code(), "listing.facts_on_app");
        prop_assert_eq!(refusal, ListingRefusal::FactsOnApp);

        let app_clean = signed_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program {
                content_hash: [content_byte; 32],
            },
            None,
            2,
        );
        let listing = verify_listing(&app_clean, None, ListingSource::Registry, NOW)
            .expect("clean app listing verifies");
        prop_assert_eq!(
            listing.subject,
            ListingSubject::App {
                content_hash: [content_byte; 32],
            }
        );
        let raw = app_clean.to_bytes().expect("announcement bytes");
        prop_assert_eq!(listing.content_address, *blake3::hash(&raw).as_bytes());
    }
}
