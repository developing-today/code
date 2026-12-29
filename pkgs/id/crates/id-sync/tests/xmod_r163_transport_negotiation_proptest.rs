//! Property-based tests for `transport_negotiation` (Refs #23083).
//!
//! Covers policy deduplication, fresh-success single-transport planning and TTL
//! expiration, exponential per-transport backoff with cap and non-stranding
//! fallback, negotiation probe/time budget enforcement, and late-connection
//! failure semantics.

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

fn transport_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("iroh-direct".to_owned()),
        Just("iroh-relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-long-poll".to_owned()),
        Just("sse".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_deduplicates_policy_order_and_preserves_preference(
        order in prop::collection::vec(transport_name(), 0..10),
        now in any::<u64>(),
    ) {
        let policy = make_policy(order.clone(), 1_000, 5_000, 5, 60_000, 500, 8_000);
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-1", &policy, now);

        let mut expected = Vec::new();
        for name in &order {
            if !expected.contains(name) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_is_tried_alone_until_ttl_or_policy_removal(
        t0 in 0u64..100_000,
        ttl in 0u64..50_000,
        delta in 0u64..100_000,
    ) {
        let policy = make_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            1_000,
            5_000,
            3,
            ttl,
            500,
            8_000,
        );
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", "wss", t0);

        let now = t0 + delta;
        if delta <= ttl {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), Some("wss"));
            prop_assert_eq!(memory.plan("peer-a", &policy, now), vec!["wss".to_owned()]);
        } else {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), None);
            prop_assert_eq!(
                memory.plan("peer-a", &policy, now),
                vec![
                    "iroh-direct".to_owned(),
                    "iroh-relay".to_owned(),
                    "wss".to_owned(),
                ]
            );
        }

        // Removing the remembered transport from policy invalidates fresh_success immediately.
        let reduced = make_policy(
            vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()],
            1_000,
            5_000,
            3,
            ttl,
            500,
            8_000,
        );
        prop_assert_eq!(memory.fresh_success("peer-a", &reduced, t0), None);
        prop_assert_eq!(
            memory.plan("peer-a", &reduced, t0),
            vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()]
        );
    }

    #[test]
    fn exponential_backoff_doubles_caps_never_strands_and_clears_on_success(
        t0 in 0u64..100_000,
        base in 1u64..5_000,
        cap_mult in 1u64..64,
        failures in 1u32..40,
    ) {
        let cap = base.saturating_mul(cap_mult);
        let policy = make_policy(
            vec!["iroh-direct".to_owned(), "wss".to_owned()],
            1_000,
            5_000,
            3,
            60_000,
            base,
            cap,
        );
        let mut memory = PeerMemory::new();
        for _ in 0..failures {
            memory.remember_failure("peer-a", "iroh-direct", t0);
        }

        let shift = failures.saturating_sub(1).min(32);
        let expected_backoff = base.saturating_mul(1_u64 << shift).min(cap);
        prop_assert_eq!(
            memory.ready_at("peer-a", "iroh-direct", &policy),
            t0.saturating_add(expected_backoff)
        );

        // Fail the second transport too: plan must never be empty while policy.order is non-empty.
        memory.remember_failure("peer-a", "wss", t0);
        let plan_during = memory.plan("peer-a", &policy, t0);
        prop_assert_eq!(plan_during.len(), 1);

        // Success clears backoff back to 0.
        memory.remember_success("peer-a", "iroh-direct", t0 + 1);
        prop_assert_eq!(memory.ready_at("peer-a", "iroh-direct", &policy), 0);
    }

    #[test]
    fn negotiation_respects_max_probes_total_budget_and_probe_deadlines(
        started in 0u64..100_000,
        probe_deadline_ms in 1u64..2_000,
        total_budget_ms in 1u64..10_000,
        max_probes in 0usize..6,
        step_ms in 1u64..1_500,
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
            500,
            8_000,
        );
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-b", &policy, &memory, started);
        let budget_end = started.saturating_add(total_budget_ms);

        if max_probes == 0 {
            prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(neg.next_probe(started), None);
            prop_assert_eq!(neg.probes(), 0);
            return Ok(());
        }

        let mut now = started;
        let mut count = 0usize;
        while let Some(probe) = neg.next_probe(now) {
            count += 1;
            prop_assert!(count <= max_probes);
            prop_assert!(now < budget_end);
            prop_assert_eq!(
                probe.deadline,
                now.saturating_add(probe_deadline_ms).min(budget_end)
            );
            now = now.saturating_add(step_ms);
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert_eq!(neg.probes(), count);
        prop_assert!(neg.probes() <= max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
    }

    #[test]
    fn late_connection_counts_as_failure_and_triggers_single_fallback(
        started in 0u64..50_000,
        probe_deadline_ms in 10u64..1_000,
        late_extra in 1u64..500,
    ) {
        let total_budget_ms = probe_deadline_ms + late_extra + 1_000;
        let policy = make_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            probe_deadline_ms,
            total_budget_ms,
            3,
            60_000,
            1_000,
            8_000,
        );
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-c", "wss", started);

        let mut neg = Negotiation::start("peer-c", &policy, &memory, started);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);

        let Some(first) = neg.next_probe(started) else {
            prop_assert!(false, "expected initial probe");
            return Ok(());
        };
        prop_assert_eq!(first.transport.as_str(), "wss");

        let late_now = first.deadline + late_extra;
        neg.report(&first, ProbeResult::Connected, late_now, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-c", &policy, late_now), None);
        prop_assert!(memory.ready_at("peer-c", "wss", &policy) > late_now);

        let Some(second) = neg.next_probe(late_now) else {
            prop_assert!(false, "expected fallback probe");
            return Ok(());
        };
        prop_assert_eq!(second.transport.as_str(), "iroh-direct");
        neg.report(&second, ProbeResult::Connected, second.deadline, &mut memory);
        prop_assert_eq!(
            neg.state(),
            &NegotiationState::Connected("iroh-direct".to_owned())
        );
        prop_assert_eq!(
            memory.fresh_success("peer-c", &policy, second.deadline),
            Some("iroh-direct")
        );
    }
}
