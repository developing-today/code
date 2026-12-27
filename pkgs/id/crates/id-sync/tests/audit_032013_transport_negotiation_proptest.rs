//! Property-based tests for `transport_negotiation` policy ordering, backoff, and probe budgets.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec("[a-z0-9-]{1,10}", 1..8),
        100_u64..5_000,
        500_u64..20_000,
        1_usize..6,
        1_000_u64..120_000,
        100_u64..2_000,
        2_000_u64..60_000,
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
    fn plan_deduplicates_order_and_never_returns_empty_for_non_empty_policy(
        policy in arb_policy(),
        now in 0_u64..1_000_000,
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);
        prop_assert!(!plan.is_empty());

        let mut deduped = Vec::new();
        for t in &policy.order {
            if !deduped.contains(t) {
                deduped.push(t.clone());
            }
        }
        prop_assert_eq!(plan, deduped);
    }

    #[test]
    fn fresh_success_produces_single_transport_plan_and_clears_backoff(
        policy in arb_policy(),
        t0 in 1_000_u64..500_000,
        delta in 0_u64..120_000,
    ) {
        let chosen = policy.order[0].clone();
        let mut memory = PeerMemory::new();
        memory.remember_failure("peer-a", &chosen, t0);
        prop_assert!(memory.ready_at("peer-a", &chosen, &policy) >= t0);

        memory.remember_success("peer-a", &chosen, t0);
        prop_assert_eq!(memory.ready_at("peer-a", &chosen, &policy), 0);

        let now = t0.saturating_add(delta);
        if delta <= policy.memory_ttl_ms {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), Some(chosen.as_str()));
            prop_assert_eq!(memory.plan("peer-a", &policy, now), vec![chosen]);
        } else {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), None);
        }
    }

    #[test]
    fn exponential_backoff_is_monotone_capped_and_plan_retains_soonest_fallback(
        policy in arb_policy(),
        failures in 1_u32..12,
        now in 10_000_u64..500_000,
    ) {
        let mut memory = PeerMemory::new();
        let target = policy.order[0].clone();

        let mut prev_ready = 0_u64;
        for _ in 0..failures {
            memory.remember_failure("peer-a", &target, now);
            let ready = memory.ready_at("peer-a", &target, &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= now.saturating_add(policy.backoff_cap_ms));
            prev_ready = ready;
        }

        // Put every unique transport in backoff at `now`.
        for t in &policy.order {
            memory.remember_failure("peer-a", t, now);
        }
        let plan = memory.plan("peer-a", &policy, now);
        prop_assert_eq!(plan.len(), 1);
    }

    #[test]
    fn negotiation_respects_max_probes_budget_and_late_connection_rejection(
        policy in arb_policy(),
        start in 1_000_u64..500_000,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-a", &policy, &memory, start);
        let budget_end = start.saturating_add(policy.total_budget_ms);

        let mut count = 0_usize;
        while let Some(probe) = neg.next_probe(start) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= start.saturating_add(policy.probe_deadline_ms));
            count += 1;
            prop_assert!(count <= policy.max_probes);
            // Report a late connection (after deadline): must count as failure.
            neg.report(
                &probe,
                ProbeResult::Connected,
                probe.deadline.saturating_add(1),
                &mut memory,
            );
            prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        }
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg.probes(), count);
        prop_assert!(count <= policy.max_probes);
    }
}

#[test]
fn empty_policy_and_zero_max_probes_exhaust_immediately() {
    let memory = PeerMemory::new();
    let empty_policy = FallbackPolicy {
        order: Vec::new(),
        probe_deadline_ms: 1_000,
        total_budget_ms: 5_000,
        max_probes: 3,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 500,
        backoff_cap_ms: 4_000,
    };
    let mut neg = Negotiation::start("peer-z", &empty_policy, &memory, 100);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);
    assert!(neg.next_probe(100).is_none());

    let zero_probes = FallbackPolicy {
        order: vec!["iroh-direct".to_owned()],
        max_probes: 0,
        ..empty_policy
    };
    let mut neg2 = Negotiation::start("peer-z", &zero_probes, &memory, 100);
    assert_eq!(neg2.state(), &NegotiationState::Exhausted);
    assert!(neg2.next_probe(100).is_none());
}
