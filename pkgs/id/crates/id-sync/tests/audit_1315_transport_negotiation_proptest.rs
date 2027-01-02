//! Property-based audit suite for `id_sync::transport_negotiation`
//! (`Refs #4406`, `Refs #25105`).
//!
//! Covers `PeerMemory` fresh-success TTL boundaries and probing-theatre
//! elimination, exponential failure backoff with capping and anti-starvation
//! fallback when all transports are backing off, `FallbackPolicy` duplicate
//! suppression, and `Negotiation` probe-budget, deadline-clamping, and
//! remembered-transport fallback invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn arb_transport_name() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "iroh-direct".to_owned(),
        "iroh-relay".to_owned(),
        "wss".to_owned(),
        "https-long-poll".to_owned(),
        "sse".to_owned(),
    ])
}

fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(arb_transport_name(), 1..=7),
        100u64..=5_000u64,
        100u64..=20_000u64,
        1usize..=8usize,
        1u64..=60_000u64,
        10u64..=2_000u64,
        10u64..=60_000u64,
    )
        .prop_map(
            |(
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                backoff_cap_raw,
            )| {
                let backoff_cap_ms = backoff_cap_raw.max(backoff_base_ms);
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
    fn fresh_success_eliminates_probing_theatre_and_expires_after_ttl(
        policy in arb_policy(),
        chosen in arb_transport_name(),
        t0 in 0u64..=1_000_000u64,
        dt_within in 0u64..=60_000u64,
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-a", &chosen, t0);

        // A fresh remembered choice is preferred only if the current policy
        // still allows it. A removed transport never overrides that policy.
        let within_offset = dt_within % (policy.memory_ttl_ms.saturating_add(1));
        let t_fresh = t0.saturating_add(within_offset);
        let allowed = policy.order.contains(&chosen);
        for now in [t_fresh, t0.saturating_add(policy.memory_ttl_ms)] {
            prop_assert_eq!(
                memory.fresh_success("peer-a", &policy, now),
                allowed.then_some(chosen.as_str())
            );
            let expected = if allowed {
                vec![chosen.clone()]
            } else {
                dedup_order(&policy.order)
            };
            prop_assert_eq!(memory.plan("peer-a", &policy, now), expected);
        }

        // Strictly past t0 + memory_ttl_ms, remembered success expires and falls back to deduped order.
        let t_stale = t0.saturating_add(policy.memory_ttl_ms).saturating_add(1);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, t_stale), None);
        prop_assert_eq!(memory.plan("peer-a", &policy, t_stale), dedup_order(&policy.order));
    }

    #[test]
    fn failure_backoff_doubles_to_cap_and_all_backing_off_never_starves(
        policy in arb_policy(),
        now in 1_000u64..=100_000u64,
        fail_count in 1u32..=10u32,
    ) {
        let unique = dedup_order(&policy.order);
        let mut memory = PeerMemory::new();
        let first = &unique[0];

        // Repeated failures on one transport double backoff up to backoff_cap_ms.
        let mut prev_ready = 0u64;
        for step in 1..=fail_count {
            memory.remember_failure("peer-b", first, now);
            let ready = memory.ready_at("peer-b", first, &policy);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = policy
                .backoff_base_ms
                .saturating_mul(1u64 << shift)
                .min(policy.backoff_cap_ms);
            prop_assert_eq!(ready, now.saturating_add(expected_backoff));
            prop_assert!(ready >= prev_ready);
            prev_ready = ready;
        }

        // Fail every transport at slightly different timestamps; even when all are backing off,
        // plan() returns a single soonest-ready transport rather than an empty plan.
        let mut all_mem = PeerMemory::new();
        for (idx, tr) in unique.iter().enumerate() {
            let offset = u64::try_from(idx).unwrap();
            all_mem.remember_failure("peer-c", tr, now.saturating_add(offset));
        }
        let check_now = now.saturating_add(u64::try_from(unique.len()).unwrap());
        let plan = all_mem.plan("peer-c", &policy, check_now);
        prop_assert!(!plan.is_empty());

        let any_ready = unique
            .iter()
            .any(|t| all_mem.ready_at("peer-c", t, &policy) <= check_now);
        if !any_ready {
            prop_assert_eq!(plan.len(), 1);
            let min_ready = unique
                .iter()
                .map(|t| all_mem.ready_at("peer-c", t, &policy))
                .min()
                .unwrap();
            prop_assert_eq!(all_mem.ready_at("peer-c", &plan[0], &policy), min_ready);
        }

        // A success clears prior failures for that transport.
        memory.remember_success("peer-b", first, now.saturating_add(5));
        prop_assert_eq!(memory.ready_at("peer-b", first, &policy), 0);
    }

    #[test]
    fn negotiation_respects_budget_max_probes_and_remembered_fallback(
        policy in arb_policy(),
        start_time in 0u64..=100_000u64,
        step_ms in 1u64..=500u64,
        remembered in arb_transport_name(),
    ) {
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-d", &remembered, start_time);

        let mut neg = Negotiation::start("peer-d", &policy, &memory, start_time);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        let expected_plan = if policy.order.contains(&remembered) {
            vec![remembered.clone()]
        } else {
            dedup_order(&policy.order)
        };
        prop_assert_eq!(neg.plan(), expected_plan.as_slice());

        let budget_end = start_time.saturating_add(policy.total_budget_ms);
        let mut now = start_time;
        let mut seen_transports = BTreeSet::new();

        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);
            prop_assert!(policy.order.contains(&probe.transport));
            prop_assert!(seen_transports.insert(probe.transport.clone()));

            now = now.saturating_add(step_ms);
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= policy.max_probes);
        // An allowed remembered transport failed; a disallowed one is never returned.
        prop_assert_eq!(memory.fresh_success("peer-d", &policy, now), None);
    }
}

