#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::transport_negotiation` (Refs #23083).

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("direct".to_owned()),
        Just("relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-lp".to_owned()),
        Just("sse".to_owned()),
    ]
}

fn policy_strategy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(transport_name(), 1..=8),
        1_u64..5_000,
        1_u64..20_000,
        1_usize..=8,
        0_u64..60_000,
        1_u64..5_000,
        1_u64..60_000,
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
                    backoff_cap_ms: backoff_cap_ms.max(backoff_base_ms),
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn empty_memory_plan_deduplicates_and_preserves_first_seen_order(
        policy in policy_strategy(),
        now in 0_u64..1_000_000,
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);

        let mut expected: Vec<String> = Vec::new();
        for name in &policy.order {
            if !expected.contains(name) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_pins_single_transport_until_ttl_expires(
        policy in policy_strategy(),
        t_success in 0_u64..500_000,
        dt_within in 0_u64..=60_000,
        dt_past in 1_u64..=60_000,
    ) {
        let chosen = policy.order[0].clone();
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", &chosen, t_success);

        let within_now = t_success.saturating_add(dt_within.min(policy.memory_ttl_ms));
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, within_now), Some(chosen.as_str()));
        prop_assert_eq!(memory.plan("peer-a", &policy, within_now), vec![chosen.clone()]);

        // Unrelated peer is completely unaffected.
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, within_now), None);

        let expired_now = t_success
            .saturating_add(policy.memory_ttl_ms)
            .saturating_add(dt_past);
        if expired_now.saturating_sub(t_success) > policy.memory_ttl_ms {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, expired_now), None);
        }
    }

    #[test]
    fn consecutive_failures_double_backoff_up_to_cap_without_overflow(
        backoff_base_ms in 1_u64..10_000,
        cap_mult in 1_u64..1_000,
        fail_count in 1_u32..40,
        fail_at in prop_oneof![0_u64..1_000_000, Just(u64::MAX - 10), Just(u64::MAX)],
    ) {
        let backoff_cap_ms = backoff_base_ms.saturating_mul(cap_mult);
        let policy = FallbackPolicy {
            order: vec!["direct".to_owned(), "relay".to_owned()],
            probe_deadline_ms: 500,
            total_budget_ms: 2_000,
            max_probes: 4,
            memory_ttl_ms: 10_000,
            backoff_base_ms,
            backoff_cap_ms,
        };
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for step in 1..=fail_count {
            memory.remember_failure("peer-x", "direct", fail_at);
            let ready = memory.ready_at("peer-x", "direct", &policy);
            prop_assert!(ready >= prev_ready);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = backoff_base_ms
                .saturating_mul(1_u64 << shift)
                .min(backoff_cap_ms);
            prop_assert_eq!(ready, fail_at.saturating_add(expected_backoff));
            prev_ready = ready;
        }
        // Success resets failure state completely.
        memory.remember_success("peer-x", "direct", fail_at);
        prop_assert_eq!(memory.ready_at("peer-x", "direct", &policy), 0);
    }

    #[test]
    fn all_transports_backing_off_returns_single_soonest_ready(
        t_direct in 100_u64..500,
        t_relay in 100_u64..500,
        t_wss in 100_u64..500,
    ) {
        let policy = FallbackPolicy {
            order: vec!["direct".to_owned(), "relay".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 500,
            total_budget_ms: 5_000,
            max_probes: 5,
            memory_ttl_ms: 10_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 10_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_failure("peer-z", "direct", t_direct);
        memory.remember_failure("peer-z", "relay", t_relay);
        memory.remember_failure("peer-z", "wss", t_wss);

        let now = t_direct.max(t_relay).max(t_wss);
        let plan = memory.plan("peer-z", &policy, now);
        prop_assert_eq!(plan.len(), 1);

        let chosen_ready = memory.ready_at("peer-z", &plan[0], &policy);
        for t in &policy.order {
            prop_assert!(chosen_ready <= memory.ready_at("peer-z", t, &policy));
        }
    }

    #[test]
    fn negotiation_respects_budget_max_probes_and_late_connection_failure(
        policy in policy_strategy(),
        start_now in 0_u64..500_000,
        late_extra in 1_u64..1_000,
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-n", &policy, &memory, start_now);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);

        let budget_end = start_now.saturating_add(policy.total_budget_ms);
        let mut now = start_now;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);

            // Reporting Connected strictly after deadline must count as failure.
            let late_now = probe.deadline.saturating_add(late_extra);
            neg.report(&probe, ProbeResult::Connected, late_now, &mut memory);
            prop_assert_ne!(neg.state(), &NegotiationState::Connected(probe.transport.clone()));
            now = now.saturating_add(1);
        }

        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= policy.max_probes);
        prop_assert_eq!(neg.next_probe(now), None);
    }

    #[test]
    fn remembered_transport_failure_triggers_single_fallback_expansion(
        start_now in 1_000_u64..100_000,
    ) {
        let policy = FallbackPolicy {
            order: vec!["direct".to_owned(), "relay".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 500,
            total_budget_ms: 5_000,
            max_probes: 5,
            memory_ttl_ms: 10_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 10_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-fb", "relay", start_now);

        let mut neg = Negotiation::start("peer-fb", &policy, &memory, start_now);
        prop_assert_eq!(neg.plan(), &["relay".to_owned()]);

        let first = neg.next_probe(start_now).unwrap();
        prop_assert_eq!(first.transport.as_str(), "relay");
        neg.report(&first, ProbeResult::Failed, start_now + 100, &mut memory);

        // Fallback expands once with remaining policy transports, excluding failed "relay".
        prop_assert_eq!(
            neg.plan(),
            &["relay".to_owned(), "direct".to_owned(), "wss".to_owned()]
        );

        let second = neg.next_probe(start_now + 100).unwrap();
        prop_assert_eq!(second.transport.as_str(), "direct");
        neg.report(&second, ProbeResult::Connected, second.deadline, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Connected("direct".to_owned()));
        prop_assert_eq!(
            memory.fresh_success("peer-fb", &policy, second.deadline),
            Some("direct")
        );
    }

    #[test]
    fn empty_policy_or_zero_max_probes_starts_exhausted(
        empty_order in any::<bool>(),
        now in 0_u64..100_000,
    ) {
        let policy = FallbackPolicy {
            order: if empty_order {
                Vec::new()
            } else {
                vec!["direct".to_owned()]
            },
            probe_deadline_ms: 500,
            total_budget_ms: 2_000,
            max_probes: if empty_order { 3 } else { 0 },
            memory_ttl_ms: 10_000,
            backoff_base_ms: 500,
            backoff_cap_ms: 5_000,
        };
        let memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-empty", &policy, &memory, now);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert_eq!(neg.probes(), 0);
        prop_assert_eq!(neg.next_probe(now), None);
    }
}
