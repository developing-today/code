//! Property-based audit suite for `id_sync::transport_negotiation` (Run 71, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name() -> impl Strategy<Value = String> {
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
        prop::collection::vec(transport_name(), 0..=8),
        1_u64..=10_000_u64,
        1_u64..=30_000_u64,
        0_usize..=8_usize,
        0_u64..=120_000_u64,
        1_u64..=5_000_u64,
        1_u64..=60_000_u64,
    )
        .prop_map(
            |(order, probe_deadline_ms, total_budget_ms, max_probes, memory_ttl_ms, base, cap)| {
                let backoff_cap_ms = cap.max(base);
                FallbackPolicy {
                    order,
                    probe_deadline_ms,
                    total_budget_ms,
                    max_probes,
                    memory_ttl_ms,
                    backoff_base_ms: base,
                    backoff_cap_ms,
                }
            },
        )
}

proptest! {
    /// For a fresh peer with empty memory, `PeerMemory::plan` deduplicates `policy.order`
    /// while preserving first-occurrence order.
    #[test]
    fn policy_plan_deduplicates_and_preserves_order_for_fresh_peer(
        policy in policy_strategy(),
        now in any::<u64>(),
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-1", &policy, now);

        let mut expected = Vec::new();
        let mut seen = BTreeSet::new();
        for name in &policy.order {
            if seen.insert(name.as_str()) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    /// A listed remembered success is tried alone while `now.saturating_sub(at) <= memory_ttl_ms`,
    /// goes stale strictly past that boundary, and is immediately forgotten upon failure.
    #[test]
    fn fresh_success_ttl_boundary_and_failure_invalidation(
        policy in policy_strategy(),
        transport in transport_name(),
        at in 0_u64..=1_000_000_u64,
        within_delta in 0_u64..=120_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-x", &transport, at);

        let delta = within_delta.min(policy.memory_ttl_ms);
        let fresh_now = at.saturating_add(delta);
        let mut policy = policy;
        if !policy.order.contains(&transport) {
            prop_assert_eq!(memory.fresh_success("peer-x", &policy, fresh_now), None);
            prop_assert_eq!(
                memory.plan("peer-x", &policy, fresh_now),
                PeerMemory::new().plan("peer-x", &policy, fresh_now)
            );
            policy.order.push(transport.clone());
        }
        prop_assert_eq!(
            memory.fresh_success("peer-x", &policy, fresh_now),
            Some(transport.as_str())
        );
        prop_assert_eq!(
            memory.plan("peer-x", &policy, fresh_now),
            vec![transport.clone()]
        );

        // Strictly past TTL (when representable in u64), success is stale.
        if let Some(stale_now) = at
            .checked_add(policy.memory_ttl_ms)
            .and_then(|end| end.checked_add(1))
        {
            prop_assert_eq!(memory.fresh_success("peer-x", &policy, stale_now), None);
        }

        // Failure of the remembered transport clears last_good immediately.
        memory.remember_failure("peer-x", &transport, fresh_now);
        prop_assert_eq!(memory.fresh_success("peer-x", &policy, fresh_now), None);
    }

    /// Exponential backoff is monotonic, bounded by `backoff_cap_ms` (without overflow near
    /// `u64::MAX`), cleared by `remember_success`, and never strands a peer when every
    /// transport in a non-empty policy is backing off.
    #[test]
    fn exponential_backoff_is_monotonic_capped_and_never_strands_peer(
        policy in policy_strategy(),
        at in any::<u64>(),
        failures in 1_u32..=40_u32,
    ) {
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for _ in 0..failures {
            memory.remember_failure("peer-b", "wss", at);
            let ready = memory.ready_at("peer-b", "wss", &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= at.saturating_add(policy.backoff_cap_ms));
            prev_ready = ready;
        }

        // A success clears the backoff completely.
        memory.remember_success("peer-b", "wss", at);
        prop_assert_eq!(memory.ready_at("peer-b", "wss", &policy), 0);

        // When every transport in a non-empty policy fails at `t = 1_000`, `plan` at `t = 1_000`
        // still returns exactly one soonest-ready transport (never empty).
        if !policy.order.is_empty() {
            let mut mem2 = PeerMemory::new();
            for (idx, t) in policy.order.iter().enumerate() {
                mem2.remember_failure("peer-c", t, 1_000_u64.saturating_add(idx as u64));
            }
            let plan = mem2.plan("peer-c", &policy, 1_000);
            prop_assert!(!plan.is_empty());
        }
    }

    /// `Negotiation` never exceeds `max_probes`, caps every probe deadline by both
    /// `probe_deadline_ms` and `started + total_budget_ms`, stops after `Connected` or
    /// `Exhausted`, and falls back from a failed remembered transport at most once.
    #[test]
    fn negotiation_respects_max_probes_and_total_budget_and_fallback(
        policy in policy_strategy(),
        remembered in proptest::option::of(transport_name()),
        started in 0_u64..=1_000_000_u64,
        step_ms in 0_u64..=5_000_u64,
        succeed_on in proptest::option::of(0_usize..=10_usize),
    ) {
        let mut memory = PeerMemory::new();
        if let Some(ref good) = remembered {
            memory.remember_success("peer-n", good, started);
        }

        let mut negotiation = Negotiation::start("peer-n", &policy, &memory, started);
        let budget_end = started.saturating_add(policy.total_budget_ms);

        if negotiation.plan().is_empty() || policy.max_probes == 0 {
            prop_assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(negotiation.next_probe(started), None);
        } else {
            let mut now = started;
            let mut step = 0_usize;
            let mut tried = BTreeSet::new();
            while let Some(probe) = negotiation.next_probe(now) {
                prop_assert!(tried.insert(probe.transport.clone()));
                prop_assert!(probe.deadline <= budget_end);
                prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
                prop_assert!(negotiation.probes() <= policy.max_probes);

                now = now.saturating_add(step_ms);
                let res = if succeed_on == Some(step) {
                    ProbeResult::Connected
                } else {
                    ProbeResult::Failed
                };
                negotiation.report(&probe, res, now, &mut memory);
                if res == ProbeResult::Connected && now <= probe.deadline {
                    prop_assert_eq!(
                        negotiation.state(),
                        &NegotiationState::Connected(probe.transport)
                    );
                    prop_assert_eq!(negotiation.next_probe(now), None);
                    break;
                }
                // Even a successful connection after the deadline counts as a failure.
                prop_assert_eq!(negotiation.state(), &NegotiationState::Probing);
                prop_assert_eq!(memory.fresh_success("peer-n", &policy, now), None);
                step += 1;
            }
            prop_assert!(negotiation.probes() <= policy.max_probes);
            prop_assert!(matches!(
                negotiation.state(),
                NegotiationState::Connected(_) | NegotiationState::Exhausted
            ));
        }
    }
}
