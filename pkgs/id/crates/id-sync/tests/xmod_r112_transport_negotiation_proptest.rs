//! Property-based tests for [`id_sync::transport_negotiation`].
//!
//! Covers [`PeerMemory`] fresh-success TTL, exponential backoff capping,
//! soonest-ready fallback when all transports back off, [`Negotiation`]
//! probe-count and total-budget enforcement, late-connect rejection, and
//! single-shot remembered-transport fallback.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

/// Builds a transport name from a small alphabet so duplicates and overlaps occur.
fn arb_transport() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("iroh-direct")),
        Just(String::from("iroh-relay")),
        Just(String::from("wss")),
        Just(String::from("https-poll")),
        Just(String::from("sse")),
    ]
}

/// Builds a non-empty [`FallbackPolicy`] with bounded timing parameters.
fn arb_policy() -> impl Strategy<Value = FallbackPolicy> {
    (
        prop::collection::vec(arb_transport(), 1..6),
        1u64..2_000u64,
        1u64..10_000u64,
        1usize..8usize,
        1u64..10_000u64,
        1u64..1_000u64,
        1u64..20_000u64,
    )
        .prop_map(
            |(
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                raw_cap,
            )| FallbackPolicy {
                order,
                probe_deadline_ms,
                total_budget_ms,
                max_probes,
                memory_ttl_ms,
                backoff_base_ms,
                backoff_cap_ms: raw_cap.max(backoff_base_ms),
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn peer_memory_fresh_success_backoff_cap_and_soonest_fallback(
        policy in arb_policy(),
        t0 in 1_000u64..1_000_000u64,
        within_ttl in 0u64..10_000u64,
        failures in 1u32..10u32,
    ) {
        let mut mem = PeerMemory::new();
        let peer = "peer-alpha";
        let first = policy.order[0].clone();

        // Remember success: fresh within TTL, stale strictly after TTL.
        mem.remember_success(peer, &first, t0);
        let delta_fresh = within_ttl % (policy.memory_ttl_ms.saturating_add(1));
        let t_fresh = t0.saturating_add(delta_fresh);
        prop_assert_eq!(mem.fresh_success(peer, &policy, t_fresh), Some(first.as_str()));
        prop_assert_eq!(mem.plan(peer, &policy, t_fresh), vec![first.clone()]);

        let t_expired = t0.saturating_add(policy.memory_ttl_ms).saturating_add(1);
        prop_assert_eq!(mem.fresh_success(peer, &policy, t_expired), None);

        // Consecutive failures clear last_good and cap backoff at backoff_cap_ms.
        for step in 0..failures {
            let now = t0.saturating_add(u64::from(step));
            mem.remember_failure(peer, &first, now);
            prop_assert_eq!(mem.fresh_success(peer, &policy, now), None);
            let ready = mem.ready_at(peer, &first, &policy);
            prop_assert!(ready >= now);
            prop_assert!(ready <= now.saturating_add(policy.backoff_cap_ms));
        }

        // When every transport in policy is backing off, plan() still returns 1 soonest-ready transport.
        let mut all_backed = PeerMemory::new();
        for (idx, tr) in policy.order.iter().enumerate() {
            all_backed.remember_failure(peer, tr, t0.saturating_add(idx as u64));
        }
        let fallback_plan = all_backed.plan(peer, &policy, t0);
        prop_assert_eq!(fallback_plan.len(), 1);
    }

    #[test]
    fn negotiation_budget_probe_cap_and_late_connect_counts_as_failure(
        policy in arb_policy(),
        start_ms in 1_000u64..1_000_000u64,
    ) {
        let mut zero_probe_policy = policy.clone();
        zero_probe_policy.max_probes = 0;
        let mem = PeerMemory::new();
        let mut neg_zero = Negotiation::start("peer-z", &zero_probe_policy, &mem, start_ms);
        prop_assert_eq!(neg_zero.state(), &NegotiationState::Exhausted);
        prop_assert!(neg_zero.next_probe(start_ms).is_none());

        // Empty order starts exhausted.
        let mut empty_policy = policy.clone();
        empty_policy.order.clear();
        let neg_empty = Negotiation::start("peer-e", &empty_policy, &mem, start_ms);
        prop_assert_eq!(neg_empty.state(), &NegotiationState::Exhausted);

        // Run probes until exhausted: never exceed max_probes or total_budget_ms.
        let mut mem_run = PeerMemory::new();
        let mut neg = Negotiation::start("peer-run", &policy, &mem_run, start_ms);
        let budget_end = start_ms.saturating_add(policy.total_budget_ms);
        let mut now = start_ms;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(policy.probe_deadline_ms));
            prop_assert!(neg.probes() <= policy.max_probes);
            // Report Connected strictly AFTER deadline -> must count as failure.
            let late_now = probe.deadline.saturating_add(1);
            neg.report(&probe, ProbeResult::Connected, late_now, &mut mem_run);
            prop_assert_ne!(
                neg.state(),
                &NegotiationState::Connected(probe.transport.clone())
            );
            now = now.saturating_add(1);
        }
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= policy.max_probes);
    }

    #[test]
    fn negotiation_remembered_transport_failure_falls_back_once_then_connects(
        start_ms in 1_000u64..1_000_000u64,
        ttl_ms in 100u64..10_000u64,
        probe_ms in 10u64..500u64,
    ) {
        let policy = FallbackPolicy {
            order: vec![
                String::from("iroh-direct"),
                String::from("iroh-relay"),
                String::from("wss"),
            ],
            probe_deadline_ms: probe_ms,
            total_budget_ms: probe_ms.saturating_mul(4),
            max_probes: 4,
            memory_ttl_ms: ttl_ms,
            backoff_base_ms: 500,
            backoff_cap_ms: 4_000,
        };
        let mut mem = PeerMemory::new();
        mem.remember_success("peer-fb", "wss", start_ms);

        let mut neg = Negotiation::start("peer-fb", &policy, &mem, start_ms);
        prop_assert_eq!(neg.plan(), &[String::from("wss")]);

        let Some(p1) = neg.next_probe(start_ms) else {
            return Err(TestCaseError::fail("expected remembered first probe"));
        };
        prop_assert_eq!(p1.transport.as_str(), "wss");
        neg.report(&p1, ProbeResult::Failed, start_ms, &mut mem);

        // Policy fallback appends remaining non-failing transports behind "wss".
        prop_assert!(neg.plan().len() >= 2);
        prop_assert_eq!(neg.plan()[1].as_str(), "iroh-direct");

        let Some(p2) = neg.next_probe(start_ms) else {
            return Err(TestCaseError::fail("expected fallback probe"));
        };
        prop_assert_eq!(p2.transport.as_str(), "iroh-direct");
        neg.report(&p2, ProbeResult::Connected, p2.deadline, &mut mem);
        prop_assert_eq!(
            neg.state(),
            &NegotiationState::Connected(String::from("iroh-direct"))
        );
        prop_assert_eq!(
            mem.fresh_success("peer-fb", &policy, p2.deadline),
            Some("iroh-direct")
        );
        prop_assert!(neg.next_probe(p2.deadline).is_none());
    }
}
