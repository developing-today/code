//! Property-based tests for `id_sync::transport_negotiation`:
//! `PeerMemory` plan deduplication, fresh-success TTL boundaries, exponential
//! backoff capping and clearing, `Negotiation` probe/time-budget bounds,
//! late-connection fallback, and `u64::MAX` saturating arithmetic safety.

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

const TRANSPORTS: [&str; 5] = [
    "iroh-direct",
    "iroh-relay",
    "wss",
    "https-long-poll",
    "sse",
];

fn transport_name(idx: usize) -> String {
    TRANSPORTS
        .get(idx % TRANSPORTS.len())
        .copied()
        .unwrap_or("wss")
        .to_owned()
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(0_usize..5_usize, 1..=8),
        1_u64..=10_000_u64,
        1_u64..=30_000_u64,
        1_usize..=8_usize,
        0_u64..=120_000_u64,
        1_u64..=5_000_u64,
        1_u64..=60_000_u64,
    )
        .prop_map(
            |(order_idx, probe_ms, total_ms, max_probes, ttl_ms, base_ms, cap_raw)| {
                let order = order_idx.into_iter().map(transport_name).collect();
                let cap_ms = cap_raw.max(base_ms);
                FallbackPolicy {
                    order,
                    probe_deadline_ms: probe_ms,
                    total_budget_ms: total_ms,
                    max_probes,
                    memory_ttl_ms: ttl_ms,
                    backoff_base_ms: base_ms,
                    backoff_cap_ms: cap_ms,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_deduplicates_and_never_strands_nonempty_policy(
        policy in arb_policy(),
        failures in prop::collection::vec((0_usize..5_usize, 0_u64..=50_000_u64), 0..=16),
        now in 0_u64..=60_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        for (idx, at) in failures {
            memory.remember_failure("peer-a", &transport_name(idx), at);
        }

        let plan = memory.plan("peer-a", &policy, now);
        prop_assert!(!plan.is_empty());

        let unique: BTreeSet<&String> = plan.iter().collect();
        prop_assert_eq!(unique.len(), plan.len());
        for transport in &plan {
            prop_assert!(policy.order.contains(transport));
        }

        // If every transport is backing off, plan must contain exactly the single
        // soonest-ready transport (tie-broken by first appearance in policy.order).
        let any_ready = policy
            .order
            .iter()
            .any(|t| memory.ready_at("peer-a", t, &policy) <= now);
        if !any_ready {
            prop_assert_eq!(plan.len(), 1);
            let min_ready = policy
                .order
                .iter()
                .map(|t| memory.ready_at("peer-a", t, &policy))
                .min()
                .unwrap_or(0);
            if let Some(chosen) = plan.first() {
                prop_assert_eq!(memory.ready_at("peer-a", chosen, &policy), min_ready);
            }
        }
    }

    #[test]
    fn fresh_success_respects_ttl_boundary_and_policy_membership(
        policy in arb_policy(),
        t0 in 0_u64..=1_000_000_u64,
        delta in 0_u64..=200_000_u64,
    ) {
        let Some(chosen) = policy.order.first().cloned() else {
            return Err(TestCaseError::fail("policy.order unexpectedly empty"));
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-ttl", &chosen, t0);

        let now = t0.saturating_add(delta);
        if delta <= policy.memory_ttl_ms {
            prop_assert_eq!(
                memory.fresh_success("peer-ttl", &policy, now),
                Some(chosen.as_str())
            );
            prop_assert_eq!(memory.plan("peer-ttl", &policy, now), vec![chosen.clone()]);
        } else {
            prop_assert_eq!(memory.fresh_success("peer-ttl", &policy, now), None);
        }

        // A transport not in policy.order is never returned as a fresh success.
        memory.remember_success("peer-ttl", "removed-transport", t0);
        prop_assert_eq!(memory.fresh_success("peer-ttl", &policy, t0), None);
    }

    #[test]
    fn exponential_backoff_is_monotonic_capped_and_cleared_on_success(
        policy in arb_policy(),
        fail_count in 1_u32..=20_u32,
        at in 0_u64..=100_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for step in 1..=fail_count {
            memory.remember_failure("peer-bo", "wss", at);
            let ready = memory.ready_at("peer-bo", "wss", &policy);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = policy
                .backoff_base_ms
                .saturating_mul(1_u64 << shift)
                .min(policy.backoff_cap_ms);
            prop_assert_eq!(ready, at.saturating_add(expected_backoff));
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= at.saturating_add(policy.backoff_cap_ms));
            prev_ready = ready;
        }

        // Other peers remain completely unaffected.
        prop_assert_eq!(memory.ready_at("peer-other", "wss", &policy), 0);

        // Recording a success clears the backoff immediately.
        memory.remember_success("peer-bo", "wss", at.saturating_add(1));
        prop_assert_eq!(memory.ready_at("peer-bo", "wss", &policy), 0);
    }

    #[test]
    fn negotiation_bounds_probes_deadlines_and_terminal_states(
        policy in arb_policy(),
        started in 0_u64..=100_000_u64,
        step_deltas in prop::collection::vec(0_u64..=5_000_u64, 1..=12),
        connect_on in prop::option::of(0_usize..10_usize),
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-neg", &policy, &memory, started);
        let budget_end = started.saturating_add(policy.total_budget_ms);
        let mut now = started;

        for (step, delta) in step_deltas.into_iter().enumerate() {
            now = now.saturating_add(delta);
            let Some(probe) = neg.next_probe(now) else {
                break;
            };
            prop_assert!(probe.deadline >= now);
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);

            let result = if connect_on == Some(step) {
                ProbeResult::Connected
            } else {
                ProbeResult::Failed
            };
            neg.report(&probe, result, now, &mut memory);
            if matches!(neg.state(), NegotiationState::Connected(_)) {
                prop_assert_eq!(neg.next_probe(now), None);
                break;
            }
        }

        prop_assert!(neg.probes() <= policy.max_probes);
        if matches!(
            neg.state(),
            NegotiationState::Connected(_) | NegotiationState::Exhausted
        ) {
            prop_assert_eq!(neg.next_probe(now), None);
        }
    }

    #[test]
    fn late_connected_report_counts_as_failure_and_falls_back_once(
        probe_ms in 10_u64..=5_000_u64,
        extra_budget in 50_u64..=10_000_u64,
        started in 0_u64..=50_000_u64,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            probe_deadline_ms: probe_ms,
            total_budget_ms: probe_ms.saturating_add(extra_budget),
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 500,
            backoff_cap_ms: 4_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-late", "wss", started);

        let mut neg = Negotiation::start("peer-late", &policy, &memory, started);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);

        let Some(first) = neg.next_probe(started) else {
            return Err(TestCaseError::fail("expected first probe"));
        };
        prop_assert_eq!(first.transport.as_str(), "wss");

        let late_now = first.deadline.saturating_add(1);
        neg.report(&first, ProbeResult::Connected, late_now, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-late", &policy, late_now), None);
        prop_assert!(memory.ready_at("peer-late", "wss", &policy) > late_now);

        // Fallback plan must include the other transports without repeating "wss".
        prop_assert_eq!(
            neg.plan(),
            &[
                "wss".to_owned(),
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned()
            ]
        );
    }

    #[test]
    fn boundary_empty_zero_and_u64_max_inputs_never_panic(
        base_ms in 0_u64..=10_000_u64,
        cap_ms in 0_u64..=10_000_u64,
    ) {
        let empty_policy = FallbackPolicy {
            order: Vec::new(),
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 3,
            memory_ttl_ms: 1_000,
            backoff_base_ms: base_ms,
            backoff_cap_ms: cap_ms,
        };
        let mut memory = PeerMemory::new();
        let mut neg_empty = Negotiation::start("peer-b", &empty_policy, &memory, u64::MAX);
        prop_assert_eq!(neg_empty.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg_empty.next_probe(u64::MAX), None);

        let zero_probes_policy = FallbackPolicy {
            order: vec!["wss".to_owned()],
            probe_deadline_ms: u64::MAX,
            total_budget_ms: u64::MAX,
            max_probes: 0,
            memory_ttl_ms: u64::MAX,
            backoff_base_ms: u64::MAX,
            backoff_cap_ms: u64::MAX,
        };
        memory.remember_failure("peer-b", "wss", u64::MAX);
        prop_assert_eq!(memory.ready_at("peer-b", "wss", &zero_probes_policy), u64::MAX);
        let mut neg_zero = Negotiation::start("peer-b", &zero_probes_policy, &memory, u64::MAX);
        prop_assert_eq!(neg_zero.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg_zero.next_probe(u64::MAX), None);
    }
}
