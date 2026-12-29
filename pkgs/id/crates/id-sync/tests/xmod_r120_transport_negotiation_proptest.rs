//! Property-based tests for `id_sync::transport_negotiation` (Run 120 audit).
//!
//! Covers `PeerMemory` fresh-success TTL and policy filtering, exponential
//! backoff capping and soonest-ready fallback, and `Negotiation` probe/budget
//! bounds, late-connection handling, and single fallback expansion.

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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `PeerMemory::fresh_success` and `plan` return only the remembered
    /// transport while `now - at <= memory_ttl_ms` and it remains in policy,
    /// fall back to deduplicated policy order once stale or removed, and clear
    /// prior failures on `remember_success`.
    #[test]
    fn peer_memory_fresh_success_ttl_and_policy_filtering(
        t_at in 0u64..=1_000_000,
        ttl in 1u64..=100_000,
        within_delta in 0u64..=100_000,
        past_extra in 1u64..=10_000,
    ) {
        let policy = make_policy(
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
                "iroh-relay".to_owned(),
            ],
            2_000,
            6_000,
            4,
            ttl,
            1_000,
            8_000,
        );

        let mut mem = PeerMemory::new();
        // Record a failure first, then verify remember_success clears it.
        mem.remember_failure("peer-a", "wss", t_at);
        prop_assert!(mem.ready_at("peer-a", "wss", &policy) > t_at);

        mem.remember_success("peer-a", "wss", t_at);
        prop_assert_eq!(mem.ready_at("peer-a", "wss", &policy), 0);

        // Within TTL (inclusive): fresh_success and plan return ["wss"].
        let fresh_now = t_at.saturating_add(within_delta % (ttl.saturating_add(1)));
        prop_assert_eq!(mem.fresh_success("peer-a", &policy, fresh_now), Some("wss"));
        prop_assert_eq!(
            mem.plan("peer-a", &policy, fresh_now),
            vec!["wss".to_owned()]
        );

        // Past TTL: fresh_success is None and plan returns deduplicated policy order.
        let stale_now = t_at.saturating_add(ttl).saturating_add(past_extra);
        prop_assert_eq!(mem.fresh_success("peer-a", &policy, stale_now), None);
        prop_assert_eq!(
            mem.plan("peer-a", &policy, stale_now),
            vec![
                "iroh-direct".to_owned(),
                "iroh-relay".to_owned(),
                "wss".to_owned(),
            ]
        );

        // Transport removed from policy is ignored even when fresh.
        let narrowed = make_policy(
            vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()],
            2_000,
            6_000,
            4,
            ttl,
            1_000,
            8_000,
        );
        prop_assert_eq!(mem.fresh_success("peer-a", &narrowed, fresh_now), None);
        prop_assert_eq!(
            mem.plan("peer-a", &narrowed, fresh_now),
            vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()]
        );
    }

    /// Consecutive failures double backoff up to `backoff_cap_ms` without
    /// overflow, skip backing-off transports while others are ready, and
    /// fall back to the single soonest-ready transport when all are backing off.
    #[test]
    fn peer_memory_exponential_backoff_cap_and_soonest_ready_fallback(
        base_ms in 1u64..=10_000,
        cap_mult in 1u64..=128,
        failures in 1u32..=40,
        fail_at in 1_000u64..=1_000_000,
    ) {
        let cap_ms = base_ms.saturating_mul(cap_mult);
        let policy = make_policy(
            vec!["t1".to_owned(), "t2".to_owned(), "t3".to_owned()],
            1_000,
            5_000,
            3,
            60_000,
            base_ms,
            cap_ms,
        );

        let mut mem = PeerMemory::new();
        for _ in 0..failures {
            mem.remember_failure("peer-b", "t1", fail_at);
        }
        let shift = failures.saturating_sub(1).min(32);
        let expected_backoff = base_ms.saturating_mul(1_u64 << shift).min(cap_ms);
        let expected_ready = fail_at.saturating_add(expected_backoff);
        prop_assert_eq!(mem.ready_at("peer-b", "t1", &policy), expected_ready);

        // While t1 is backing off, plan skips t1 and returns [t2, t3].
        prop_assert_eq!(
            mem.plan("peer-b", &policy, fail_at),
            vec!["t2".to_owned(), "t3".to_owned()]
        );

        // If t2 fails slightly earlier and t3 fails later, all 3 are backing off
        // at `fail_at`, so plan must return the single soonest-ready transport.
        mem.remember_failure("peer-b", "t2", fail_at.saturating_sub(1));
        mem.remember_failure("peer-b", "t3", fail_at.saturating_add(50));
        let all_backing = mem.plan("peer-b", &policy, fail_at);
        prop_assert_eq!(all_backing.len(), 1);
        let chosen = &all_backing[0];
        let chosen_ready = mem.ready_at("peer-b", chosen, &policy);
        for t in ["t1", "t2", "t3"] {
            prop_assert!(chosen_ready <= mem.ready_at("peer-b", t, &policy));
        }
    }

    /// `Negotiation` enforces `max_probes` and `total_budget_ms`, treats late
    /// `Connected` reports (`now > probe.deadline`) as failures, and expands
    /// a failed remembered transport to the remaining policy transports once.
    #[test]
    fn negotiation_bounds_deadlines_late_connection_and_single_fallback(
        started in 0u64..=100_000,
        probe_deadline_ms in 100u64..=5_000,
        total_budget_ms in 100u64..=15_000,
        max_probes in 0usize..=5,
        late_extra in 1u64..=1_000,
    ) {
        let policy = make_policy(
            vec!["direct".to_owned(), "relay".to_owned(), "wss".to_owned()],
            probe_deadline_ms,
            total_budget_ms,
            max_probes,
            60_000,
            1_000,
            8_000,
        );

        // Remember "wss" as fresh so negotiation starts with a 1-element plan.
        let mut mem = PeerMemory::new();
        mem.remember_success("peer-c", "wss", started);

        let mut neg = Negotiation::start("peer-c", &policy, &mem, started);
        if max_probes == 0 {
            prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
            prop_assert_eq!(neg.next_probe(started), None);
            return Ok(());
        }

        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);
        let Some(first) = neg.next_probe(started) else {
            prop_assert!(false, "first probe must be issued when max_probes > 0");
            return Ok(());
        };
        let budget_end = started.saturating_add(total_budget_ms);
        prop_assert_eq!(&first.transport, "wss");
        prop_assert_eq!(
            first.deadline,
            started.saturating_add(probe_deadline_ms).min(budget_end)
        );

        // Reporting Connected AFTER deadline must count as failure and expand
        // fallback plan with remaining ready policy transports ("direct", "relay").
        let late_now = first.deadline.saturating_add(late_extra);
        neg.report(&first, ProbeResult::Connected, late_now, &mut mem);
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert_eq!(
            neg.plan(),
            &["wss".to_owned(), "direct".to_owned(), "relay".to_owned()]
        );

        // At budget_end or beyond, next_probe must exhaust without issuing more probes.
        prop_assert_eq!(neg.next_probe(budget_end), None);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= max_probes);

        // Fresh negotiation with timely connection reaches Connected state.
        let mut mem2 = PeerMemory::new();
        let mut neg2 = Negotiation::start("peer-d", &policy, &mem2, started);
        if let Some(p) = neg2.next_probe(started) {
            neg2.report(&p, ProbeResult::Connected, p.deadline, &mut mem2);
            prop_assert_eq!(neg2.state(), &NegotiationState::Connected(p.transport.clone()));
            prop_assert_eq!(neg2.next_probe(started), None);
            prop_assert_eq!(
                mem2.fresh_success("peer-d", &policy, p.deadline),
                Some(p.transport.as_str())
            );
        }
    }
}
