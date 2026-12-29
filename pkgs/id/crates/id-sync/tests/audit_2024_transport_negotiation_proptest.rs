//! Property-based tests for `id_sync::transport_negotiation` (Crate Audit 1A, Run 2024).
//!
//! Covers policy deduplication, fresh-success single-transport planning,
//! exponential backoff saturation without overflow, all-backing-off liveness,
//! negotiation budget/probe bounds, late-connect failure handling, and
//! one-time fallback expansion.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "iroh-direct".to_owned(),
        "iroh-relay".to_owned(),
        "wss".to_owned(),
        "https-long-poll".to_owned(),
        "sse".to_owned(),
    ])
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(transport_name(), 1..8),
        1u64..10_000,
        1u64..60_000,
        1usize..10,
        1u64..120_000,
        1u64..5_000,
        5_000u64..600_000,
    )
        .prop_map(
            |(
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                backoff_cap_ms,
            )| FallbackPolicy {
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                backoff_cap_ms: backoff_cap_ms.max(backoff_base_ms),
            },
        )
}

proptest! {
    #[test]
    fn fresh_plan_deduplicates_order_preserving_first_seen_preference(
        policy in arb_policy(),
        now in 0u64..1_000_000,
    ) {
        let mem = PeerMemory::new();
        let plan = mem.plan("peer-a", &policy, now);
        let mut expected = Vec::new();
        for t in &policy.order {
            if !expected.contains(t) {
                expected.push(t.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_plans_only_remembered_transport_until_ttl_expires(
        policy in arb_policy(),
        at in 0u64..1_000_000,
    ) {
        let chosen = policy.order[0].clone();
        let mut mem = PeerMemory::new();
        mem.remember_success("peer-a", &chosen, at);

        // At `at` and at `at + memory_ttl_ms`, success is fresh and plan is solely `[chosen]`.
        let edge = at.saturating_add(policy.memory_ttl_ms);
        prop_assert_eq!(mem.fresh_success("peer-a", &policy, at), Some(chosen.as_str()));
        prop_assert_eq!(mem.fresh_success("peer-a", &policy, edge), Some(chosen.as_str()));
        prop_assert_eq!(mem.plan("peer-a", &policy, edge), vec![chosen.clone()]);

        // One ms past memory_ttl_ms, fresh_success expires.
        if let Some(past) = edge.checked_add(1) {
            prop_assert_eq!(mem.fresh_success("peer-a", &policy, past), None);
        }

        // A remembered transport not in policy.order is never returned as fresh_success.
        mem.remember_success("peer-b", "unlisted-transport", at);
        prop_assert_eq!(mem.fresh_success("peer-b", &policy, at), None);
    }

    #[test]
    fn backoff_is_monotonic_capped_and_cleared_on_success(
        policy in arb_policy(),
        fail_count in 1usize..40,
        at in 0u64..1_000_000,
    ) {
        let t = policy.order[0].clone();
        let mut mem = PeerMemory::new();
        let mut prev_ready = 0u64;
        let max_ready = at.saturating_add(policy.backoff_cap_ms);

        for _ in 0..fail_count {
            mem.remember_failure("peer-a", &t, at);
            let ready = mem.ready_at("peer-a", &t, &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= max_ready);
            prev_ready = ready;
        }

        mem.remember_success("peer-a", &t, at);
        prop_assert_eq!(mem.ready_at("peer-a", &t, &policy), 0);
    }

    #[test]
    fn all_transports_backing_off_still_yields_single_soonest_ready_transport(
        policy in arb_policy(),
        base_now in 1_000u64..1_000_000,
    ) {
        let mut mem = PeerMemory::new();
        let mut unique = Vec::new();
        for t in &policy.order {
            if !unique.contains(t) {
                unique.push(t.clone());
            }
        }
        // Fail every transport at base_now + idx so all are backing off at base_now.
        for (idx, t) in unique.iter().enumerate() {
            let fail_at = base_now.saturating_add(u64::try_from(idx).unwrap_or(0));
            mem.remember_failure("peer-a", t, fail_at);
        }

        let plan = mem.plan("peer-a", &policy, base_now);
        prop_assert_eq!(plan.len(), 1);
        let chosen_ready = mem.ready_at("peer-a", &plan[0], &policy);
        for t in &unique {
            prop_assert!(chosen_ready <= mem.ready_at("peer-a", t, &policy));
        }
    }

    #[test]
    fn negotiation_respects_budget_max_probes_and_late_connect_counts_as_failure(
        policy in arb_policy(),
        started in 0u64..1_000_000,
        step_ms in 0u64..2_000,
    ) {
        let mut mem = PeerMemory::new();
        let mut neg = Negotiation::start("peer-a", &policy, &mem, started);
        let budget_end = started.saturating_add(policy.total_budget_ms);
        let mut now = started;

        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(neg.probes() <= policy.max_probes);
            // Report a late connection (after deadline) -> must count as failure, never Connected.
            let late_now = probe.deadline.saturating_add(1);
            neg.report(&probe, ProbeResult::Connected, late_now, &mut mem);
            prop_assert_eq!(neg.state(), &NegotiationState::Probing);
            now = now.saturating_add(step_ms);
        }

        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= policy.max_probes);
    }

    #[test]
    fn remembered_transport_failure_expands_fallback_once_without_duplicates(
        policy in arb_policy(),
        started in 1_000u64..1_000_000,
    ) {
        let first = policy.order[0].clone();
        let mut mem = PeerMemory::new();
        mem.remember_success("peer-a", &first, started);

        let mut neg = Negotiation::start("peer-a", &policy, &mem, started);
        prop_assert_eq!(neg.plan(), std::slice::from_ref(&first));

        let Some(probe) = neg.next_probe(started) else {
            return Err(TestCaseError::fail("expected initial probe for remembered transport"));
        };
        prop_assert_eq!(&probe.transport, &first);
        neg.report(&probe, ProbeResult::Failed, started, &mut mem);

        // Fallback plan must start with `first` and contain no duplicate transports.
        let plan = neg.plan();
        prop_assert_eq!(&plan[0], &first);
        let mut seen = Vec::new();
        for t in plan {
            prop_assert!(!seen.contains(t));
            seen.push(t.clone());
        }
    }

    #[test]
    fn extreme_u64_max_timestamps_never_overflow(
        policy in arb_policy(),
    ) {
        let t = policy.order[0].clone();
        let mut mem = PeerMemory::new();
        mem.remember_failure("peer-max", &t, u64::MAX);
        prop_assert_eq!(mem.ready_at("peer-max", &t, &policy), u64::MAX);

        let mut neg = Negotiation::start("peer-max", &policy, &mem, u64::MAX);
        // At u64::MAX, budget_end saturates to u64::MAX so now >= budget_end -> Exhausted.
        prop_assert_eq!(neg.next_probe(u64::MAX), None);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
    }
}
