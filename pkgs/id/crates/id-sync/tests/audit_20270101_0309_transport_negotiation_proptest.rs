#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::transport_negotiation`].

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;
use std::collections::HashSet;

fn arb_transport_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("iroh-direct".to_owned()),
        Just("iroh-relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-long-poll".to_owned()),
        Just("sse".to_owned()),
    ]
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(arb_transport_name(), 0..=8),
        1u64..=10_000,
        1u64..=50_000,
        0usize..=8,
        0u64..=100_000,
        1u64..=5_000,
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
    fn plan_deduplicates_and_preserves_first_seen_order(
        policy in arb_policy(),
        now in any::<u64>(),
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);

        let mut expected = Vec::new();
        let mut seen = HashSet::new();
        for name in &policy.order {
            if seen.insert(name.clone()) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_ttl_boundary_and_policy_membership(
        policy in arb_policy(),
        remembered in arb_transport_name(),
        at in 0u64..=(u64::MAX / 2),
        dt in 0u64..=200_000,
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-b", &remembered, at);
        let now = at.saturating_add(dt);

        let in_policy = policy.order.iter().any(|t| t == &remembered);
        let fresh = memory.fresh_success("peer-b", &policy, now);

        if in_policy && now.saturating_sub(at) <= policy.memory_ttl_ms {
            prop_assert_eq!(fresh, Some(remembered.as_str()));
            prop_assert_eq!(memory.plan("peer-b", &policy, now), vec![remembered]);
        } else {
            prop_assert_eq!(fresh, None);
        }
    }

    #[test]
    fn exponential_backoff_doubles_caps_and_clears_on_success(
        base_ms in 1u64..=10_000,
        cap_extra in 0u64..=1_000_000,
        at in 0u64..=(u64::MAX - 2_000_000),
        failures in 1u32..=40,
    ) {
        let cap_ms = base_ms.saturating_add(cap_extra);
        let policy = FallbackPolicy {
            order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 30_000,
            backoff_base_ms: base_ms,
            backoff_cap_ms: cap_ms,
        };
        let mut memory = PeerMemory::new();
        for _ in 0..failures {
            memory.remember_failure("peer-c", "iroh-direct", at);
        }
        let shift = failures.saturating_sub(1).min(32);
        let expected_backoff = base_ms.saturating_mul(1u64 << shift).min(cap_ms);
        prop_assert_eq!(
            memory.ready_at("peer-c", "iroh-direct", &policy),
            at.saturating_add(expected_backoff)
        );

        memory.remember_success("peer-c", "iroh-direct", at.saturating_add(1));
        prop_assert_eq!(memory.ready_at("peer-c", "iroh-direct", &policy), 0);
    }

    #[test]
    fn all_backing_off_never_strands_nonempty_policy(
        mut policy in arb_policy(),
        now in 0u64..=1_000_000,
    ) {
        prop_assume!(!policy.order.is_empty());
        policy.backoff_base_ms = policy.backoff_base_ms.max(10);
        policy.backoff_cap_ms = policy.backoff_cap_ms.max(policy.backoff_base_ms);

        let mut memory = PeerMemory::new();
        for name in &policy.order {
            memory.remember_failure("peer-d", name, now);
        }

        let plan = memory.plan("peer-d", &policy, now);
        prop_assert_eq!(plan.len(), 1);
        let chosen_ready = memory.ready_at("peer-d", &plan[0], &policy);
        for name in &policy.order {
            prop_assert!(chosen_ready <= memory.ready_at("peer-d", name, &policy));
        }
    }

    #[test]
    fn negotiation_respects_max_probes_and_total_budget(
        policy in arb_policy(),
        started in 0u64..=(u64::MAX / 2),
        step_ms in 0u64..=2_000,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-e", &policy, &memory, started);
        let budget_end = started.saturating_add(policy.total_budget_ms);
        let mut now = started;

        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);
            now = now.saturating_add(step_ms);
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert!(neg.probes() <= policy.max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg.next_probe(now), None);
    }

    #[test]
    fn late_connection_counts_as_failure_and_triggers_fallback(
        started in 0u64..=1_000_000,
        probe_deadline_ms in 10u64..=2_000,
    ) {
        let policy = FallbackPolicy {
            order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
            probe_deadline_ms,
            total_budget_ms: probe_deadline_ms.saturating_mul(5),
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 500,
            backoff_cap_ms: 4_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-f", "wss", started);

        let mut neg = Negotiation::start("peer-f", &policy, &memory, started);
        let first = neg.next_probe(started).expect("first probe");
        prop_assert_eq!(first.transport.as_str(), "wss");

        let late = first.deadline.saturating_add(1);
        neg.report(&first, ProbeResult::Connected, late, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-f", &policy, late), None);
        prop_assert!(memory.ready_at("peer-f", "wss", &policy) > late);

        let second = neg.next_probe(late).expect("fallback probe");
        prop_assert_eq!(second.transport.as_str(), "iroh-direct");
    }
}
