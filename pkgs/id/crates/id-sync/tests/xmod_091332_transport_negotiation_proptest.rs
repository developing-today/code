//! Property-based and boundary tests for `id_sync::transport_negotiation`.
//!
//! Covers policy deduplication, per-peer success memory TTL and policy membership,
//! exponential capped backoff saturation, bounded negotiation probe budgets and
//! deadlines, and single-shot fallback after remembered-transport or late-connection
//! failures (Refs #23083).

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

const TRANSPORT_POOL: [&str; 6] = [
    "iroh-direct",
    "iroh-relay",
    "wss",
    "https-long-poll",
    "sse",
    "quic-direct",
];

fn transport_name_strategy() -> impl Strategy<Value = String> {
    (0usize..TRANSPORT_POOL.len()).prop_map(|idx| String::from(TRANSPORT_POOL[idx]))
}

fn order_strategy(min_len: usize, max_len: usize) -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(transport_name_strategy(), min_len..=max_len)
}

fn dedup_order(order: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in order {
        if seen.insert(item.as_str()) {
            out.push(item.clone());
        }
    }
    out
}

fn expected_backoff(base_ms: u64, cap_ms: u64, consecutive: u32) -> u64 {
    let shift = consecutive.saturating_sub(1).min(32);
    base_ms.saturating_mul(1_u64 << shift).min(cap_ms)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn plan_deduplicates_policy_order_and_respects_fresh_success_ttl_and_membership(
        order in order_strategy(1, 8),
        memory_ttl_ms in 0_u64..100_000,
        t_ok in 0_u64..1_000_000,
        delta_fresh in 0_u64..100_000,
        extra_stale in 1_u64..100_000,
        pick_idx in 0usize..8,
    ) {
        let policy = FallbackPolicy {
            order: order.clone(),
            probe_deadline_ms: 1_500,
            total_budget_ms: 6_000,
            max_probes: 4,
            memory_ttl_ms,
            backoff_base_ms: 500,
            backoff_cap_ms: 10_000,
        };

        let expected_dedup = dedup_order(&order);
        let mut memory = PeerMemory::new();

        // Empty memory yields first-seen deduplicated policy order with no duplicates.
        let initial_plan = memory.plan("peer-a", &policy, t_ok);
        prop_assert_eq!(&initial_plan, &expected_dedup);
        let unique_count: BTreeSet<&str> = initial_plan.iter().map(String::as_str).collect();
        prop_assert_eq!(unique_count.len(), initial_plan.len());

        // Fresh remembered success inside policy is planned alone.
        let chosen = &expected_dedup[pick_idx % expected_dedup.len()];
        memory.remember_success("peer-a", chosen, t_ok);

        let within_ttl = if memory_ttl_ms == 0 {
            t_ok
        } else {
            t_ok.saturating_add(delta_fresh % (memory_ttl_ms + 1))
        };
        prop_assert_eq!(
            memory.fresh_success("peer-a", &policy, within_ttl),
            Some(chosen.as_str())
        );
        prop_assert_eq!(
            memory.plan("peer-a", &policy, within_ttl),
            vec![chosen.clone()]
        );

        // Other peers are isolated from peer-a's remembered success.
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, within_ttl), None);
        prop_assert_eq!(&memory.plan("peer-b", &policy, within_ttl), &expected_dedup);

        // Past TTL, fresh_success expires and plan reverts to deduplicated policy order.
        let stale_now = t_ok
            .saturating_add(memory_ttl_ms)
            .saturating_add(extra_stale);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, stale_now), None);
        prop_assert_eq!(&memory.plan("peer-a", &policy, stale_now), &expected_dedup);

        // Removing the remembered transport from policy.order disables it immediately.
        let pruned_order: Vec<String> = order
            .into_iter()
            .filter(|name| name != chosen)
            .collect();
        let pruned_policy = FallbackPolicy {
            order: pruned_order.clone(),
            ..policy
        };
        prop_assert_eq!(memory.fresh_success("peer-a", &pruned_policy, within_ttl), None);
        let pruned_plan = memory.plan("peer-a", &pruned_policy, within_ttl);
        prop_assert_eq!(pruned_plan, dedup_order(&pruned_order));
    }

    #[test]
    fn backoff_is_exponential_capped_overflow_safe_and_cleared_by_success(
        order in order_strategy(1, 6),
        backoff_base_ms in prop_oneof![Just(0_u64), 1_u64..10_000, Just(u64::MAX / 2), Just(u64::MAX)],
        backoff_cap_ms in prop_oneof![Just(0_u64), 1_u64..100_000, Just(u64::MAX)],
        t_fail in prop_oneof![0_u64..1_000_000, Just(u64::MAX - 5), Just(u64::MAX)],
        failures in 1_u32..=36,
    ) {
        let policy = FallbackPolicy {
            order: order.clone(),
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms,
            backoff_cap_ms,
        };
        let unique = dedup_order(&order);
        let target = &unique[0];
        let mut memory = PeerMemory::new();

        prop_assert_eq!(memory.ready_at("peer-x", target, &policy), 0);

        let mut prev_ready = 0_u64;
        for step in 1..=failures {
            memory.remember_failure("peer-x", target, t_fail);
            let actual = memory.ready_at("peer-x", target, &policy);
            let expected = t_fail.saturating_add(expected_backoff(
                backoff_base_ms,
                backoff_cap_ms,
                step,
            ));
            prop_assert_eq!(actual, expected);
            prop_assert!(actual >= prev_ready);
            prop_assert!(actual <= t_fail.saturating_add(backoff_cap_ms));
            prev_ready = actual;
        }

        // A subsequent success clears the accumulated failure backoff.
        memory.remember_success("peer-x", target, t_fail);
        prop_assert_eq!(memory.ready_at("peer-x", target, &policy), 0);

        // When every transport in policy is backing off past `now`, plan returns the single
        // soonest-ready transport (breaking ties by earliest position in policy order).
        let mut all_fail_memory = PeerMemory::new();
        let all_fail_policy = FallbackPolicy {
            order: unique.clone(),
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 100,
            backoff_cap_ms: 10_000,
        };
        for (idx, name) in unique.iter().enumerate() {
            // Give later transports fewer or equal failures so ties and distinct minima both occur.
            for _ in 0..(unique.len() - idx) {
                all_fail_memory.remember_failure("peer-y", name, 1_000);
            }
        }
        let check_now = 1_050_u64;
        let plan_while_backing_off = all_fail_memory.plan("peer-y", &all_fail_policy, check_now);
        prop_assert_eq!(plan_while_backing_off.len(), 1);
        let chosen_ready = all_fail_memory.ready_at("peer-y", &plan_while_backing_off[0], &all_fail_policy);
        for name in &unique {
            let candidate_ready = all_fail_memory.ready_at("peer-y", name, &all_fail_policy);
            prop_assert!(chosen_ready <= candidate_ready);
        }
    }

    #[test]
    fn negotiation_respects_max_probes_total_budget_and_probe_deadlines(
        order in order_strategy(0, 6),
        probe_deadline_ms in 0_u64..10_000,
        total_budget_ms in 0_u64..20_000,
        max_probes in 0usize..=8,
        started in 0_u64..1_000_000,
        steps in prop::collection::vec((0_u64..5_000, 0_u64..5_000, any::<bool>()), 1..=12),
    ) {
        let policy = FallbackPolicy {
            order,
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            memory_ttl_ms: 30_000,
            backoff_base_ms: 500,
            backoff_cap_ms: 10_000,
        };
        let mut memory = PeerMemory::new();
        let mut negotiation = Negotiation::start("peer-z", &policy, &memory, started);
        let budget_end = started.saturating_add(total_budget_ms);

        if negotiation.plan().is_empty() || max_probes == 0 {
            prop_assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(negotiation.next_probe(started), None);
            return Ok(());
        }

        let mut now = started;
        let mut issued_count = 0usize;

        for (advance_ms, report_delay_ms, try_connect) in steps {
            now = now.saturating_add(advance_ms);
            match negotiation.next_probe(now) {
                Some(probe) => {
                    issued_count += 1;
                    prop_assert_eq!(negotiation.probes(), issued_count);
                    prop_assert!(issued_count <= max_probes);
                    prop_assert!(now < budget_end);

                    let expected_deadline = now
                        .saturating_add(probe_deadline_ms)
                        .min(budget_end);
                    prop_assert_eq!(probe.deadline, expected_deadline);
                    prop_assert!(probe.deadline <= budget_end);
                    prop_assert!(probe.deadline <= now.saturating_add(probe_deadline_ms));

                    let report_now = now.saturating_add(report_delay_ms);
                    let result = if try_connect {
                        ProbeResult::Connected
                    } else {
                        ProbeResult::Failed
                    };
                    negotiation.report(&probe, result, report_now, &mut memory);

                    if try_connect && report_now <= probe.deadline {
                        prop_assert_eq!(
                            negotiation.state(),
                            &NegotiationState::Connected(probe.transport.clone())
                        );
                        // Once connected, no further probes are issued.
                        prop_assert_eq!(negotiation.next_probe(report_now), None);
                        break;
                    }
                    prop_assert_eq!(negotiation.state(), &NegotiationState::Probing);
                }
                None => {
                    prop_assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
                    // Exhausted state is sticky for subsequent next_probe calls.
                    prop_assert_eq!(negotiation.next_probe(now), None);
                    break;
                }
            }
        }
        prop_assert!(negotiation.probes() <= max_probes);
    }

    #[test]
    fn remembered_transport_failure_and_late_connection_fallback_invariants(
        raw_order in order_strategy(2, 6),
        pick_idx in 0usize..6,
        started in 1_000_u64..1_000_000,
        probe_deadline_ms in 10_u64..5_000,
        late_by in 1_u64..500,
        backoff_base_ms in 0_u64..5_000,
        use_late_connect in any::<bool>(),
    ) {
        let unique = dedup_order(&raw_order);
        prop_assume!(unique.len() >= 2);

        let remembered = unique[pick_idx % unique.len()].clone();
        let total_budget_ms = probe_deadline_ms.saturating_mul(4).saturating_add(1_000);
        let policy = FallbackPolicy {
            order: raw_order,
            probe_deadline_ms,
            total_budget_ms,
            max_probes: unique.len() + 1,
            memory_ttl_ms: 60_000,
            backoff_base_ms,
            backoff_cap_ms: 60_000,
        };

        let mut memory = PeerMemory::new();
        memory.remember_success("peer-fb", &remembered, started.saturating_sub(100));

        let mut negotiation = Negotiation::start("peer-fb", &policy, &memory, started);
        prop_assert_eq!(negotiation.plan(), std::slice::from_ref(&remembered));

        let Some(first_probe) = negotiation.next_probe(started) else {
            prop_assert!(false, "expected initial remembered probe to be issued");
            return Ok(());
        };
        prop_assert_eq!(&first_probe.transport, &remembered);

        let (result, report_now) = if use_late_connect {
            (ProbeResult::Connected, first_probe.deadline.saturating_add(late_by))
        } else {
            (ProbeResult::Failed, started.saturating_add(1))
        };

        negotiation.report(&first_probe, result, report_now, &mut memory);

        // Failure or late connection forgets the remembered transport and records backoff.
        prop_assert_eq!(memory.fresh_success("peer-fb", &policy, report_now), None);
        prop_assert_eq!(
            memory.ready_at("peer-fb", &remembered, &policy),
            report_now.saturating_add(backoff_base_ms.min(policy.backoff_cap_ms))
        );
        prop_assert_eq!(negotiation.state(), &NegotiationState::Probing);

        // Plan is extended with remaining unique policy transports, never duplicating the failed one.
        let expected_tail: Vec<String> = unique
            .iter()
            .filter(|name| name.as_str() != remembered.as_str())
            .cloned()
            .collect();
        prop_assert_eq!(&negotiation.plan()[0], &remembered);
        prop_assert_eq!(&negotiation.plan()[1..], expected_tail.as_slice());

        // The next probe advances into the fallback list rather than retrying the failed transport.
        if report_now < started.saturating_add(total_budget_ms) {
            let Some(second_probe) = negotiation.next_probe(report_now) else {
                prop_assert!(false, "expected fallback probe after remembered transport failed");
                return Ok(());
            };
            prop_assert_ne!(&second_probe.transport, &remembered);
            prop_assert_eq!(&second_probe.transport, &expected_tail[0]);
        }
    }
}

