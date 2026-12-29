#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::transport_negotiation` (Refs #23083, #4406, #25105).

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

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(transport_name(), 0..8),
        0u64..10_000,
        0u64..30_000,
        0usize..8,
        0u64..120_000,
        1u64..5_000,
        1u64..60_000,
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
    #[test]
    fn plan_deduplicates_and_preserves_first_seen_order_on_fresh_memory(
        policy in arb_policy(),
        now in 0u64..1_000_000,
    ) {
        let memory = PeerMemory::new();
        let plan = memory.plan("peer-a", &policy, now);

        let mut expected = Vec::new();
        let mut seen = BTreeSet::new();
        for name in &policy.order {
            if seen.insert(name.clone()) {
                expected.push(name.clone());
            }
        }
        prop_assert_eq!(plan, expected);
    }

    #[test]
    fn fresh_success_returns_single_transport_plan_within_ttl_and_expires_after(
        mut policy in arb_policy(),
        recorded_at in 0u64..500_000,
        delta_within in 0u64..120_000,
        extra_past in 1u64..10_000,
    ) {
        if policy.order.is_empty() {
            policy.order.push("wss".to_owned());
        }
        let chosen = policy.order[0].clone();
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", &chosen, recorded_at);

        let within = recorded_at.saturating_add(delta_within.min(policy.memory_ttl_ms));
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, within), Some(chosen.as_str()));
        prop_assert_eq!(memory.plan("peer-a", &policy, within), vec![chosen.clone()]);

        if let Some(after_ttl) = recorded_at
            .checked_add(policy.memory_ttl_ms)
            .and_then(|t| t.checked_add(extra_past))
        {
            prop_assert_eq!(memory.fresh_success("peer-a", &policy, after_ttl), None);
        }

        // Transport not listed in policy is never returned as fresh_success.
        memory.remember_success("peer-a", "unlisted-transport", recorded_at);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, recorded_at), None);
    }

    #[test]
    fn backoff_doubles_monotonically_and_clamps_to_cap_without_overflow(
        base in 1u64..10_000,
        cap_offset in 0u64..100_000,
        fail_count in 1usize..40,
        at in prop_oneof![0u64..1_000_000, Just(u64::MAX - 10), Just(u64::MAX)],
    ) {
        let cap = base.saturating_add(cap_offset);
        let policy = FallbackPolicy {
            order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms: base,
            backoff_cap_ms: cap,
        };

        let mut memory = PeerMemory::new();
        let mut prev_ready = 0u64;
        for step in 1..=fail_count {
            memory.remember_failure("peer-a", "iroh-direct", at);
            let ready = memory.ready_at("peer-a", "iroh-direct", &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= at.saturating_add(cap));
            let shift = (step as u32).saturating_sub(1).min(32);
            let expected_backoff = base.saturating_mul(1u64 << shift).min(cap);
            prop_assert_eq!(ready, at.saturating_add(expected_backoff));
            prev_ready = ready;
        }

        // A subsequent success clears the failure backoff completely.
        memory.remember_success("peer-a", "iroh-direct", at);
        prop_assert_eq!(memory.ready_at("peer-a", "iroh-direct", &policy), 0);
    }

    #[test]
    fn all_backing_off_plan_still_returns_single_soonest_ready_transport(
        fail_times in prop::collection::vec(100u64..50_000, 1..5),
        base in 1_000u64..10_000,
    ) {
        let names = ["iroh-direct", "iroh-relay", "wss", "https-long-poll", "sse"];
        let active: Vec<String> = names[..fail_times.len()]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let policy = FallbackPolicy {
            order: active.clone(),
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms: base,
            backoff_cap_ms: base.saturating_mul(8),
        };

        let mut memory = PeerMemory::new();
        let mut max_fail_time = 0u64;
        for (name, t) in active.iter().zip(fail_times.iter().copied()) {
            memory.remember_failure("peer-a", name, t);
            max_fail_time = max_fail_time.max(t);
        }

        // At max_fail_time, check if every transport is still backing off.
        let min_ready = active
            .iter()
            .map(|n| memory.ready_at("peer-a", n, &policy))
            .min()
            .unwrap();
        if min_ready > max_fail_time {
            let plan = memory.plan("peer-a", &policy, max_fail_time);
            prop_assert_eq!(plan.len(), 1);
            let chosen_ready = memory.ready_at("peer-a", &plan[0], &policy);
            prop_assert_eq!(chosen_ready, min_ready);
        }
    }

    #[test]
    fn negotiation_respects_probe_cap_budget_and_late_connected_semantics(
        policy in arb_policy(),
        start_at in 0u64..100_000,
        outcomes in prop::collection::vec((any::<bool>(), 0u64..15_000), 1..10),
    ) {
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-a", &policy, &memory, start_at);
        let budget_end = start_at.saturating_add(policy.total_budget_ms);

        if policy.order.is_empty() || policy.max_probes == 0 {
            prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(neg.next_probe(start_at), None);
            return Ok(());
        }

        let mut now = start_at;
        for (want_connect, step_ms) in outcomes {
            let Some(probe) = neg.next_probe(now) else {
                break;
            };
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);

            now = now.saturating_add(step_ms);
            let res = if want_connect {
                ProbeResult::Connected
            } else {
                ProbeResult::Failed
            };
            neg.report(&probe, res, now, &mut memory);

            if want_connect && now <= probe.deadline {
                prop_assert_eq!(neg.state(), &NegotiationState::Connected(probe.transport.clone()));
                prop_assert_eq!(neg.next_probe(now), None);
                break;
            }
        }

        prop_assert!(neg.probes() <= policy.max_probes);
    }

    #[test]
    fn remembered_transport_failure_expands_fallback_plan_once(
        start_at in 1_000u64..100_000,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            probe_deadline_ms: 2_000,
            total_budget_ms: 10_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 5_000,
            backoff_cap_ms: 20_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", "wss", start_at);

        let mut neg = Negotiation::start("peer-a", &policy, &memory, start_at);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);

        let first = neg.next_probe(start_at).unwrap();
        prop_assert_eq!(first.transport.as_str(), "wss");
        neg.report(&first, ProbeResult::Failed, start_at + 100, &mut memory);

        // Remembered transport is forgotten and fallback policy order is appended once.
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, start_at + 100), None);
        prop_assert_eq!(
            neg.plan(),
            &["wss".to_owned(), "iroh-direct".to_owned(), "iroh-relay".to_owned()]
        );

        let second = neg.next_probe(start_at + 100).unwrap();
        prop_assert_eq!(second.transport.as_str(), "iroh-direct");
    }
}
