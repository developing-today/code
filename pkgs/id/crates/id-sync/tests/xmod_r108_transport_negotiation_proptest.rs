//! Property-based tests for `id_sync::transport_negotiation` (Run 108).
//!
//! Covers `PeerMemory` plan deduplication and fresh-success fast-path/expiry,
//! exponential backoff monotonicity/capping and soonest-ready fallback when all
//! transports are backing off, and `Negotiation` probe/budget/deadline bounds.
//!
//! Refs #4406, #23083

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(
            prop_oneof![
                Just("iroh-direct".to_owned()),
                Just("iroh-relay".to_owned()),
                Just("wss".to_owned()),
                Just("https-long-poll".to_owned()),
                Just("sse".to_owned()),
            ],
            1..=8,
        ),
        10_u64..=2_000,
        10_u64..=10_000,
        1_usize..=8,
        100_u64..=60_000,
        10_u64..=1_000,
        1_000_u64..=60_000,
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
    /// `PeerMemory::plan` deduplicates policy transports, pins to a fresh
    /// remembered success within `memory_ttl_ms`, and falls back to the full
    /// deduplicated policy once TTL expires or the transport fails.
    #[test]
    fn prop_peer_memory_plan_dedup_and_fresh_success(
        policy in arb_policy(),
        peer in "[a-z0-9_-]{1,12}",
        t0 in 0_u64..=1_000_000,
        within_ttl_frac in 0_u64..=100,
    ) {
        let mut memory = PeerMemory::new();
        let initial_plan = memory.plan(&peer, &policy, t0);

        // No duplicate transports in plan.
        for (i, t) in initial_plan.iter().enumerate() {
            prop_assert!(!initial_plan[..i].contains(t));
        }
        prop_assert!(!initial_plan.is_empty());

        let chosen = initial_plan[initial_plan.len() - 1].clone();
        memory.remember_success(&peer, &chosen, t0);

        let delta = policy.memory_ttl_ms.saturating_mul(within_ttl_frac) / 100;
        let t_fresh = t0.saturating_add(delta);
        prop_assert_eq!(memory.fresh_success(&peer, &policy, t_fresh), Some(chosen.as_str()));
        prop_assert_eq!(memory.plan(&peer, &policy, t_fresh), vec![chosen.clone()]);

        let t_expired = t0.saturating_add(policy.memory_ttl_ms).saturating_add(1);
        prop_assert_eq!(memory.fresh_success(&peer, &policy, t_expired), None);
        prop_assert_eq!(memory.plan(&peer, &policy, t_expired), initial_plan);
    }

    /// Consecutive failures produce monotonically non-decreasing `ready_at`
    /// timestamps bounded by `at + backoff_cap_ms`, and when all transports are
    /// backing off, `plan` still returns a single soonest-ready transport.
    #[test]
    fn prop_backoff_monotonic_cap_and_soonest_ready_fallback(
        policy in arb_policy(),
        peer in "[a-z0-9_-]{1,12}",
        now in 1_000_u64..=1_000_000,
        failure_count in 1_u32..=12,
    ) {
        let mut memory = PeerMemory::new();
        let first = policy.order[0].clone();
        let mut prev_ready = 0_u64;

        for _ in 0..failure_count {
            memory.remember_failure(&peer, &first, now);
            let ready = memory.ready_at(&peer, &first, &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= now.saturating_add(policy.backoff_cap_ms));
            prev_ready = ready;
        }

        // Fail every transport in policy at `now` so all are backing off.
        for t in &policy.order {
            memory.remember_failure(&peer, t, now);
        }
        let plan = memory.plan(&peer, &policy, now);
        prop_assert_eq!(plan.len(), 1);
        let min_ready = policy
            .order
            .iter()
            .map(|t| memory.ready_at(&peer, t, &policy))
            .min()
            .unwrap_or(0);
        prop_assert_eq!(memory.ready_at(&peer, &plan[0], &policy), min_ready);
    }

    /// `Negotiation` respects `max_probes`, caps every probe deadline by the
    /// total budget, treats late `Connected` reports as failures, and transitions
    /// to `Connected` on timely connection.
    #[test]
    fn prop_negotiation_bounds_and_late_connect_handling(
        policy in arb_policy(),
        peer in "[a-z0-9_-]{1,12}",
        start_ms in 0_u64..=1_000_000,
        late_by in 1_u64..=500,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start(&peer, &policy, &memory, start_ms);
        let budget_end = start_ms.saturating_add(policy.total_budget_ms);

        let mut issued = 0_usize;
        while let Some(probe) = neg.next_probe(start_ms) {
            issued += 1;
            prop_assert!(issued <= policy.max_probes);
            prop_assert!(probe.deadline <= budget_end);
            // Report a late Connected (after probe.deadline) -> must count as failure.
            neg.report(
                &probe,
                ProbeResult::Connected,
                probe.deadline.saturating_add(late_by),
                &mut memory,
            );
            prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        }
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg.probes(), issued);
        prop_assert!(issued <= policy.max_probes);

        // Fresh negotiation with timely connection succeeds immediately.
        let mut clean_mem = PeerMemory::new();
        let mut ok_neg = Negotiation::start(&peer, &policy, &clean_mem, start_ms);
        let Some(first_probe) = ok_neg.next_probe(start_ms) else {
            return Err(TestCaseError::fail("expected at least one probe for non-empty policy"));
        };
        ok_neg.report(
            &first_probe,
            ProbeResult::Connected,
            first_probe.deadline,
            &mut clean_mem,
        );
        prop_assert_eq!(
            ok_neg.state(),
            &NegotiationState::Connected(first_probe.transport.clone())
        );
        prop_assert_eq!(
            clean_mem.fresh_success(&peer, &policy, first_probe.deadline),
            Some(first_probe.transport.as_str())
        );
    }
}
