#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `serving_limits`,
//! `discovery_client`, and `fanout_answer` (Run 20261224-071518).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use id_sync::serving_limits::{
    FetchCap, LimitsError, OwnerAggregateLimits, ServingGate, ServingRefusal, ShareServingLimits,
    plan_fetch,
};
use proptest::prelude::*;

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

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Option<Visibility>> {
    prop_oneof![
        Just(None),
        Just(Some(Visibility::Unlisted)),
        Just(Some(Visibility::Listed)),
    ]
}

proptest! {
    #[test]
    fn plan_fetch_partitions_snapshot_exactly_without_dropping_or_splitting(
        sizes in prop::collection::vec(0u64..10_000, 0..40),
        max_objects in 1u64..15,
        max_bytes in 1u64..20_000,
    ) {
        let limits = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: max_bytes,
            max_requests_per_minute: 60,
        };
        prop_assert_eq!(limits.validate(), Ok(()));

        let mut from = 0u64;
        let mut total_objects = 0u64;
        let mut total_bytes = 0u64;
        let mut pages = 0usize;

        loop {
            let page = plan_fetch(&sizes, from, &limits);
            prop_assert_eq!(page.start, from);
            prop_assert_eq!(page.capped_by.is_some(), page.resume_from.is_some());

            let json = serde_json::to_string(&page).unwrap();
            let roundtrip: id_sync::serving_limits::FetchPage = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(roundtrip, page);

            total_objects += page.objects;
            total_bytes = total_bytes.saturating_add(page.bytes);
            pages += 1;

            if sizes.is_empty() {
                prop_assert_eq!(page.objects, 0);
                prop_assert_eq!(page.bytes, 0);
                prop_assert_eq!(page.capped_by, None);
                prop_assert_eq!(page.resume_from, None);
                break;
            }

            prop_assert!(page.objects >= 1);
            prop_assert!(page.objects <= max_objects);
            if page.objects > 1 {
                prop_assert!(page.bytes <= max_bytes);
            }

            match page.resume_from {
                Some(next) => {
                    prop_assert_eq!(next, from + page.objects);
                    prop_assert!(next < sizes.len() as u64);
                    from = next;
                }
                None => {
                    prop_assert_eq!(from + page.objects, sizes.len() as u64);
                    break;
                }
            }
            prop_assert!(pages <= sizes.len() + 1);
        }

        let expected_bytes = sizes.iter().copied().fold(0u64, u64::saturating_add);
        prop_assert_eq!(total_objects, sizes.len() as u64);
        prop_assert_eq!(total_bytes, expected_bytes);
    }

    #[test]
    fn share_serving_limits_effective_clamps_to_platform_ceilings(
        owner_objs in 1u64..50_000,
        owner_bytes in 1u64..500_000_000,
        owner_rpm in 1u32..500,
        ceil_objs in 1u64..50_000,
        ceil_bytes in 1u64..500_000_000,
        ceil_rpm in 1u32..500,
    ) {
        let owner = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: owner_rpm,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: ceil_rpm,
        };

        let eff = ShareServingLimits::effective(Some(&owner), &ceilings);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff.max_requests_per_minute <= ceilings.max_requests_per_minute);
        prop_assert_eq!(eff.max_objects_per_fetch, owner_objs.min(ceil_objs));
        prop_assert_eq!(eff.max_bytes_per_fetch, owner_bytes.min(ceil_bytes));
        prop_assert_eq!(eff.max_requests_per_minute, owner_rpm.min(ceil_rpm));

        let eff_default = ShareServingLimits::effective(None, &ceilings);
        prop_assert!(eff_default.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff_default.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);
        prop_assert!(eff_default.max_requests_per_minute <= ceilings.max_requests_per_minute);
    }

    #[test]
    fn serving_gate_aggregate_refusal_never_consumes_rate_slot(
        obj_size in 10u64..500,
        now_ms in 0u64..1_000_000,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 1,
            max_bytes_per_window: obj_size,
            window_ms: 10_000,
            max_concurrent_fetches: 1,
        };
        prop_assert_eq!(owner_limits.validate(), Ok(()));

        let share_limits = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 10_000,
            max_requests_per_minute: 1,
        };

        let mut gate = ServingGate::new(owner_limits);

        // First fetch succeeds and spends the owner's aggregate window.
        let page = gate
            .serve_fetch("owner-a", "share-1", "reader-1", &[obj_size], 0, &share_limits, now_ms)
            .unwrap();
        prop_assert_eq!(page.objects, 1);

        // Second reader hits OwnerAggregateExceeded; this must NOT consume reader-2's rate slot.
        let refused = gate.serve_fetch(
            "owner-a",
            "share-1",
            "reader-2",
            &[obj_size],
            0,
            &share_limits,
            now_ms + 1,
        );
        prop_assert_eq!(refused, Err(ServingRefusal::OwnerAggregateExceeded));
        prop_assert_eq!(ServingRefusal::OwnerAggregateExceeded.name(), "owner_aggregate_exceeded");

        // Once the owner aggregate window resets (still inside reader-2's 60s rate window),
        // reader-2 is still admitted because its refused attempt consumed no rate slot.
        let after_agg_reset = now_ms + owner_limits.window_ms;
        let admitted = gate.serve_fetch(
            "owner-a",
            "share-1",
            "reader-2",
            &[obj_size],
            0,
            &share_limits,
            after_agg_reset,
        );
        prop_assert!(admitted.is_ok());

        // Concurrency cap refuses a second in-flight fetch until end_owner_fetch.
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
        prop_assert_eq!(
            gate.begin_owner_fetch("owner-a"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        gate.end_owner_fetch("owner-a");
        prop_assert_eq!(gate.begin_owner_fetch("owner-a"), Ok(()));
    }

    #[test]
    fn discovery_client_subscriptions_and_visibility_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        vis in arb_visibility(),
        relay_required in any::<bool>(),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        for k in &keys {
            cfg.subscribe(*k);
            cfg.subscribe(*k);
            prop_assert!(cfg.is_subscribed(k));
        }

        // Deduplicated count matches unique keys.
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        prop_assert_eq!(cfg.subscribed_registries.len(), unique.len());

        for k in &unique {
            cfg.unsubscribe(k);
            prop_assert!(!cfg.is_subscribed(k));
        }
        prop_assert!(cfg.subscribed_registries.is_empty());

        // Registry-listable implies pkarr-publishable; private (None) is neither.
        if registry_listable(vis) {
            prop_assert!(pkarr_publishable(vis));
        }
        if vis.is_none() {
            prop_assert!(!pkarr_publishable(vis));
            prop_assert!(!registry_listable(vis));
        }
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());
    }

    #[test]
    fn fanout_hop_status_classification_is_exhaustive_and_disjoint(status in arb_hop_status()) {
        let flags = [
            status.is_answer(),
            status.is_policy_exclusion(),
            status.leaves_partial(),
        ];
        let true_count = flags.iter().filter(|&&b| b).count();
        prop_assert_eq!(true_count, 1);
    }

    #[test]
    fn fanout_collector_deadline_and_completeness_invariants(
        local_items in prop::collection::vec(0u32..1000, 0..5),
        deadline in 100u64..10_000,
        remote_outcomes in prop::collection::vec(
            (any::<bool>(), 0u64..200, arb_non_answer_status(), prop::collection::vec(0u32..1000, 0..3)),
            0..6
        ),
    ) {
        let mut collector = FanoutCollector::new("local".to_owned(), local_items.clone(), 50, deadline);

        for idx in 0..remote_outcomes.len() {
            let peer = format!("peer-{idx}");
            prop_assert_eq!(collector.plan(&peer, vec!["local".to_owned(), peer.clone()]), Ok(()));
            prop_assert_eq!(
                collector.plan(&peer, vec!["local".to_owned(), peer.clone()]),
                Err(FanoutError::DuplicatePeer(peer.clone()))
            );
        }

        // Unknown peer and answer-status-via-record_status are refused.
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Timeout, deadline),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Answered, deadline),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        let mut expected_unanswered = 0usize;
        for (idx, (send_answer, delta, status, items)) in remote_outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            if *send_answer {
                let at = deadline.saturating_sub(100).saturating_add(*delta);
                collector
                    .record_answer(&peer, items.clone(), format!("sig-{idx}"), None, at)
                    .unwrap();
                if at >= deadline {
                    expected_unanswered += 1;
                }
            } else {
                collector.record_status(&peer, *status, deadline - 1).unwrap();
                if status.leaves_partial() {
                    expected_unanswered += 1;
                }
            }
        }

        let answer = collector.finish();
        let json = serde_json::to_string(&answer).unwrap();
        let roundtrip: FanoutAnswer<u32> = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(roundtrip, answer.clone());

        if remote_outcomes.is_empty() {
            prop_assert_eq!(answer.completeness, None);
            prop_assert!(answer.provenance.is_empty());
            prop_assert!(answer.unanswered_peers.is_empty());
            prop_assert_eq!(answer.results, local_items);
        } else {
            prop_assert_eq!(answer.provenance.len(), remote_outcomes.len() + 1);
            prop_assert_eq!(answer.unanswered_peers.len(), expected_unanswered);
            let expected_comp = if expected_unanswered == 0 {
                Completeness::Complete
            } else {
                Completeness::Partial
            };
            prop_assert_eq!(answer.completeness, Some(expected_comp));
        }
    }
}

#[test]
fn zero_limits_fail_validation_by_field_name() {
    let mut s = ShareServingLimits::v1_defaults();
    s.max_objects_per_fetch = 0;
    assert_eq!(
        s.validate(),
        Err(LimitsError::Zero("max_objects_per_fetch"))
    );
    assert_eq!(FetchCap::Objects.name(), "objects");
    assert_eq!(FetchCap::Bytes.name(), "bytes");

    let cur = ClientDiscoveryConfig::hosted_with_curated([0xAA; 32]);
    assert!(cur.is_subscribed(&[0xAA; 32]));
}
