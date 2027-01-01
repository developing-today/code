//! Integration tests for `id_sync::transport_negotiation` (Refs #23083).

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};

fn sample_policy() -> FallbackPolicy {
    FallbackPolicy {
        order: vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
            "iroh-direct".to_owned(),
        ],
        probe_deadline_ms: 200,
        total_budget_ms: 500,
        max_probes: 3,
        memory_ttl_ms: 1_000,
        backoff_base_ms: 100,
        backoff_cap_ms: 300,
    }
}

#[test]
fn peer_memory_uses_fresh_success_alone_and_deduplicates_policy_order_after_ttl() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();

    assert_eq!(
        mem.plan("peer-1", &policy, 100),
        vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
        ]
    );

    mem.remember_success("peer-1", "wss", 100);
    assert_eq!(mem.fresh_success("peer-1", &policy, 1_100), Some("wss"));
    assert_eq!(mem.plan("peer-1", &policy, 1_100), vec!["wss".to_owned()]);

    // Expired after memory_ttl_ms -> falls back to deduplicated policy order.
    assert_eq!(mem.fresh_success("peer-1", &policy, 1_101), None);
    assert_eq!(
        mem.plan("peer-1", &policy, 1_101),
        vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
        ]
    );
}

#[test]
fn exponential_backoff_caps_and_selects_soonest_ready_when_all_backing_off() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();

    // Consecutive failures double: 100, 200, capped at 300.
    mem.remember_failure("peer-1", "iroh-direct", 1_000);
    assert_eq!(mem.ready_at("peer-1", "iroh-direct", &policy), 1_100);
    mem.remember_failure("peer-1", "iroh-direct", 1_100);
    assert_eq!(mem.ready_at("peer-1", "iroh-direct", &policy), 1_300);
    mem.remember_failure("peer-1", "iroh-direct", 1_300);
    assert_eq!(mem.ready_at("peer-1", "iroh-direct", &policy), 1_600);

    // Put remaining transports into backoff with wss ready soonest (at 1_450).
    mem.remember_failure("peer-1", "iroh-relay", 1_400);
    mem.remember_failure("peer-1", "wss", 1_350);

    assert_eq!(mem.plan("peer-1", &policy, 1_410), vec!["wss".to_owned()]);

    // Success clears backoff for that transport.
    mem.remember_success("peer-1", "iroh-direct", 1_600);
    assert_eq!(mem.ready_at("peer-1", "iroh-direct", &policy), 0);
}

#[test]
fn negotiation_falls_back_once_from_remembered_transport_and_enforces_deadlines() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();
    mem.remember_success("peer-1", "wss", 1_000);

    let mut neg = Negotiation::start("peer-1", &policy, &mem, 1_100);
    assert_eq!(neg.state(), &NegotiationState::Probing);
    assert_eq!(neg.plan(), &["wss".to_owned()]);

    let p1 = neg.next_probe(1_100);
    assert!(p1.is_some());
    if let Some(probe) = p1 {
        assert_eq!(probe.transport, "wss");
        assert_eq!(probe.deadline, 1_300);
        // Connected AFTER probe.deadline counts as failure and expands fallback plan.
        neg.report(&probe, ProbeResult::Connected, 1_301, &mut mem);
    }
    assert_eq!(neg.state(), &NegotiationState::Probing);
    assert_eq!(
        neg.plan(),
        &[
            "wss".to_owned(),
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
        ]
    );

    // Next probe deadline is clamped to started (1_100) + total_budget_ms (500) = 1_600.
    let p2 = neg.next_probe(1_450);
    assert!(p2.is_some());
    if let Some(probe) = p2 {
        assert_eq!(probe.transport, "iroh-direct");
        assert_eq!(probe.deadline, 1_600);
        neg.report(&probe, ProbeResult::Connected, 1_550, &mut mem);
    }
    assert_eq!(
        neg.state(),
        &NegotiationState::Connected("iroh-direct".to_owned())
    );
    assert_eq!(neg.probes(), 2);
    assert_eq!(neg.next_probe(1_560), None);
    assert_eq!(
        mem.fresh_success("peer-1", &policy, 1_560),
        Some("iroh-direct")
    );
}

#[test]
fn negotiation_exhausts_on_zero_max_probes_or_budget_expiry() {
    let mut zero_probes = sample_policy();
    zero_probes.max_probes = 0;
    let mem = PeerMemory::new();
    let mut neg_zero = Negotiation::start("peer-1", &zero_probes, &mem, 100);
    assert_eq!(neg_zero.state(), &NegotiationState::Exhausted);
    assert_eq!(neg_zero.next_probe(100), None);

    let policy = sample_policy();
    let mut neg_budget = Negotiation::start("peer-1", &policy, &mem, 100);
    assert_eq!(neg_budget.next_probe(600), None);
    assert_eq!(neg_budget.state(), &NegotiationState::Exhausted);
}
