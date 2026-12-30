//! Property-based audit suite for `id_sync::transport_negotiation`.
//!
//! Verifies deduplicated policy ordering and fresh-success TTL boundaries,
//! exponential per-transport failure backoff capping and all-backed-off
//! soonest-ready fallback, and negotiation probe/budget/deadline enforcement
//! (Refs #23083, #4406).

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn make_policy(
    order: Vec<String>,
    probe_deadline_ms: u64,
    total_budget_ms: u64,
    max_probes: usize,
    memory_ttl_ms: u64,
    backoff_base_ms: u64,
    backoff_cap_ms: u64,
) -> FallbackPolicy {
    FallbackPolicy {
        order,
        probe_deadline_ms,
        total_budget_ms,
        max_probes,
        memory_ttl_ms,
        backoff_base_ms,
        backoff_cap_ms,
    }
}

proptest! {
    #[test]
    fn prop_fresh_success_ttl_and_deduplicated_policy_plan(
        memory_ttl_ms in 1u64..10_000,
        t_success in 0u64..100_000,
        elapsed in 0u64..20_000,
    ) {
        let policy = make_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
                "iroh-direct".to_owned(),
                "wss".to_owned(),
            ],
            1_000,
            5_000,
            4,
            memory_ttl_ms,
            500,
            8_000,
        );
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-1", "wss", t_success);

        let now = t_success.saturating_add(elapsed);
        let plan = memory.plan("peer-1", &policy, now);
        if elapsed <= memory_ttl_ms {
            prop_assert_eq!(memory.fresh_success("peer-1", &policy, now), Some("wss"));
            prop_assert_eq!(plan, vec!["wss".to_owned()]);
        } else {
            prop_assert_eq!(memory.fresh_success("peer-1", &policy, now), None);
            prop_assert_eq!(
                plan,
                vec![
                    "iroh-direct".to_owned(),
                    "iroh-relay".to_owned(),
                    "wss".to_owned(),
                ]
            );
        }
    }

    #[test]
    fn prop_exponential_backoff_capping_and_all_backed_off_fallback(
        backoff_base_ms in 100u64..2_000,
        cap_mult in 1u64..32,
        failures_a in 1u32..=12,
        failures_b in 1u32..=12,
        t_fail in 1_000u64..50_000,
    ) {
        let backoff_cap_ms = backoff_base_ms.saturating_mul(cap_mult);
        let policy = make_policy(
            vec!["t-a".to_owned(), "t-b".to_owned()],
            1_000,
            5_000,
            3,
            60_000,
            backoff_base_ms,
            backoff_cap_ms,
        );
        let mut memory = PeerMemory::new();
        for _ in 0..failures_a {
            memory.remember_failure("peer-2", "t-a", t_fail);
        }
        for _ in 0..failures_b {
            memory.remember_failure("peer-2", "t-b", t_fail);
        }

        let exp_a = t_fail.saturating_add(
            backoff_base_ms
                .saturating_mul(1u64 << failures_a.saturating_sub(1).min(32))
                .min(backoff_cap_ms),
        );
        let exp_b = t_fail.saturating_add(
            backoff_base_ms
                .saturating_mul(1u64 << failures_b.saturating_sub(1).min(32))
                .min(backoff_cap_ms),
        );
        prop_assert_eq!(memory.ready_at("peer-2", "t-a", &policy), exp_a);
        prop_assert_eq!(memory.ready_at("peer-2", "t-b", &policy), exp_b);

        // When all transports are backing off, plan must still return the single soonest-ready one.
        let plan = memory.plan("peer-2", &policy, t_fail);
        prop_assert_eq!(plan.len(), 1);
        let expected_soonest = if exp_a <= exp_b { "t-a" } else { "t-b" };
        prop_assert_eq!(plan[0].as_str(), expected_soonest);

        // Recording a success clears that transport's backoff immediately.
        memory.remember_success("peer-2", "t-a", t_fail + 1);
        prop_assert_eq!(memory.ready_at("peer-2", "t-a", &policy), 0);
    }

    #[test]
    fn prop_negotiation_budget_probe_cap_and_late_connection_fallback(
        probe_deadline_ms in 50u64..1_000,
        total_budget_ms in 50u64..3_000,
        max_probes in 1usize..=5,
        start_t in 0u64..10_000,
        late_delta in 1u64..500,
    ) {
        let policy = make_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
                "https-long-poll".to_owned(),
            ],
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            60_000,
            1_000,
            8_000,
        );
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-3", "wss", start_t);

        let mut neg = Negotiation::start("peer-3", &policy, &memory, start_t);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);

        let first_opt = neg.next_probe(start_t);
        let Some(first) = first_opt else {
            return Err(TestCaseError::fail("expected initial probe for remembered transport"));
        };
        let budget_end = start_t.saturating_add(total_budget_ms);
        prop_assert_eq!(first.transport.as_str(), "wss");
        prop_assert_eq!(
            first.deadline,
            start_t.saturating_add(probe_deadline_ms).min(budget_end)
        );

        // Reporting Connected past the probe deadline counts as failure and triggers fallback once.
        let late_t = first.deadline.saturating_add(late_delta);
        neg.report(&first, ProbeResult::Connected, late_t, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-3", &policy, late_t), None);

        // Subsequent probes must respect max_probes and total_budget_ms and end in Exhausted.
        let mut cursor = start_t.saturating_add(1);
        while let Some(probe) = neg.next_probe(cursor) {
            prop_assert!(cursor < budget_end);
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(neg.probes() <= max_probes);
            cursor = cursor.saturating_add(1);
            neg.report(&probe, ProbeResult::Failed, cursor, &mut memory);
        }
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= max_probes);
    }
}
