//! Property-based tests for `id_sync::transport_negotiation`.
//!
//! Covers `FallbackPolicy`, `PeerMemory`, and `Negotiation` invariants:
//! deduplication, TTL-bounded fresh success memory, saturating exponential
//! backoff and cap bounds, soonest-ready fallback when all transports are
//! backing off, probe-count and total-budget deadline clamping, single
//! fallback expansion on remembered-transport failure, and `u64::MAX` clock
//! boundary safety.

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn transport_name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("iroh-direct".to_owned()),
        Just("iroh-relay".to_owned()),
        Just("wss".to_owned()),
        Just("https-long-poll".to_owned()),
        Just("sse".to_owned()),
        Just("quic-alt".to_owned()),
    ]
}

fn dedup_preserve_order(order: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in order {
        if seen.insert(item.clone()) {
            out.push(item.clone());
        }
    }
    out
}

proptest! {
    #[test]
    fn plan_deduplicates_order_and_respects_fresh_success_ttl(
        order in prop::collection::vec(transport_name_strategy(), 0..=8),
        memory_ttl_ms in 0_u64..=100_000,
        t_ok in 0_u64..=1_000_000,
        elapsed in 0_u64..=200_000,
        remembered in transport_name_strategy(),
    ) {
        let policy = FallbackPolicy {
            order: order.clone(),
            probe_deadline_ms: 1_500,
            total_budget_ms: 10_000,
            max_probes: 8,
            memory_ttl_ms,
            backoff_base_ms: 500,
            backoff_cap_ms: 8_000,
        };
        let expected_dedup = dedup_preserve_order(&order);

        let empty_mem = PeerMemory::new();
        prop_assert_eq!(empty_mem.plan("peer-a", &policy, t_ok), expected_dedup.clone());

        let mut mem = PeerMemory::new();
        mem.remember_success("peer-a", &remembered, t_ok);
        let now = t_ok.saturating_add(elapsed);
        let in_policy = order.iter().any(|t| t == &remembered);
        let is_fresh = in_policy && now.saturating_sub(t_ok) <= memory_ttl_ms;

        if is_fresh {
            prop_assert_eq!(mem.fresh_success("peer-a", &policy, now), Some(remembered.as_str()));
            prop_assert_eq!(mem.plan("peer-a", &policy, now), vec![remembered]);
        } else {
            prop_assert_eq!(mem.fresh_success("peer-a", &policy, now), None);
            prop_assert_eq!(mem.plan("peer-a", &policy, now), expected_dedup);
        }
    }

    #[test]
    fn backoff_is_bounded_saturating_and_cleared_by_success(
        backoff_base_ms in any::<u64>(),
        backoff_cap_ms in any::<u64>(),
        now in any::<u64>(),
        failures in 1_u8..=40,
    ) {
        let policy = FallbackPolicy {
            order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
            probe_deadline_ms: 1_000,
            total_budget_ms: 5_000,
            max_probes: 4,
            memory_ttl_ms: 60_000,
            backoff_base_ms,
            backoff_cap_ms,
        };
        let mut mem = PeerMemory::new();
        prop_assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 0);

        let mut prev_ready = 0_u64;
        let max_ready = now.saturating_add(backoff_cap_ms);
        for _ in 0..failures {
            mem.remember_failure("peer-b", "iroh-direct", now);
            let ready = mem.ready_at("peer-b", "iroh-direct", &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= max_ready);
            prev_ready = ready;
        }

        mem.remember_success("peer-b", "iroh-direct", now);
        prop_assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 0);
    }

    #[test]
    fn all_backing_off_picks_single_soonest_ready_transport(
        order in prop::collection::vec(transport_name_strategy(), 1..=6),
        fail_offsets in prop::collection::vec(1_u64..=10_000, 1..=6),
        backoff_base_ms in 100_u64..=5_000,
        backoff_cap_ms in 5_000_u64..=60_000,
    ) {
        let policy = FallbackPolicy {
            order: order.clone(),
            probe_deadline_ms: 1_000,
            total_budget_ms: 10_000,
            max_probes: 6,
            memory_ttl_ms: 60_000,
            backoff_base_ms,
            backoff_cap_ms,
        };
        let unique = dedup_preserve_order(&order);
        let mut mem = PeerMemory::new();
        let query_now = 1_000_u64;

        for (idx, transport) in unique.iter().enumerate() {
            let offset = fail_offsets[idx % fail_offsets.len()];
            let fail_at = query_now.saturating_add(offset);
            mem.remember_failure("peer-c", transport, fail_at);
        }

        let plan = mem.plan("peer-c", &policy, query_now);
        prop_assert_eq!(plan.len(), 1);

        let chosen = &plan[0];
        let chosen_ready = mem.ready_at("peer-c", chosen, &policy);
        for transport in &unique {
            let other_ready = mem.ready_at("peer-c", transport, &policy);
            prop_assert!(chosen_ready <= other_ready);
        }
    }

    #[test]
    fn negotiation_respects_max_probes_and_total_budget_bounds(
        order in prop::collection::vec(transport_name_strategy(), 0..=6),
        probe_deadline_ms in 0_u64..=5_000,
        total_budget_ms in 0_u64..=20_000,
        max_probes in 0_usize..=8,
        started in 0_u64..=1_000_000,
        step_deltas in prop::collection::vec(0_u64..=4_000, 1..=10),
    ) {
        let policy = FallbackPolicy {
            order,
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            memory_ttl_ms: 30_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        };
        let mut mem = PeerMemory::new();
        let mut neg = Negotiation::start("peer-d", &policy, &mem, started);
        let budget_end = started.saturating_add(total_budget_ms);

        let mut now = started;
        let mut issued = 0_usize;
        for delta in step_deltas {
            now = now.saturating_add(delta);
            if let Some(probe) = neg.next_probe(now) {
                issued += 1;
                prop_assert!(probe.deadline <= budget_end);
                prop_assert!(probe.deadline <= now.saturating_add(probe_deadline_ms));
                prop_assert!(issued <= max_probes);
                prop_assert_eq!(neg.probes(), issued);
                neg.report(&probe, ProbeResult::Failed, now, &mut mem);
            } else {
                prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
                prop_assert_eq!(neg.next_probe(now), None);
                break;
            }
        }
        prop_assert!(neg.probes() <= max_probes);
        prop_assert!(neg.probes() <= neg.plan().len());
    }

    #[test]
    fn remembered_transport_failure_expands_plan_once_without_repeating_failed(
        extra in prop::collection::vec(transport_name_strategy(), 1..=5),
        now in 0_u64..=500_000,
    ) {
        let mut order = vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()];
        order.extend(extra);
        let policy = FallbackPolicy {
            order,
            probe_deadline_ms: 2_000,
            total_budget_ms: 20_000,
            max_probes: 8,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        };
        let mut mem = PeerMemory::new();
        mem.remember_success("peer-e", "iroh-relay", now);

        let mut neg = Negotiation::start("peer-e", &policy, &mem, now);
        prop_assert_eq!(neg.plan(), &["iroh-relay".to_owned()]);

        let first = neg.next_probe(now);
        prop_assert!(first.is_some());
        if let Some(probe) = first {
            prop_assert_eq!(probe.transport.as_str(), "iroh-relay");
            neg.report(&probe, ProbeResult::Failed, now, &mut mem);
            prop_assert_eq!(mem.fresh_success("peer-e", &policy, now), None);

            let expanded_len = neg.plan().len();
            prop_assert!(expanded_len >= 2);
            for fallback in &neg.plan()[1..] {
                prop_assert_ne!(fallback.as_str(), "iroh-relay");
            }

            if let Some(second) = neg.next_probe(now) {
                neg.report(&second, ProbeResult::Failed, now, &mut mem);
                prop_assert_eq!(neg.plan().len(), expanded_len);
            }
        }
    }

    #[test]
    fn connected_probe_transitions_to_connected_and_records_fresh_success(
        order in prop::collection::vec(transport_name_strategy(), 1..=5),
        started in 0_u64..=500_000,
        connect_delay in 0_u64..=1_000,
    ) {
        let policy = FallbackPolicy {
            order,
            probe_deadline_ms: 2_000,
            total_budget_ms: 10_000,
            max_probes: 5,
            memory_ttl_ms: 60_000,
            backoff_base_ms: 1_000,
            backoff_cap_ms: 8_000,
        };
        let mut mem = PeerMemory::new();
        let mut neg = Negotiation::start("peer-f", &policy, &mem, started);

        let probe_opt = neg.next_probe(started);
        prop_assert!(probe_opt.is_some());
        if let Some(probe) = probe_opt {
            let connect_at = started.saturating_add(connect_delay);
            neg.report(&probe, ProbeResult::Connected, connect_at, &mut mem);
            prop_assert_eq!(
                neg.state(),
                &NegotiationState::Connected(probe.transport.clone())
            );
            prop_assert_eq!(neg.next_probe(connect_at), None);
            prop_assert_eq!(
                mem.fresh_success("peer-f", &policy, connect_at),
                Some(probe.transport.as_str())
            );
        }
    }
}

