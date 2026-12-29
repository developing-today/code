//! Property-based tests for `id_sync::transport_negotiation` policy planning,
//! per-peer success memory, backoff progression, and probe budget enforcement.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec("[a-z0-9-]{1,10}", 1..7),
        100_u64..4_000_u64,
        500_u64..20_000_u64,
        1_usize..6_usize,
        1_000_u64..120_000_u64,
        100_u64..2_000_u64,
        2_000_u64..60_000_u64,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_deduplicates_order_and_stays_non_empty_when_all_transports_back_off(
        policy in arb_policy(),
        now in 1_000_u64..500_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        let initial_plan = memory.plan("peer-1", &policy, now);
        prop_assert!(!initial_plan.is_empty());

        let mut expected = Vec::new();
        for transport in &policy.order {
            if !expected.contains(transport) {
                expected.push(transport.clone());
            }
        }
        prop_assert_eq!(initial_plan, expected.clone());

        // Even if every transport just failed, plan still returns at least one soonest-ready transport.
        for transport in &expected {
            memory.remember_failure("peer-1", transport, now);
        }
        let backed_off_plan = memory.plan("peer-1", &policy, now);
        prop_assert!(!backed_off_plan.is_empty());
        for t in &backed_off_plan {
            prop_assert!(expected.contains(t));
        }
    }

    #[test]
    fn fresh_success_collapses_plan_to_winner_and_clears_backoff(
        policy in arb_policy(),
        t0 in 1_000_u64..500_000_u64,
        elapsed_frac in 0_u64..100_u64,
    ) {
        if let Some(winner) = policy.order.first() {
            let mut memory = PeerMemory::new();
            memory.remember_failure("peer-2", winner, t0);
            prop_assert!(memory.ready_at("peer-2", winner, &policy) >= t0);

            let t_success = t0.saturating_add(10);
            memory.remember_success("peer-2", winner, t_success);
            prop_assert_eq!(memory.ready_at("peer-2", winner, &policy), 0);

            let within_ttl = t_success.saturating_add(
                policy.memory_ttl_ms.saturating_mul(elapsed_frac) / 101,
            );
            prop_assert_eq!(
                memory.fresh_success("peer-2", &policy, within_ttl),
                Some(winner.as_str())
            );
            prop_assert_eq!(
                memory.plan("peer-2", &policy, within_ttl),
                vec![winner.clone()]
            );
        }
    }

    #[test]
    fn negotiation_respects_max_probes_and_rejects_late_connected_reports(
        policy in arb_policy(),
        t0 in 1_000_u64..500_000_u64,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-3", &policy, &memory, t0);

        // On-time Connected transitions immediately to Connected(transport).
        if let Some(probe) = neg.next_probe(t0) {
            prop_assert!(neg.probes() <= policy.max_probes);
            neg.report(&probe, ProbeResult::Connected, probe.deadline, &mut memory);
            prop_assert_eq!(neg.state(), &NegotiationState::Connected(probe.transport));
        }

        // Late Connected (after probe.deadline) must NOT transition to Connected.
        let mut memory2 = PeerMemory::new();
        let mut neg2 = Negotiation::start("peer-4", &policy, &memory2, t0);
        let mut now = t0;
        let mut issued = 0_usize;
        while let Some(probe) = neg2.next_probe(now) {
            issued += 1;
            prop_assert!(issued <= policy.max_probes);
            let late_now = probe.deadline.saturating_add(1);
            neg2.report(&probe, ProbeResult::Connected, late_now, &mut memory2);
            prop_assert!(!matches!(neg2.state(), NegotiationState::Connected(_)));
            now = late_now;
        }
        prop_assert!(neg2.probes() <= policy.max_probes);
    }
}
