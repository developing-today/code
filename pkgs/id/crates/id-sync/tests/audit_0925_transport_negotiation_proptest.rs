//! Property-based tests for `id_sync::transport_negotiation` fallback, backoff, and budget invariants (#4406, #25105).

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
            "iroh-relay".to_owned(),
            "https-long-poll".to_owned(),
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
    fn policy_deduplicates_order_and_backoff_doubles_to_cap(
        base_ms in 1u64..=10_000,
        cap_mult in 1u64..=64,
        now in 0u64..=1_000_000,
        failures in 1u32..=10,
    ) {
        let cap_ms = base_ms.saturating_mul(cap_mult);
        let policy = sample_policy(500, 5_000, 4, 60_000, base_ms, cap_ms);
        let mut memory = PeerMemory::new();

        let initial = memory.plan("peer-a", &policy, now);
        prop_assert_eq!(
            initial,
            vec!["iroh-direct", "iroh-relay", "wss", "https-long-poll"]
        );

        for step in 1..=failures {
            memory.remember_failure("peer-a", "iroh-direct", now);
            let shift = step.saturating_sub(1).min(32);
            let expected_backoff = base_ms.saturating_mul(1u64 << shift).min(cap_ms);
            prop_assert_eq!(
                memory.ready_at("peer-a", "iroh-direct", &policy),
                now.saturating_add(expected_backoff)
            );
        }
    }

    #[test]
    fn fresh_success_short_circuits_plan_and_expires_after_ttl(
        ttl_ms in 1u64..=60_000,
        t0 in 0u64..=1_000_000,
        within_frac in 0u64..=100,
        past_delta in 1u64..=60_000,
    ) {
        let policy = sample_policy(500, 5_000, 4, ttl_ms, 1_000, 30_000);
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-b", "wss", t0);

        let within = t0.saturating_add((ttl_ms / 100).saturating_mul(within_frac).min(ttl_ms));
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, within), Some("wss"));
        prop_assert_eq!(memory.plan("peer-b", &policy, within), vec!["wss"]);

        let expired = t0.saturating_add(ttl_ms).saturating_add(past_delta);
        prop_assert_eq!(memory.fresh_success("peer-b", &policy, expired), None);
        prop_assert_eq!(
            memory.plan("peer-b", &policy, expired),
            vec!["iroh-direct", "iroh-relay", "wss", "https-long-poll"]
        );
    }

    #[test]
    fn all_backing_off_returns_single_soonest_ready_transport(
        t_direct in 100u64..=5_000,
        t_relay in 100u64..=5_000,
        t_wss in 100u64..=5_000,
        t_https in 100u64..=5_000,
    ) {
        let policy = sample_policy(500, 5_000, 4, 60_000, 10_000, 60_000);
        let mut memory = PeerMemory::new();
        memory.remember_failure("peer-c", "iroh-direct", t_direct);
        memory.remember_failure("peer-c", "iroh-relay", t_relay);
        memory.remember_failure("peer-c", "wss", t_wss);
        memory.remember_failure("peer-c", "https-long-poll", t_https);

        let now = t_direct.max(t_relay).max(t_wss).max(t_https);
        let plan = memory.plan("peer-c", &policy, now);
        prop_assert_eq!(plan.len(), 1);
        let chosen_ready = memory.ready_at("peer-c", &plan[0], &policy);
        let min_ready = ["iroh-direct", "iroh-relay", "wss", "https-long-poll"]
            .iter()
            .map(|t| memory.ready_at("peer-c", t, &policy))
            .min()
            .unwrap_or(0);
        prop_assert_eq!(chosen_ready, min_ready);
    }

    #[test]
    fn negotiation_enforces_max_probes_and_total_budget(
        probe_deadline_ms in 10u64..=2_000,
        total_budget_ms in 10u64..=10_000,
        max_probes in 0usize..=6,
        started in 0u64..=1_000_000,
    ) {
        let policy = sample_policy(probe_deadline_ms, total_budget_ms, max_probes, 60_000, 1_000, 30_000);
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-d", &policy, &memory, started);

        if max_probes == 0 {
            prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
            prop_assert!(neg.next_probe(started).is_none());
            return Ok(());
        }

        let budget_end = started.saturating_add(total_budget_ms);
        let mut now = started;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(neg.probes() <= max_probes);
            now = probe.deadline;
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
        prop_assert!(neg.probes() <= max_probes);
    }

    #[test]
    fn late_connected_counts_as_failure_and_remembered_transport_falls_back(
        started in 1_000u64..=500_000,
        probe_deadline_ms in 50u64..=2_000,
        late_delta in 1u64..=500,
    ) {
        let total_budget_ms = probe_deadline_ms.saturating_mul(4).saturating_add(late_delta);
        let policy = sample_policy(probe_deadline_ms, total_budget_ms, 4, 60_000, 5_000, 60_000);
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-e", "wss", started);

        let mut neg = Negotiation::start("peer-e", &policy, &memory, started);
        prop_assert_eq!(neg.plan(), &["wss"]);

        let Some(first) = neg.next_probe(started) else {
            return Err(TestCaseError::fail("expected first probe for remembered transport"));
        };
        let late_now = first.deadline.saturating_add(late_delta);
        neg.report(&first, ProbeResult::Connected, late_now, &mut memory);

        // Late connection counts as failure and triggers one-time fallback plan extension.
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert!(memory.fresh_success("peer-e", &policy, late_now).is_none());
        prop_assert!(neg.plan().len() > 1);

        let Some(second) = neg.next_probe(late_now) else {
            return Err(TestCaseError::fail("expected fallback probe after remembered failure"));
        };
        prop_assert_ne!(second.transport.as_str(), "wss");
        neg.report(&second, ProbeResult::Connected, late_now, &mut memory);
        prop_assert_eq!(neg.state(), &NegotiationState::Connected(second.transport.clone()));
        prop_assert_eq!(
            memory.fresh_success("peer-e", &policy, late_now),
            Some(second.transport.as_str())
        );
    }
}
