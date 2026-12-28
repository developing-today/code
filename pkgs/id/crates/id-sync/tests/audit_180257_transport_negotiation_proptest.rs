//! Property-based tests for `id_sync::transport_negotiation` invariants.
//!
//! Covers policy deduplication, fresh-success single-transport planning and
//! TTL expiry, exponential backoff clamping and soonest-ready fallback,
//! probe count and total time budget enforcement, and saturating `u64::MAX`
//! timestamp boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_transport_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("iroh-direct".to_owned()),
        Just("iroh-relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-long-poll".to_owned()),
        Just("https-sse".to_owned()),
    ]
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(arb_transport_name(), 1..8),
        1_u64..5_000_u64,
        1_u64..20_000_u64,
        1_usize..8_usize,
        0_u64..100_000_u64,
        1_u64..2_000_u64,
        1_u64..30_000_u64,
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
            )| {
                FallbackPolicy {
                    order,
                    probe_deadline_ms,
                    total_budget_ms,
                    max_probes,
                    memory_ttl_ms,
                    backoff_base_ms,
                    backoff_cap_ms: backoff_cap_ms.max(backoff_base_ms),
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn empty_memory_plan_deduplicates_policy_order_preserving_first_occurrence(
        policy in arb_policy(),
        now in any::<u64>(),
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);

        let mut seen = BTreeSet::new();
        let mut expected = Vec::new();
        for name in &policy.order {
            if seen.insert(name.clone()) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_is_planned_alone_until_ttl_expires_and_failure_clears_it(
        policy in arb_policy(),
        t0 in 0_u64..1_000_000_u64,
        pick in any::<usize>(),
    ) {
        let transport = &policy.order[pick % policy.order.len()];
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-b", transport, t0);

        let at_ttl = t0.saturating_add(policy.memory_ttl_ms);
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, at_ttl), Some(transport.as_str()));
        prop_assert_eq!(memory.plan("peer-b", &policy, at_ttl), vec![transport.clone()]);

        if let Some(past_ttl) = at_ttl.checked_add(1) {
            prop_assert_eq!(memory.fresh_success("peer-b", &policy, past_ttl), None);
        }

        memory.remember_failure("peer-b", transport, t0);
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, t0), None);
        prop_assert!(memory.ready_at("peer-b", transport, &policy) >= t0);
    }

    #[test]
    fn backoff_is_monotonic_clamped_and_all_backing_off_keeps_soonest_ready(
        policy in arb_policy(),
        failures in 1_u32..40_u32,
        t0 in 0_u64..1_000_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        let target = &policy.order[0];
        let mut prev_ready = 0_u64;

        for _ in 0..failures {
            memory.remember_failure("peer-c", target, t0);
            let ready = memory.ready_at("peer-c", target, &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= t0.saturating_add(policy.backoff_cap_ms));
            prev_ready = ready;
        }

        // Fail every transport at t0 so all are backing off at t0.
        for name in &policy.order {
            memory.remember_failure("peer-c", name, t0);
        }
        let plan = memory.plan("peer-c", &policy, t0);
        prop_assert_eq!(plan.len(), 1);
        let chosen_ready = memory.ready_at("peer-c", &plan[0], &policy);
        for name in &policy.order {
            prop_assert!(chosen_ready <= memory.ready_at("peer-c", name, &policy));
        }
    }

    #[test]
    fn negotiation_respects_max_probes_total_budget_and_deadline_bounds(
        policy in arb_policy(),
        start_time in 0_u64..1_000_000_u64,
        step_ms in 1_u64..3_000_u64,
        late_connect in any::<bool>(),
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-d", &policy, &memory, start_time);
        let budget_end = start_time.saturating_add(policy.total_budget_ms);

        let mut now = start_time;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);

            if late_connect && probe.deadline < u64::MAX {
                // Reporting Connected strictly after deadline must count as a failure.
                let after = probe.deadline.saturating_add(1);
                neg.report(&probe, ProbeResult::Connected, after, &mut memory);
                prop_assert_ne!(
                    neg.state(),
                    &NegotiationState::Connected(probe.transport.clone())
                );
                now = after;
            } else {
                now = now.saturating_add(step_ms);
                neg.report(&probe, ProbeResult::Failed, now, &mut memory);
            }
        }

        prop_assert!(neg.probes() <= policy.max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg.next_probe(now), None);
    }

    #[test]
    fn saturating_u64_max_and_zero_max_probes_never_panic(
        mut policy in arb_policy(),
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-max", &policy.order[0], u64::MAX);
        prop_assert_eq!(
            memory.fresh_success("peer-max", &policy, u64::MAX),
            Some(policy.order[0].as_str())
        );
        memory.remember_failure("peer-max", &policy.order[0], u64::MAX);
        prop_assert_eq!(memory.ready_at("peer-max", &policy.order[0], &policy), u64::MAX);

        let mut neg_max = Negotiation::start("peer-max", &policy, &memory, u64::MAX);
        prop_assert_eq!(neg_max.next_probe(u64::MAX), None);
        prop_assert_eq!(neg_max.state(), &NegotiationState::Exhausted);

        policy.max_probes = 0;
        let mut neg_zero = Negotiation::start("peer-zero", &policy, &memory, 100);
        prop_assert_eq!(neg_zero.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg_zero.next_probe(100), None);
    }
}
