//! Property-based integration tests for `id_sync::transport_negotiation` (Refs #23083).

use std::collections::HashSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("iroh-direct".to_owned()),
        Just("iroh-relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-long-poll".to_owned()),
        Just("sse".to_owned()),
    ]
}

fn policy_strategy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(transport_name_strategy(), 1..8),
        100_u64..=5_000,
        100_u64..=15_000,
        1_usize..=8,
        500_u64..=60_000,
        100_u64..=2_000,
        2_000_u64..=30_000,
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

fn unique_order(order: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in order {
        if seen.insert(item.clone()) {
            out.push(item.clone());
        }
    }
    out
}

proptest! {
    #[test]
    fn fresh_memory_plan_deduplicates_preserving_first_occurrence(
        policy in policy_strategy(),
        now in 0_u64..100_000,
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);
        prop_assert_eq!(plan, unique_order(&policy.order));
    }

    #[test]
    fn fresh_success_is_tried_alone_within_ttl_and_when_in_policy(
        policy in policy_strategy(),
        t0 in 0_u64..50_000,
        elapsed in 0_u64..=120_000,
    ) {
        let chosen = policy.order[0].clone();
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-b", &chosen, t0);

        let now = t0.saturating_add(elapsed);
        if elapsed <= policy.memory_ttl_ms {
            prop_assert_eq!(memory.fresh_success("peer-b", &policy, now), Some(chosen.as_str()));
            prop_assert_eq!(memory.plan("peer-b", &policy, now), vec![chosen.clone()]);
        } else {
            prop_assert_eq!(memory.fresh_success("peer-b", &policy, now), None);
            prop_assert_eq!(memory.plan("peer-b", &policy, now), unique_order(&policy.order));
        }

        // Removing the remembered transport from policy disables reuse immediately.
        let mut pruned = policy;
        pruned.order.retain(|item| item != &chosen);
        prop_assert_eq!(memory.fresh_success("peer-b", &pruned, t0), None);
    }

    #[test]
    fn exponential_backoff_doubles_caps_and_clears_on_success(
        base_ms in 1_u64..=2_000,
        cap_mult in 1_u64..=32,
        failures in 1_u32..=12,
        now in 0_u64..100_000,
    ) {
        let cap_ms = base_ms.saturating_mul(cap_mult);
        let policy = FallbackPolicy {
            order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: base_ms,
            backoff_cap_ms: cap_ms,
        };
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for step in 1..=failures {
            memory.remember_failure("peer-c", "iroh-direct", now);
            let ready = memory.ready_at("peer-c", "iroh-direct", &policy);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = base_ms.saturating_mul(1_u64 << shift).min(cap_ms);
            prop_assert_eq!(ready, now.saturating_add(expected_backoff));
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= now.saturating_add(cap_ms));
            prev_ready = ready;
        }

        memory.remember_success("peer-c", "iroh-direct", now.saturating_add(1));
        prop_assert_eq!(memory.ready_at("peer-c", "iroh-direct", &policy), 0);
    }

    #[test]
    fn all_backing_off_returns_single_soonest_ready_transport(
        policy in policy_strategy(),
        fail_offsets in prop::collection::vec(0_u64..50, 5),
    ) {
        let unique = unique_order(&policy.order);
        let mut memory = PeerMemory::new();
        let base_t = 10_000_u64;
        for (idx, transport) in unique.iter().enumerate() {
            let offset = fail_offsets[idx % fail_offsets.len()];
            memory.remember_failure("peer-d", transport, base_t + offset);
        }
        let check_now = base_t;
        let all_backed_off = unique
            .iter()
            .all(|t| memory.ready_at("peer-d", t, &policy) > check_now);
        prop_assume!(all_backed_off);

        let plan = memory.plan("peer-d", &policy, check_now);
        prop_assert_eq!(plan.len(), 1);
        let picked_ready = memory.ready_at("peer-d", &plan[0], &policy);
        for transport in &unique {
            prop_assert!(picked_ready <= memory.ready_at("peer-d", transport, &policy));
        }
    }

    #[test]
    fn negotiation_bounds_probes_and_caps_deadlines_by_budget(
        policy in policy_strategy(),
        start_now in 0_u64..50_000,
        step_ms in 1_u64..=3_000,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-e", &policy, &memory, start_now);
        let budget_end = start_now.saturating_add(policy.total_budget_ms);
        let mut now = start_now;
        let mut issued = 0_usize;

        while let Some(probe) = neg.next_probe(now) {
            issued += 1;
            prop_assert!(issued <= policy.max_probes);
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            now = now.saturating_add(step_ms);
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert_eq!(neg.probes(), issued);
        prop_assert!(neg.probes() <= policy.max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
    }

    #[test]
    fn late_connection_counts_as_failure_and_expands_fallback_once(
        probe_deadline_ms in 100_u64..=2_000,
        late_by in 1_u64..=500,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            probe_deadline_ms,
            total_budget_ms: probe_deadline_ms.saturating_mul(5),
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-f", "wss", 0);

        let mut neg = Negotiation::start("peer-f", &policy, &memory, 10);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);
        let Some(first) = neg.next_probe(10) else {
            return Err(TestCaseError::fail("expected first probe"));
        };
        prop_assert_eq!(&first.transport, "wss");

        let late_now = first.deadline.saturating_add(late_by);
        neg.report(&first, ProbeResult::Connected, late_now, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-f", &policy, late_now), None);
        prop_assert!(memory.ready_at("peer-f", "wss", &policy) > late_now);

        // Fallback plan includes remaining transports without repeating "wss".
        prop_assert_eq!(
            neg.plan(),
            &[
                "wss".to_owned(),
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned()
            ]
        );
    }
}
