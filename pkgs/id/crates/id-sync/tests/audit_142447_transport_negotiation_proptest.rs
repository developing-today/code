//! Property-based tests for [`id_sync::transport_negotiation`] (IDEA-0217, refs #23083).
//!
//! Covers deduplication and policy membership of plans, TTL freshness boundaries,
//! monotone capped backoff and success clearing, non-stranding fallback when every
//! transport is backing off, negotiation probe/time budget bounds, late connection
//! rejection, and saturating arithmetic near `u64::MAX`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

const TRANSPORTS: [&str; 5] = ["iroh-direct", "iroh-relay", "wss", "https-long-poll", "sse"];

fn arb_transport() -> impl Strategy<Value = String> {
    prop::sample::select(TRANSPORTS.to_vec()).prop_map(str::to_owned)
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(arb_transport(), 0..=8),
        0_u64..=10_000,
        0_u64..=20_000,
        0_usize..=8,
        0_u64..=60_000,
        0_u64..=5_000,
        0_u64..=30_000,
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
                    backoff_cap_ms,
                }
            },
        )
}

proptest! {
    #[test]
    fn plan_never_contains_duplicates_and_respects_policy(
        policy in arb_policy(),
        now in 0_u64..=100_000,
        remember_idx in prop::option::of(0_usize..5),
        remember_at in 0_u64..=100_000,
    ) {
        let mut memory = PeerMemory::new();
        if let Some(idx) = remember_idx {
            memory.remember_success("peer-a", TRANSPORTS[idx], remember_at);
        }

        let plan = memory.plan("peer-a", &policy, now);
        let unique: BTreeSet<&str> = plan.iter().map(String::as_str).collect();
        prop_assert_eq!(unique.len(), plan.len(), "plan must not duplicate transports");

        for entry in &plan {
            prop_assert!(
                policy.order.contains(entry),
                "planned transport must belong to policy.order"
            );
        }

        prop_assert_eq!(
            plan.is_empty(),
            policy.order.is_empty(),
            "plan is empty iff policy.order is empty"
        );

        if let Some(fresh) = memory.fresh_success("peer-a", &policy, now) {
            prop_assert_eq!(plan, vec![fresh.to_owned()]);
        }
    }

    #[test]
    fn fresh_success_ttl_boundary_and_policy_membership(
        policy in arb_policy(),
        transport in arb_transport(),
        at in 0_u64..=50_000,
        delta in 0_u64..=70_000,
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", &transport, at);
        let now = at.saturating_add(delta);

        let expected = (now.saturating_sub(at) <= policy.memory_ttl_ms
            && policy.order.contains(&transport))
        .then_some(transport.as_str());
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), expected);
    }

    #[test]
    fn backoff_is_monotone_capped_and_cleared_by_success(
        policy in arb_policy(),
        transport in arb_transport(),
        now in 0_u64..=50_000,
        failures in 1_usize..=12,
    ) {
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for _ in 0..failures {
            memory.remember_failure("peer-a", &transport, now);
            let ready = memory.ready_at("peer-a", &transport, &policy);
            prop_assert!(ready >= prev_ready, "backoff ready_at must not shrink");
            prop_assert!(
                ready <= now.saturating_add(policy.backoff_cap_ms),
                "backoff ready_at must respect backoff_cap_ms"
            );
            prev_ready = ready;
        }

        memory.remember_success("peer-a", &transport, now.saturating_add(1));
        prop_assert_eq!(memory.ready_at("peer-a", &transport, &policy), 0);
    }

    #[test]
    fn all_backing_off_never_strands_non_empty_policy(
        mut policy in arb_policy(),
        now in 0_u64..=10_000,
    ) {
        if policy.order.is_empty() {
            policy.order.push(TRANSPORTS[0].to_owned());
        }
        policy.backoff_base_ms = policy.backoff_base_ms.max(10);
        policy.backoff_cap_ms = policy.backoff_cap_ms.max(policy.backoff_base_ms);

        let mut memory = PeerMemory::new();
        for transport in &policy.order {
            memory.remember_failure("peer-a", transport, now);
        }

        let plan = memory.plan("peer-a", &policy, now);
        prop_assert_eq!(plan.len(), 1, "must return single soonest-ready transport");

        let chosen_ready = memory.ready_at("peer-a", &plan[0], &policy);
        for transport in &policy.order {
            prop_assert!(
                chosen_ready <= memory.ready_at("peer-a", transport, &policy),
                "chosen transport must have minimum ready_at"
            );
        }
    }

    #[test]
    fn negotiation_probes_and_deadlines_are_bounded(
        policy in arb_policy(),
        started in 0_u64..=50_000,
        steps in prop::collection::vec((0_u64..=5_000, prop::bool::ANY), 0..=12),
    ) {
        let mut memory = PeerMemory::new();
        let mut negotiation = Negotiation::start("peer-a", &policy, &memory, started);
        let budget_end = started.saturating_add(policy.total_budget_ms);
        let mut now = started;

        for (advance, connected) in steps {
            let Some(probe) = negotiation.next_probe(now) else {
                prop_assert!(
                    !matches!(negotiation.state(), NegotiationState::Probing),
                    "next_probe returning None must leave Probing"
                );
                break;
            };
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(negotiation.probes() <= policy.max_probes);

            now = now.saturating_add(advance);
            let result = if connected {
                ProbeResult::Connected
            } else {
                ProbeResult::Failed
            };
            negotiation.report(&probe, result, now, &mut memory);
            if matches!(negotiation.state(), NegotiationState::Connected(_)) {
                prop_assert_eq!(negotiation.next_probe(now), None);
                break;
            }
        }

        prop_assert!(negotiation.probes() <= policy.max_probes);
    }

    #[test]
    fn late_connection_is_treated_as_failure_and_never_remembered(
        mut policy in arb_policy(),
        transport in arb_transport(),
        started in 0_u64..=50_000,
        late_by in 1_u64..=5_000,
    ) {
        policy.order = vec![transport.clone()];
        policy.max_probes = policy.max_probes.max(1);
        policy.total_budget_ms = policy.total_budget_ms.max(100);
        policy.probe_deadline_ms = policy.probe_deadline_ms.max(50);

        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", &transport, started);
        let mut negotiation = Negotiation::start("peer-a", &policy, &memory, started);

        let probe = negotiation.next_probe(started).unwrap();
        let late_at = probe.deadline.saturating_add(late_by);
        if late_at > probe.deadline {
            negotiation.report(&probe, ProbeResult::Connected, late_at, &mut memory);
            prop_assert_eq!(negotiation.state(), &NegotiationState::Probing);
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, late_at), None);
            prop_assert!(memory.ready_at("peer-a", &transport, &policy) >= late_at);
        }
    }

    #[test]
    fn negotiation_handles_extreme_u64_timestamps_without_panic(
        policy in arb_policy(),
        offset in 0_u64..=100,
        transport in arb_transport(),
    ) {
        let now = u64::MAX.saturating_sub(offset);
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-max", &transport, now);
        let _ = memory.fresh_success("peer-max", &policy, u64::MAX);
        memory.remember_failure("peer-max", &transport, now);
        let _ = memory.ready_at("peer-max", &transport, &policy);
        let mut negotiation = Negotiation::start("peer-max", &policy, &memory, now);
        if let Some(probe) = negotiation.next_probe(now) {
            negotiation.report(&probe, ProbeResult::Connected, u64::MAX, &mut memory);
        }
        let _ = negotiation.next_probe(u64::MAX);
    }
}
