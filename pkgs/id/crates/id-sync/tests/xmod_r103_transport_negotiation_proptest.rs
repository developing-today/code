//! Property-based tests for `id_sync::transport_negotiation` (#4406, #23083).
//!
//! Covers `PeerMemory` fresh-success single-transport planning, failure-driven
//! forgetting and exponential backoff capping, all-backing-off soonest-ready
//! selection, and `Negotiation` probe-count, total-budget, and deadline
//! enforcement invariants.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};
use proptest::prelude::*;

fn sample_policy(
    probe_deadline_ms: u64,
    total_budget_ms: u64,
    max_probes: usize,
    memory_ttl_ms: u64,
    backoff_base_ms: u64,
    backoff_cap_ms: u64,
) -> FallbackPolicy {
    FallbackPolicy {
        order: vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
            "iroh-relay".to_owned(), // duplicate must be deduplicated
        ],
        probe_deadline_ms,
        total_budget_ms,
        max_probes,
        memory_ttl_ms,
        backoff_base_ms,
        backoff_cap_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn peer_memory_fresh_success_plans_alone_and_expires_or_forgets_on_failure(
        peer in "[a-z0-9_-]{1,16}",
        t0 in 1_000u64..=10_000_000u64,
        ttl in 10u64..=60_000u64,
        within_delta in 0u64..=10u64,
        after_delta in 1u64..=1_000u64,
    ) {
        let policy = sample_policy(500, 2_000, 5, ttl, 100, 1_600);
        let mut mem = PeerMemory::new();
        mem.remember_success(&peer, "wss", t0);

        let inside = t0.saturating_add(within_delta.min(ttl));
        prop_assert_eq!(mem.fresh_success(&peer, &policy, inside), Some("wss"));
        prop_assert_eq!(mem.plan(&peer, &policy, inside), vec!["wss".to_owned()]);

        let expired = t0.saturating_add(ttl).saturating_add(after_delta);
        prop_assert_eq!(mem.fresh_success(&peer, &policy, expired), None);
        prop_assert_eq!(
            mem.plan(&peer, &policy, expired),
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ]
        );

        // Remembering a failure on the last good transport immediately forgets it.
        mem.remember_failure(&peer, "wss", inside);
        prop_assert_eq!(mem.fresh_success(&peer, &policy, inside), None);
    }

    #[test]
    fn peer_memory_backoff_is_bounded_and_all_backing_off_picks_soonest(
        peer in "[a-z0-9_-]{1,16}",
        now in 1_000u64..=1_000_000u64,
        base in 10u64..=500u64,
        cap_mult in 1u64..=16u64,
        failures in 1u32..=10u32,
    ) {
        let cap = base.saturating_mul(cap_mult);
        let policy = sample_policy(200, 1_000, 4, 60_000, base, cap);
        let mut mem = PeerMemory::new();

        // Fail every transport at `now`, with `iroh-relay` failing once and others `failures` times.
        for _ in 0..failures {
            mem.remember_failure(&peer, "iroh-direct", now);
            mem.remember_failure(&peer, "wss", now);
        }
        mem.remember_failure(&peer, "iroh-relay", now);

        let direct_ready = mem.ready_at(&peer, "iroh-direct", &policy);
        let relay_ready = mem.ready_at(&peer, "iroh-relay", &policy);
        prop_assert!(direct_ready <= now.saturating_add(cap));
        prop_assert_eq!(relay_ready, now.saturating_add(base.min(cap)));

        // Even while all transports are backing off, plan() is non-empty and picks a soonest-ready one.
        let plan = mem.plan(&peer, &policy, now);
        prop_assert_eq!(plan.len(), 1);
        let chosen_ready = mem.ready_at(&peer, &plan[0], &policy);
        prop_assert!(chosen_ready <= direct_ready);
        prop_assert!(chosen_ready <= relay_ready);
    }

    #[test]
    fn negotiation_bounds_probes_budget_and_treats_late_connect_as_failure(
        peer in "[a-z0-9_-]{1,16}",
        start in 1_000u64..=1_000_000u64,
        probe_deadline in 50u64..=500u64,
        total_budget in 50u64..=1_500u64,
        max_probes in 1usize..=6,
        late_by in 1u64..=200u64,
    ) {
        let policy = sample_policy(probe_deadline, total_budget, max_probes, 60_000, 100, 800);
        let mut mem = PeerMemory::new();
        let mut neg = Negotiation::start(&peer, &policy, &mem, start);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);

        let budget_end = start.saturating_add(total_budget);
        let mut now = start;

        // First probe reported Connected *after* its deadline must count as failure.
        if let Some(first_probe) = neg.next_probe(now) {
            prop_assert!(first_probe.deadline <= budget_end);
            let late_time = first_probe.deadline.saturating_add(late_by);
            neg.report(&first_probe, ProbeResult::Connected, late_time, &mut mem);
            prop_assert_eq!(neg.state(), &NegotiationState::Probing);
            prop_assert!(mem.ready_at(&peer, &first_probe.transport, &policy) > late_time);
            now = now.saturating_add(1);
        }

        // Drain remaining probes failing each until exhausted.
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            neg.report(&probe, ProbeResult::Failed, now, &mut mem);
            now = now.saturating_add(1);
        }

        prop_assert!(neg.probes() <= max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);

        // A fresh negotiation that connects within deadline reaches Connected(transport).
        let fresh_mem = PeerMemory::new();
        let mut ok_mem = fresh_mem.clone();
        let mut ok_neg = Negotiation::start(&peer, &policy, &fresh_mem, start);
        if let Some(probe) = ok_neg.next_probe(start) {
            ok_neg.report(&probe, ProbeResult::Connected, probe.deadline, &mut ok_mem);
            prop_assert_eq!(ok_neg.state(), &NegotiationState::Connected(probe.transport.clone()));
            prop_assert_eq!(
                ok_mem.fresh_success(&peer, &policy, probe.deadline),
                Some(probe.transport.as_str())
            );
        }
    }
}
