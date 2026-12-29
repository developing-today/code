//! Cross-module property-based tests for the `id-sync` snapshot serving layer,
//! serving limits enforcement, and transport negotiation / peer memory fallback
//! pipeline (`snapshot_serving`, `serving_limits`, and `transport_negotiation`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::serving_limits::{
    OwnerAggregateLimits, RATE_WINDOW_MS, ServingRefusal, ShareServingLimits,
};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn test_policy(
    order: Vec<String>,
    probe_deadline_ms: u64,
    total_budget_ms: u64,
    max_probes: usize,
    memory_ttl_ms: u64,
    backoff_base_ms: u64,
    backoff_cap_ms: u64,
) -> FallbackPolicy {
    FallbackPolicy {
        order,
        probe_deadline_ms,
        total_budget_ms,
        max_probes,
        memory_ttl_ms,
        backoff_base_ms,
        backoff_cap_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_snapshot_serving_full_pagination_reconstructs_exact_cut(
        snapshot in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=128), 0..=25),
        ceil_objs in 1u64..=12u64,
        ceil_bytes in 1u64..=512u64,
        owner_objs in 1u64..=12u64,
        owner_bytes in 1u64..=512u64,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 100_000,
            max_bytes_per_window: 100_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 4,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: ceil_objs,
            max_bytes_per_fetch: ceil_bytes,
            max_requests_per_minute: 100,
        };
        let tuned = ShareServingLimits {
            max_objects_per_fetch: owner_objs,
            max_bytes_per_fetch: owner_bytes,
            max_requests_per_minute: 100,
        };

        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        prop_assert_eq!(serving.platform_ceilings(), &ceilings);

        let ctx = SnapshotReadContext {
            owner: "owner-a",
            share: "share-a",
            reader: "reader-a",
            owner_tuned_limits: Some(&tuned),
            now_ms: 1_000,
        };
        let eff = serving.effective_limits(&ctx);
        prop_assert!(eff.max_objects_per_fetch <= ceilings.max_objects_per_fetch);
        prop_assert!(eff.max_bytes_per_fetch <= ceilings.max_bytes_per_fetch);

        let mut collected: Vec<Vec<u8>> = Vec::with_capacity(snapshot.len());
        let mut cursor = 0u64;
        let mut pages = 0usize;
        loop {
            let page = serving
                .serve_page(&ctx, &snapshot, cursor)
                .expect("serving page succeeds");
            prop_assert_eq!(page.fetch.start, cursor);
            prop_assert_eq!(page.len() as u64, page.fetch.objects);
            prop_assert_eq!(page.is_empty(), page.objects.is_empty());
            prop_assert_eq!(page.is_complete(), !page.is_capped());

            for obj in page.objects {
                collected.push(obj.clone());
            }
            pages += 1;
            prop_assert!(pages <= snapshot.len() + 1);

            match page.resume_from() {
                Some(next) => {
                    prop_assert!(page.is_capped());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => {
                    prop_assert!(page.is_complete());
                    break;
                }
            }
        }
        prop_assert_eq!(collected, snapshot);
    }

    #[test]
    fn prop_snapshot_serving_concurrency_and_rate_refusal_and_prune(
        max_concurrent in 1u32..=4u32,
        rpm in 1u32..=5u32,
    ) {
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: max_concurrent,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: 10,
            max_bytes_per_fetch: 4_096,
            max_requests_per_minute: rpm,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let snapshot = vec![b"obj-1".to_vec(), b"obj-2".to_vec()];

        // Fill concurrency slots.
        for _ in 0..max_concurrent {
            prop_assert!(serving.begin_owner_fetch("owner-b").is_ok());
        }
        let ctx = SnapshotReadContext {
            owner: "owner-b",
            share: "share-b",
            reader: "reader-b",
            owner_tuned_limits: None,
            now_ms: 5_000,
        };
        prop_assert_eq!(
            serving.serve_page(&ctx, &snapshot, 0),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        for _ in 0..max_concurrent {
            serving.end_owner_fetch("owner-b");
        }

        // Exhaust rate limit within one window.
        for _ in 0..rpm {
            prop_assert!(serving.serve_page(&ctx, &snapshot, 0).is_ok());
        }
        let refused = serving.serve_page(&ctx, &snapshot, 0);
        prop_assert!(matches!(refused, Err(ServingRefusal::RateLimited { .. })), "expected RateLimited refusal");

        // After the rate window expires and prune runs, the next fetch succeeds again.
        let later_ms = 5_000 + RATE_WINDOW_MS + 1;
        serving.prune(later_ms);
        let later_ctx = SnapshotReadContext {
            now_ms: later_ms,
            ..ctx
        };
        prop_assert!(serving.serve_page(&later_ctx, &snapshot, 0).is_ok());
    }

    #[test]
    fn prop_transport_negotiation_fresh_memory_and_fallback(
        memory_ttl_ms in 1_000u64..=60_000u64,
        probe_deadline_ms in 100u64..=2_000u64,
        elapsed_within in 0u64..=999u64,
    ) {
        let policy = test_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
                "iroh-relay".to_owned(), // duplicate must be ignored
            ],
            probe_deadline_ms,
            probe_deadline_ms.saturating_mul(6),
            6,
            memory_ttl_ms,
            500,
            8_000,
        );
        let mut memory = PeerMemory::new();
        let t0 = 10_000u64;
        memory.remember_success("peer-1", "wss", t0);

        let t1 = t0 + (elapsed_within % memory_ttl_ms);
        prop_assert_eq!(memory.fresh_success("peer-1", &policy, t1), Some("wss"));

        // Fresh remembered transport is planned alone first.
        let mut neg = Negotiation::start("peer-1", &policy, &memory, t1);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);

        // If the remembered transport fails, Negotiation falls back once to the remaining policy order.
        let p1 = neg.next_probe(t1).expect("first probe");
        prop_assert_eq!(p1.transport.as_str(), "wss");
        neg.report(&p1, ProbeResult::Failed, t1 + 10, &mut memory);
        prop_assert_eq!(memory.fresh_success("peer-1", &policy, t1 + 10), None);
        prop_assert_eq!(
            neg.plan(),
            &[
                "wss".to_owned(),
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
            ]
        );

        // Late connection after probe.deadline counts as failure, not Connected.
        let p2 = neg.next_probe(t1 + 10).expect("second probe");
        prop_assert_eq!(p2.transport.as_str(), "iroh-direct");
        neg.report(&p2, ProbeResult::Connected, p2.deadline + 1, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);

        // Timely connection on third probe transitions to Connected and updates memory.
        let p3_time = p2.deadline + 2;
        if let Some(p3) = neg.next_probe(p3_time) {
            prop_assert_eq!(p3.transport.as_str(), "iroh-relay");
            neg.report(&p3, ProbeResult::Connected, p3.deadline, &mut memory);
            prop_assert_eq!(
                neg.state(),
                &NegotiationState::Connected("iroh-relay".to_owned())
            );
            prop_assert_eq!(
                memory.fresh_success("peer-1", &policy, p3.deadline),
                Some("iroh-relay")
            );
        }
    }

    #[test]
    fn prop_transport_negotiation_budget_cap_and_all_backing_off_liveness(
        max_probes in 1usize..=5usize,
        probe_deadline_ms in 50u64..=1_000u64,
        total_budget_ms in 100u64..=5_000u64,
        backoff_base_ms in 100u64..=2_000u64,
    ) {
        let policy = test_policy(
            vec!["t1".to_owned(), "t2".to_owned(), "t3".to_owned()],
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            30_000,
            backoff_base_ms,
            backoff_base_ms.saturating_mul(8),
        );
        let mut memory = PeerMemory::new();
        let t0 = 50_000u64;

        // Put all transports into backoff at staggered times.
        memory.remember_failure("peer-2", "t1", t0 + 20);
        memory.remember_failure("peer-2", "t2", t0 + 5);
        memory.remember_failure("peer-2", "t3", t0 + 40);

        // Even when all transports are backing off, plan() returns the single soonest-ready one ("t2").
        let plan = memory.plan("peer-2", &policy, t0 + 45);
        prop_assert_eq!(plan, vec!["t2".to_owned()]);

        // Running a negotiation with all failures respects max_probes and total_budget_ms.
        let mut neg = Negotiation::start("peer-2", &policy, &memory, t0 + 45);
        let budget_end = (t0 + 45).saturating_add(total_budget_ms);
        let mut now = t0 + 45;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(neg.probes() <= max_probes);
            now = probe.deadline;
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }
        prop_assert!(neg.probes() <= max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
    }
}