#[test]
fn empty_policy_and_u64_max_clock_boundaries() {
    let empty_policy = FallbackPolicy {
        order: Vec::new(),
        probe_deadline_ms: 1_000,
        total_budget_ms: 5_000,
        max_probes: 3,
        memory_ttl_ms: 60_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 8_000,
    };
    let mut mem = PeerMemory::new();
    assert!(mem.plan("peer-empty", &empty_policy, 0).is_empty());
    let mut neg = Negotiation::start("peer-empty", &empty_policy, &mem, 0);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);
    assert_eq!(neg.next_probe(0), None);

    let max_policy = FallbackPolicy {
        order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
        probe_deadline_ms: u64::MAX,
        total_budget_ms: u64::MAX,
        max_probes: 2,
        memory_ttl_ms: u64::MAX,
        backoff_base_ms: u64::MAX,
        backoff_cap_ms: u64::MAX,
    };
    mem.remember_failure("peer-max", "iroh-direct", u64::MAX);
    assert_eq!(
        mem.ready_at("peer-max", "iroh-direct", &max_policy),
        u64::MAX
    );

    let mut max_neg = Negotiation::start("peer-max", &max_policy, &mem, u64::MAX);
    assert_eq!(max_neg.next_probe(u64::MAX), None);
    assert_eq!(max_neg.state(), &NegotiationState::Exhausted);

    mem.remember_success("peer-max", "wss", u64::MAX);
    assert_eq!(
        mem.fresh_success("peer-max", &max_policy, u64::MAX),
        Some("wss")
    );
}
