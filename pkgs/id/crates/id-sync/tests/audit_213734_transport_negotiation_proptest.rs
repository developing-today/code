#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_transport_name() -> impl Strategy<Value = String> {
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
        prop::collection::vec(arb_transport_name(), 0..=8),
        1_u64..=10_000,
        1_u64..=60_000,
        0_usize..=8,
        0_u64..=120_000,
        0_u64..=5_000,
        0_u64..=60_000,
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
                backoff_cap_ms,
            },
        )
}

fn dedup_order(order: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in order {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

proptest! {
    #[test]
    fn plan_deduplicates_order_and_never_strands_non_empty_policy(
        policy in arb_policy(),
        failures in prop::collection::vec((arb_transport_name(), 0_u64..=10_000), 0..=12),
        now in 0_u64..=100_000,
    ) {
        let mut memory = PeerMemory::new();
        for (transport, at) in failures {
            memory.remember_failure("peer-a", &transport, at);
        }

        let plan = memory.plan("peer-a", &policy, now);
        let ordered = dedup_order(&policy.order);

        if ordered.is_empty() {
            prop_assert!(plan.is_empty());
        } else {
            prop_assert!(!plan.is_empty());
            // No duplicate transports in plan.
            let unique = dedup_order(&plan);
            prop_assert_eq!(plan.len(), unique.len());
            for t in &plan {
                prop_assert!(ordered.contains(t));
            }

            let ready: Vec<String> = ordered
                .iter()
                .filter(|t| memory.ready_at("peer-a", t, &policy) <= now)
                .cloned()
                .collect();
            if !ready.is_empty() {
                prop_assert_eq!(plan, ready);
            } else {
                prop_assert_eq!(plan.len(), 1);
                let min_ready = ordered
                    .iter()
                    .map(|t| memory.ready_at("peer-a", t, &policy))
                    .min()
                    .unwrap();
                prop_assert_eq!(memory.ready_at("peer-a", &plan[0], &policy), min_ready);
            }
        }
    }

    #[test]
    fn fresh_success_respects_ttl_policy_membership_and_failure_invalidation(
        policy in arb_policy(),
        transport in arb_transport_name(),
        t0 in 0_u64..=1_000_000,
        elapsed in 0_u64..=200_000,
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_failure("peer-a", &transport, t0.saturating_sub(10));
        memory.remember_success("peer-a", &transport, t0);
        prop_assert_eq!(memory.ready_at("peer-a", &transport, &policy), 0);

        let now = t0.saturating_add(elapsed);
        let in_policy = policy.order.iter().any(|t| t == &transport);
        let expected_fresh = in_policy && (now.saturating_sub(t0) <= policy.memory_ttl_ms);

        let fresh = memory.fresh_success("peer-a", &policy, now);
        prop_assert_eq!(fresh.is_some(), expected_fresh);
        if expected_fresh {
            prop_assert_eq!(fresh, Some(transport.as_str()));
            prop_assert_eq!(memory.plan("peer-a", &policy, now), vec![transport.clone()]);
        }

        memory.remember_failure("peer-a", &transport, now);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, now), None);
    }

    #[test]
    fn backoff_doubles_monotonically_and_respects_cap_without_overflow(
        backoff_base_ms in any::<u64>(),
        backoff_cap_ms in any::<u64>(),
        now in any::<u64>(),
        count in 1_u32..=40,
    ) {
        let policy = FallbackPolicy {
            order: vec!["wss".to_owned()],
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms,
            backoff_cap_ms,
        };
        let mut memory = PeerMemory::new();
        let mut prev_ready = 0_u64;
        for step in 1..=count {
            memory.remember_failure("peer-a", "wss", now);
            let ready = memory.ready_at("peer-a", "wss", &policy);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = backoff_base_ms
                .saturating_mul(1_u64 << shift)
                .min(backoff_cap_ms);
            prop_assert_eq!(ready, now.saturating_add(expected_backoff));
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= now.saturating_add(backoff_cap_ms));
            prev_ready = ready;
        }
    }

    #[test]
    fn negotiation_respects_max_probes_and_total_budget_deadlines(
        policy in arb_policy(),
        start in 0_u64..=10_000_000,
        steps in prop::collection::vec((0_u64..=10_000, any::<bool>()), 0..=12),
    ) {
        let mut memory = PeerMemory::new();
        let mut negotiation = Negotiation::start("peer-a", &policy, &memory, start);

        if policy.order.is_empty() || policy.max_probes == 0 {
            prop_assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(negotiation.next_probe(start), None);
            return Ok(());
        }

        let budget_end = start.saturating_add(policy.total_budget_ms);
        let mut now = start;
        for (dt, connected) in steps {
            now = now.saturating_add(dt);
            match negotiation.next_probe(now) {
                Some(probe) => {
                    let expected_deadline = now
                        .saturating_add(policy.probe_deadline_ms)
                        .min(budget_end);
                    prop_assert_eq!(probe.deadline, expected_deadline);
                    prop_assert!(negotiation.probes() <= policy.max_probes);
                    let res = if connected {
                        ProbeResult::Connected
                    } else {
                        ProbeResult::Failed
                    };
                    negotiation.report(&probe, res, now, &mut memory);
                }
                None => {
                    prop_assert_ne!(negotiation.state(), &NegotiationState::Probing);
                    break;
                }
            }
        }
        prop_assert!(negotiation.probes() <= policy.max_probes);
        if negotiation.state() != &NegotiationState::Probing {
            prop_assert_eq!(negotiation.next_probe(now), None);
        }
    }

    #[test]
    fn late_connection_falls_back_and_timely_connection_remembers_success(
        start in 0_u64..=1_000_000,
        probe_deadline_ms in 100_u64..=5_000,
        extra_budget_ms in 100_u64..=5_000,
        lateness in 1_u64..=500,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ],
            probe_deadline_ms,
            total_budget_ms: probe_deadline_ms.saturating_add(extra_budget_ms),
            max_probes: 3,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        };
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", "wss", start);

        let mut negotiation = Negotiation::start("peer-a", &policy, &memory, start);
        let first = negotiation.next_probe(start).unwrap();
        prop_assert_eq!(first.transport.as_str(), "wss");

        let late_now = first.deadline.saturating_add(lateness);
        negotiation.report(&first, ProbeResult::Connected, late_now, &mut memory);
        prop_assert_eq!(negotiation.state(), &NegotiationState::Probing);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, late_now), None);

        if late_now < start.saturating_add(policy.total_budget_ms) {
            let fallback = negotiation.next_probe(late_now).unwrap();
            prop_assert_ne!(fallback.transport.as_str(), "wss");
            negotiation.report(&fallback, ProbeResult::Connected, fallback.deadline, &mut memory);
            prop_assert_eq!(
                negotiation.state(),
                &NegotiationState::Connected(fallback.transport.clone())
            );
            prop_assert_eq!(
                memory.fresh_success("peer-a", &policy, fallback.deadline),
                Some(fallback.transport.as_str())
            );
        }
    }

    #[test]
    fn peer_memory_isolates_distinct_peers(
        policy in arb_policy(),
        t1 in arb_transport_name(),
        t2 in arb_transport_name(),
        now in 0_u64..=100_000,
    ) {
        let mut memory = PeerMemory::new();
        let baseline_plan = memory.plan("peer-b", &policy, now);

        memory.remember_success("peer-a", &t1, now);
        memory.remember_failure("peer-a", &t2, now);

        prop_assert_eq!(memory.fresh_success("peer-b", &policy, now), None);
        prop_assert_eq!(memory.ready_at("peer-b", &t2, &policy), 0);
        prop_assert_eq!(memory.plan("peer-b", &policy, now), baseline_plan);
    }
}