#[test]
fn empty_policy_order_exhausts_immediately() {
    let policy = FallbackPolicy {
        order: Vec::new(),
        probe_deadline_ms: 1_000,
        total_budget_ms: 5_000,
        max_probes: 3,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 30_000,
    };
    let memory = PeerMemory::new();
    assert!(memory.plan("peer-empty", &policy, 100).is_empty());

    let mut negotiation = Negotiation::start("peer-empty", &policy, &memory, 100);
    assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
    assert!(negotiation.plan().is_empty());
    assert_eq!(negotiation.probes(), 0);
    assert_eq!(negotiation.next_probe(100), None);
}

#[test]
fn zero_max_probes_exhausts_immediately() {
    let policy = FallbackPolicy {
        order: vec![String::from("iroh-direct"), String::from("wss")],
        probe_deadline_ms: 1_000,
        total_budget_ms: 5_000,
        max_probes: 0,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 30_000,
    };
    let memory = PeerMemory::new();
    let mut negotiation = Negotiation::start("peer-zero", &policy, &memory, 100);
    assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
    assert_eq!(negotiation.probes(), 0);
    assert_eq!(negotiation.next_probe(100), None);
}

#[test]
fn zero_total_budget_exhausts_on_first_probe() {
    let policy = FallbackPolicy {
        order: vec![String::from("iroh-direct"), String::from("wss")],
        probe_deadline_ms: 1_000,
        total_budget_ms: 0,
        max_probes: 3,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 30_000,
    };
    let memory = PeerMemory::new();
    let mut negotiation = Negotiation::start("peer-budget0", &policy, &memory, 100);
    assert_eq!(negotiation.state(), &NegotiationState::Probing);
    assert_eq!(negotiation.next_probe(100), None);
    assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
    assert_eq!(negotiation.probes(), 0);
}

#[test]
fn u64_max_timestamp_saturation_never_overflows() {
    let policy = FallbackPolicy {
        order: vec![String::from("iroh-direct"), String::from("wss")],
        probe_deadline_ms: 2_000,
        total_budget_ms: 5_000,
        max_probes: 3,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 30_000,
    };
    let mut memory = PeerMemory::new();
    memory.remember_failure("peer-max", "iroh-direct", u64::MAX);
    assert_eq!(
        memory.ready_at("peer-max", "iroh-direct", &policy),
        u64::MAX
    );

    let mut negotiation = Negotiation::start("peer-max", &policy, &memory, u64::MAX);
    assert_eq!(negotiation.next_probe(u64::MAX), None);
    assert_eq!(negotiation.state(), &NegotiationState::Exhausted);
    assert_eq!(negotiation.probes(), 0);
}