#[test]
fn empty_order_or_zero_max_probes_starts_exhausted_and_connect_terminates() {
    let empty_policy = FallbackPolicy {
        order: Vec::new(),
        probe_deadline_ms: 1_000,
        total_budget_ms: 5_000,
        max_probes: 3,
        memory_ttl_ms: 10_000,
        backoff_base_ms: 500,
        backoff_cap_ms: 5_000,
    };
    let mut mem = PeerMemory::new();
    let mut neg = Negotiation::start("p1", &empty_policy, &mem, 100);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);
    assert!(neg.next_probe(100).is_none());

    let zero_probes_policy = FallbackPolicy {
        order: vec!["wss".to_owned()],
        max_probes: 0,
        ..empty_policy.clone()
    };
    let mut neg_zero = Negotiation::start("p1", &zero_probes_policy, &mem, 100);
    assert_eq!(neg_zero.state(), &NegotiationState::Exhausted);
    assert!(neg_zero.next_probe(100).is_none());

    let normal_policy = FallbackPolicy {
        order: vec!["iroh-direct".to_owned(), "wss".to_owned()],
        max_probes: 2,
        ..empty_policy
    };
    let mut neg_ok = Negotiation::start("p2", &normal_policy, &mem, 100);
    let probe = neg_ok.next_probe(100).unwrap();
    assert_eq!(probe.transport, "iroh-direct");
    neg_ok.report(&probe, ProbeResult::Connected, 120, &mut mem);
    assert_eq!(
        neg_ok.state(),
        &NegotiationState::Connected("iroh-direct".to_owned())
    );
    assert!(neg_ok.next_probe(120).is_none());
    assert_eq!(
        mem.fresh_success("p2", &normal_policy, 120),
        Some("iroh-direct")
    );
}

// ABI.md drift audit (2027-01-02T19:17:01Z, base 27eb9bdc5e87, model Gemini):
// Pure-Rust proptest suite for id_sync::transport_negotiation (PeerMemory, FallbackPolicy, Negotiation, NegotiationState, ProbeResult). Zero C/Roc FFI or ABI symbols; no ABI.md drift.
// Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
