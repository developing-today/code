//! Property-based invariants for `id_sync::transport_negotiation` (IDEA-0217, Refs #23083, #4406, #20785).
//!
//! Covers policy deduplication, per-peer freshness TTL boundaries, exponential
//! failure backoff saturation without overflow, all-backing-off soonest-ready
//! selection, probe budget/deadline enforcement, and one-time fallback from a
//! failed remembered transport.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "iroh-direct".to_owned(),
        "iroh-relay".to_owned(),
        "wss".to_owned(),
        "https-poll".to_owned(),
        "sse".to_owned(),
    ])
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(transport_name(), 1..=8),
        1u64..=5_000,
        1u64..=20_000,
        1usize..=8,
        0u64..=60_000,
        1u64..=2_000,
        1u64..=60_000,
    )
        .prop_map(
            |(
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                raw_cap,
            )| FallbackPolicy {
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                backoff_cap_ms: raw_cap.max(backoff_base_ms),
            },
        )
}

proptest! {
    #[test]
    fn fresh_success_dominates_plan_and_expires_strictly_after_ttl(
        policy in arb_policy(),
        success_at in 0u64..=1_000_000,
        delta_within in 0u64..=60_000,
        extra_past in 1u64..=10_000,
        chosen_idx in 0usize..=7,
    ) {
        let mut memory = PeerMemory::new();
        let chosen = policy.order[chosen_idx % policy.order.len()].clone();
        memory.remember_success("peer-a", &chosen, success_at);

        let within = success_at.saturating_add(delta_within.min(policy.memory_ttl_ms));
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, within), Some(chosen.as_str()));
        prop_assert_eq!(memory.plan("peer-a", &policy, within), vec![chosen.clone()]);

        // Clock earlier than success_at saturates to 0 <= memory_ttl_ms.
        let earlier = success_at.saturating_sub(5);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, earlier), Some(chosen.as_str()));

        // Strictly past TTL: no longer fresh.
        let expired = success_at.saturating_add(policy.memory_ttl_ms).saturating_add(extra_past);
        if expired.saturating_sub(success_at) > policy.memory_ttl_ms {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, expired), None);
        }
    }

    #[test]
    fn plan_deduplicates_policy_order_and_never_empties_when_all_back_off(
        policy in arb_policy(),
        base_now in 1_000u64..=100_000,
        failure_counts in prop::collection::vec(1u8..=6, 5..=5),
    ) {
        let mut memory = PeerMemory::new();
        let fresh_plan = memory.plan("peer-b", &policy, base_now);

        // Deduplicated first-seen order matches policy.order.
        let mut expected_unique = Vec::new();
        for name in &policy.order {
            if !expected_unique.contains(name) {
                expected_unique.push(name.clone());
            }
        }
        prop_assert_eq!(&fresh_plan, &expected_unique);

        // Fail every transport in the policy at base_now so all are backing off.
        for (idx, transport) in expected_unique.iter().enumerate() {
            let count = failure_counts[idx % failure_counts.len()];
            for _ in 0..count {
                memory.remember_failure("peer-b", transport, base_now);
            }
        }

        // At base_now, all transports have ready_at > base_now (since backoff_base_ms >= 1).
        let fallback_plan = memory.plan("peer-b", &policy, base_now);
        prop_assert_eq!(fallback_plan.len(), 1);
        let picked = &fallback_plan[0];
        let picked_ready = memory.ready_at("peer-b", picked, &policy);
        for t in &expected_unique {
            prop_assert!(picked_ready <= memory.ready_at("peer-b", t, &policy));
        }

        // After advancing past backoff_cap_ms, all transports are ready again.
        let after_cap = base_now.saturating_add(policy.backoff_cap_ms);
        let recovered = memory.plan("peer-b", &policy, after_cap);
        prop_assert_eq!(recovered, expected_unique);
    }

    #[test]
    fn backoff_is_monotonic_clamped_and_overflow_safe(
        base_ms in 0u64..=10_000,
        cap_offset in 0u64..=100_000,
        fail_at in prop::num::u64::ANY,
        steps in 1usize..=40,
    ) {
        let cap_ms = base_ms.saturating_add(cap_offset);
        let policy = FallbackPolicy {
            order: vec!["wss".to_owned()],
            probe_deadline_ms: 500,
            total_budget_ms: 2_000,
            max_probes: 4,
            memory_ttl_ms: 10_000,
            backoff_base_ms: base_ms,
            backoff_cap_ms: cap_ms,
        };
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0u64;
        for _ in 0..steps {
            memory.remember_failure("peer-c", "wss", fail_at);
            let ready = memory.ready_at("peer-c", "wss", &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= fail_at.saturating_add(cap_ms));
            prev_ready = ready;
        }
        // Success clears failure history and resets ready_at to 0.
        memory.remember_success("peer-c", "wss", fail_at);
        prop_assert_eq!(memory.ready_at("peer-c", "wss", &policy), 0);
    }

    #[test]
    fn failure_of_unrelated_transport_preserves_remembered_good(
        t_good in transport_name(),
        t_other in transport_name(),
        now in 0u64..=100_000,
    ) {
        prop_assume!(t_good != t_other);
        let policy = FallbackPolicy {
            order: vec![t_good.clone(), t_other.clone()],
            probe_deadline_ms: 500,
            total_budget_ms: 2_000,
            max_probes: 4,
            memory_ttl_ms: 10_000,
            backoff_base_ms: 100,
            backoff_cap_ms: 5_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-d", &t_good, now);
        memory.remember_failure("peer-d", &t_other, now);
        prop_assert_eq!(memory.fresh_success("peer-d", &policy, now), Some(t_good.as_str()));

        // Failing the remembered transport itself forgets it.
        memory.remember_failure("peer-d", &t_good, now);
        prop_assert_eq!(memory.fresh_success("peer-d", &policy, now), None);
    }

    #[test]
    fn negotiation_respects_budget_max_probes_and_one_time_fallback(
        mut policy in arb_policy(),
        start_now in 0u64..=500_000,
        step_ms in 0u64..=2_000,
    ) {
        // Ensure at least two distinct transports so fallback can extend the plan.
        policy.order.push("iroh-direct".to_owned());
        policy.order.push("wss".to_owned());
        let remembered = policy.order[0].clone();

        let mut memory = PeerMemory::new();
        memory.remember_success("peer-e", &remembered, start_now);

        let mut neg = Negotiation::start("peer-e", &policy, &memory, start_now);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(neg.plan(), &[remembered.clone()]);

        let budget_end = start_now.saturating_add(policy.total_budget_ms);
        let mut now = start_now;
        let mut seen_probes = Vec::new();
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);
            seen_probes.push(probe.transport.clone());
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
            now = now.saturating_add(step_ms);
        }

        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= policy.max_probes);
        prop_assert_eq!(seen_probes.len(), neg.probes());
        // The first probe was the remembered transport and is never retried in the same negotiation.
        if let Some((first, rest)) = seen_probes.split_first() {
            prop_assert_eq!(first, &remembered);
            prop_assert!(!rest.contains(first));
        }
    }

    #[test]
    fn negotiation_stops_immediately_on_connect_or_zero_limits(
        policy in arb_policy(),
        now in 0u64..=100_000,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-f", &policy, &memory, now);
        if let Some(probe) = neg.next_probe(now) {
            let expected = probe.transport.clone();
            neg.report(&probe, ProbeResult::Connected, now, &mut memory);
            prop_assert_eq!(neg.state(), &NegotiationState::Connected(expected.clone()));
            prop_assert_eq!(neg.next_probe(now), None);
            prop_assert_eq!(memory.fresh_success("peer-f", &policy, now), Some(expected.as_str()));
        }

        // Empty order or max_probes == 0 starts Exhausted.
        let mut empty_policy = policy.clone();
        empty_policy.order.clear();
        let mut empty_neg = Negotiation::start("peer-f", &empty_policy, &memory, now);
        prop_assert_eq!(empty_neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(empty_neg.next_probe(now), None);

        let mut zero_probe_policy = policy;
        zero_probe_policy.max_probes = 0;
        let mut zero_neg = Negotiation::start("peer-f", &zero_probe_policy, &memory, now);
        prop_assert_eq!(zero_neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(zero_neg.next_probe(now), None);
    }
}
