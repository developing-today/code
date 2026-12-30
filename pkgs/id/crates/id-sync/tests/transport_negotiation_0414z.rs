//! Integration contract tests for `id_sync::transport_negotiation` (#23083).
//!
//! Exercises per-peer transport memory TTL freshness, exponential failure
//! backoff with cap, soonest-ready fallback when all transports are backing
//! off, and `Negotiation` total-budget and max-probes enforcement.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};

fn default_policy() -> FallbackPolicy {
    FallbackPolicy {
        order: vec![
            String::from("iroh-direct"),
            String::from("iroh-relay"),
            String::from("wss"),
            String::from("iroh-direct"), // duplicate should be ignored
        ],
        probe_deadline_ms: 1_000,
        total_budget_ms: 2_500,
        max_probes: 3,
        memory_ttl_ms: 10_000,
        backoff_base_ms: 500,
        backoff_cap_ms: 4_000,
    }
}

#[test]
fn fresh_peer_memory_plans_single_transport_and_falls_back_on_failure() {
    let policy = default_policy();
    let mut mem = PeerMemory::new();
    mem.remember_success("peer-a", "iroh-relay", 1_000);

    assert_eq!(
        mem.fresh_success("peer-a", &policy, 11_000),
        Some("iroh-relay")
    );
    assert_eq!(mem.fresh_success("peer-a", &policy, 11_001), None);
    assert_eq!(
        mem.plan("peer-a", &policy, 2_000),
        vec![String::from("iroh-relay")]
    );

    let mut neg = Negotiation::start("peer-a", &policy, &mem, 2_000);
    assert_eq!(neg.state(), &NegotiationState::Probing);
    assert_eq!(neg.plan(), &[String::from("iroh-relay")]);

    let first = neg.next_probe(2_000);
    assert!(first.is_some());
    if let Some(probe) = first {
        assert_eq!(probe.transport, "iroh-relay");
        assert_eq!(probe.deadline, 3_000);
        neg.report(&probe, ProbeResult::Failed, 2_400, &mut mem);
    }

    assert_eq!(mem.fresh_success("peer-a", &policy, 2_400), None);
    let second = neg.next_probe(2_400);
    assert!(second.is_some());
    if let Some(probe) = second {
        assert_eq!(probe.transport, "iroh-direct");
        neg.report(&probe, ProbeResult::Connected, 2_600, &mut mem);
    }

    assert_eq!(
        neg.state(),
        &NegotiationState::Connected(String::from("iroh-direct"))
    );
    assert_eq!(neg.probes(), 2);
    assert_eq!(
        mem.fresh_success("peer-a", &policy, 2_600),
        Some("iroh-direct")
    );
}

#[test]
fn exponential_backoff_caps_and_selects_soonest_ready_when_all_backing_off() {
    let policy = default_policy();
    let mut mem = PeerMemory::new();

    // Backoff doubles: 500 -> 1000 -> 2000 -> 4000 (cap) -> 4000.
    mem.remember_failure("peer-b", "iroh-direct", 1_000);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 1_500);
    mem.remember_failure("peer-b", "iroh-direct", 1_500);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 2_500);
    mem.remember_failure("peer-b", "iroh-direct", 2_500);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 4_500);
    mem.remember_failure("peer-b", "iroh-direct", 4_500);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 8_500);
    mem.remember_failure("peer-b", "iroh-direct", 8_500);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 12_500);

    // Put the other two transports in backoff with wss ready soonest (10_500).
    mem.remember_failure("peer-b", "iroh-relay", 11_000); // ready at 11_500
    mem.remember_failure("peer-b", "wss", 10_000); // ready at 10_500

    assert_eq!(
        mem.plan("peer-b", &policy, 10_100),
        vec![String::from("wss")]
    );
}

#[test]
fn negotiation_enforces_total_budget_late_connection_and_max_probes() {
    let mut policy = default_policy();
    policy.max_probes = 0;
    let mem = PeerMemory::new();
    let zero_neg = Negotiation::start("peer-c", &policy, &mem, 1_000);
    assert_eq!(zero_neg.state(), &NegotiationState::Exhausted);

    policy.max_probes = 2;
    policy.total_budget_ms = 1_500;
    let mut mem = PeerMemory::new();
    let mut neg = Negotiation::start("peer-c", &policy, &mem, 1_000);

    // First probe connects AFTER its deadline (2_001 > 2_000) -> treated as failure.
    let p1 = neg.next_probe(1_000);
    assert!(p1.is_some());
    if let Some(probe) = p1 {
        assert_eq!(probe.deadline, 2_000);
        neg.report(&probe, ProbeResult::Connected, 2_001, &mut mem);
    }
    assert_eq!(neg.state(), &NegotiationState::Probing);

    // Second probe deadline is clamped to budget_end (1_000 + 1_500 = 2_500).
    let p2 = neg.next_probe(2_100);
    assert!(p2.is_some());
    if let Some(probe) = p2 {
        assert_eq!(probe.deadline, 2_500);
        neg.report(&probe, ProbeResult::Failed, 2_400, &mut mem);
    }

    // Max probes (2) reached -> next_probe transitions to Exhausted.
    assert_eq!(neg.next_probe(2_400), None);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);
    assert_eq!(neg.probes(), 2);
}
