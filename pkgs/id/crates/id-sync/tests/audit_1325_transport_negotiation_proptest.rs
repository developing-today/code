//! Property-based tests for `id_sync::transport_negotiation` fallback and backoff invariants.
//!
//! Covers `PeerMemory` fresh-success fast path, exponential capped backoff,
//! non-empty soonest-ready fallback plan, `Negotiation` probe count / time budget
//! enforcement, and late-connect deadline handling (`Refs #4406`, `Refs #25105`).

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
            "https-long-poll".to_owned(),
            "wss".to_owned(),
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
    #[test]
    fn proptest_fresh_success_wins_within_ttl_and_clears_on_failure(
        t0 in 0u64..10_000_000u64,
        ttl_ms in 1u64..600_000u64,
        idx in 0usize..4usize,
    ) {
        let policy = sample_policy(2_000, 10_000, 4, ttl_ms, 1_000, 16_000);
        let transport = policy.order[idx].clone();
        let mut memory = PeerMemory::new();

        memory.remember_success("peer-a", &transport, t0);
        prop_assert_eq!(
            memory.fresh_success("peer-a", &policy, t0),
            Some(transport.as_str())
        );
        prop_assert_eq!(memory.plan("peer-a", &policy, t0), vec![transport.clone()]);

        let at_expiry = t0.saturating_add(ttl_ms);
        prop_assert_eq!(
            memory.fresh_success("peer-a", &policy, at_expiry),
            Some(transport.as_str())
        );

        let past_expiry = at_expiry.saturating_add(1);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, past_expiry), None);
        // Deduplicated policy order (4 distinct transports, not 5).
        prop_assert_eq!(memory.plan("peer-a", &policy, past_expiry).len(), 4);

        // Recording failure on the remembered transport forgets it immediately.
        memory.remember_failure("peer-a", &transport, t0);
        prop_assert_eq!(memory.fresh_success("peer-a", &policy, t0), None);
    }

    #[test]
    fn proptest_backoff_doubles_capped_and_all_backing_off_keeps_soonest(
        t0 in 1_000u64..1_000_000u64,
        base_ms in 100u64..10_000u64,
        cap_mult in 1u64..16u64,
        failures in 1u32..10u32,
    ) {
        let cap_ms = base_ms.saturating_mul(cap_mult);
        let policy = sample_policy(2_000, 10_000, 4, 60_000, base_ms, cap_ms);
        let mut memory = PeerMemory::new();

        let mut prev_ready = 0u64;
        for step in 1..=failures {
            memory.remember_failure("peer-b", "iroh-direct", t0);
            let ready = memory.ready_at("peer-b", "iroh-direct", &policy);
            prop_assert!(ready >= prev_ready);
            prop_assert!(ready <= t0.saturating_add(cap_ms));
            let expected_shift = step.saturating_sub(1).min(32);
            let expected_backoff = base_ms.saturating_mul(1u64 << expected_shift).min(cap_ms);
            prop_assert_eq!(ready, t0.saturating_add(expected_backoff));
            prev_ready = ready;
        }

        // Fail all remaining transports at staggered later times so all are backing off.
        memory.remember_failure("peer-b", "iroh-relay", t0.saturating_add(10));
        memory.remember_failure("peer-b", "wss", t0.saturating_add(20));
        memory.remember_failure("peer-b", "https-long-poll", t0.saturating_add(30));

        let plan = memory.plan("peer-b", &policy, t0.saturating_add(31));
        prop_assert_eq!(plan.len(), 1);
    }

    #[test]
    fn proptest_negotiation_respects_max_probes_and_deadline_bounds(
        start_ms in 0u64..1_000_000u64,
        probe_deadline_ms in 100u64..5_000u64,
        total_budget_ms in 100u64..15_000u64,
        max_probes in 0usize..=6usize,
        step_ms in 1u64..1_000u64,
    ) {
        let policy = sample_policy(probe_deadline_ms, total_budget_ms, max_probes, 60_000, 500, 4_000);
        let mut memory = PeerMemory::new();
        let mut neg = Negotiation::start("peer-c", &policy, &memory, start_ms);
        let budget_end = start_ms.saturating_add(total_budget_ms);

        let mut now = start_ms;
        let mut ran = 0usize;
        while let Some(probe) = neg.next_probe(now) {
            prop_assert!(now < budget_end);
            prop_assert!(probe.deadline <= budget_end);
            prop_assert!(probe.deadline <= now.saturating_add(probe_deadline_ms));
            ran += 1;
            now = now.saturating_add(step_ms);
            neg.report(&probe, ProbeResult::Failed, now, &mut memory);
        }

        prop_assert_eq!(neg.probes(), ran);
        prop_assert!(ran <= max_probes);
        prop_assert_eq!(neg.state(), &NegotiationState::Exhausted);
    }

    #[test]
    fn proptest_late_connect_counts_as_failure_and_triggers_fallback(
        start_ms in 1_000u64..1_000_000u64,
        probe_deadline_ms in 500u64..4_000u64,
        late_extra_ms in 1u64..2_000u64,
    ) {
        let policy = sample_policy(probe_deadline_ms, 20_000, 4, 60_000, 500, 4_000);
        let mut memory = PeerMemory::new();
        memory.remember_success("peer-d", "wss", start_ms);

        let mut neg = Negotiation::start("peer-d", &policy, &memory, start_ms);
        prop_assert_eq!(neg.plan(), &["wss".to_owned()]);

        let Some(first_probe) = neg.next_probe(start_ms) else {
            return Err(TestCaseError::fail("expected first probe"));
        };
        let late_time = first_probe.deadline.saturating_add(late_extra_ms);
        neg.report(&first_probe, ProbeResult::Connected, late_time, &mut memory);

        // Late connect must not transition to Connected; fallback transports are appended.
        prop_assert_eq!(neg.state(), &NegotiationState::Probing);
        prop_assert!(neg.plan().len() > 1);

        // Next probe connecting on time transitions to Connected and updates PeerMemory.
        if let Some(second_probe) = neg.next_probe(late_time) {
            let on_time = second_probe.deadline;
            neg.report(&second_probe, ProbeResult::Connected, on_time, &mut memory);
            prop_assert_eq!(
                neg.state(),
                &NegotiationState::Connected(second_probe.transport.clone())
            );
            prop_assert_eq!(
                memory.fresh_success("peer-d", &policy, on_time),
                Some(second_probe.transport.as_str())
            );
        }
    }
}
