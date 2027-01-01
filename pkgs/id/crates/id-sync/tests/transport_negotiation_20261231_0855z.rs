//! ABI.md drift-audit note (2027-01-01): pure Rust host-side integration test.
//! Verifies `id_sync::transport_negotiation` fallback policy, backoff, and
//! deadline enforcement only; defines no `wasm32` `web_*` exports, `plaza_*`
//! guest ABI v1 symbols, or `roc_init`/`roc_update`/`roc_view` stdio callbacks.
#![forbid(unsafe_code)]
//! Integration tests for `id_sync::transport_negotiation` (#23083).
//!
//! Covers policy deduplication, fresh per-peer success memory and TTL expiry,
//! exponential failure backoff with cap and all-backing-off soonest selection,
//! one-shot fallback from a stale/broken remembered transport, late-connection
//! deadline enforcement, and total-budget / `max_probes` bounds.

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_policy() -> FallbackPolicy {
    FallbackPolicy {
        order: vec![
            "iroh-direct".to_string(),
            "iroh-relay".to_string(),
            "wss".to_string(),
            "iroh-relay".to_string(),
        ],
        probe_deadline_ms: 500,
        total_budget_ms: 1_200,
        max_probes: 3,
        memory_ttl_ms: 10_000,
        backoff_base_ms: 1_000,
        backoff_cap_ms: 4_000,
    }
}

#[test]
fn peer_memory_deduplicates_policy_and_honors_fresh_success_ttl() {
    let policy = sample_policy();
    let mut memory = PeerMemory::new();

    assert_eq!(
        memory.plan("peer-1", &policy, 1_000),
        vec![
            "iroh-direct".to_string(),
            "iroh-relay".to_string(),
            "wss".to_string(),
        ]
    );

    memory.remember_success("peer-1", "wss", 1_000);
    assert_eq!(memory.fresh_success("peer-1", &policy, 11_000), Some("wss"));
    assert_eq!(
        memory.plan("peer-1", &policy, 11_000),
        vec!["wss".to_string()]
    );

    // Past memory_ttl_ms (10_000ms), memory expires and full policy order returns.
    assert_eq!(memory.fresh_success("peer-1", &policy, 11_001), None);
    assert_eq!(
        memory.plan("peer-1", &policy, 11_001),
        vec![
            "iroh-direct".to_string(),
            "iroh-relay".to_string(),
            "wss".to_string(),
        ]
    );

    // Remembered transport not present in the active policy is ignored.
    let mut narrow_policy = policy;
    narrow_policy.order = vec!["iroh-direct".to_string()];
    assert_eq!(memory.fresh_success("peer-1", &narrow_policy, 2_000), None);
}

#[test]
fn exponential_backoff_caps_and_picks_soonest_when_all_transports_backing_off() {
    let policy = sample_policy();
    let mut memory = PeerMemory::new();

    // 1st failure: +1_000ms; 2nd: +2_000ms; 3rd: +4_000ms; 4th: capped at +4_000ms.
    memory.remember_failure("peer-2", "iroh-direct", 100);
    assert_eq!(memory.ready_at("peer-2", "iroh-direct", &policy), 1_100);
    memory.remember_failure("peer-2", "iroh-direct", 200);
    assert_eq!(memory.ready_at("peer-2", "iroh-direct", &policy), 2_200);
    memory.remember_failure("peer-2", "iroh-direct", 300);
    assert_eq!(memory.ready_at("peer-2", "iroh-direct", &policy), 4_300);
    memory.remember_failure("peer-2", "iroh-direct", 400);
    assert_eq!(memory.ready_at("peer-2", "iroh-direct", &policy), 4_400);

    // While iroh-direct is backing off, ready transports are planned first.
    assert_eq!(
        memory.plan("peer-2", &policy, 500),
        vec!["iroh-relay".to_string(), "wss".to_string()]
    );

    // Fail remaining transports with staggered timestamps so wss is ready soonest.
    memory.remember_failure("peer-2", "iroh-relay", 900);
    memory.remember_failure("peer-2", "wss", 600);
    assert_eq!(memory.ready_at("peer-2", "iroh-relay", &policy), 1_900);
    assert_eq!(memory.ready_at("peer-2", "wss", &policy), 1_600);

    assert_eq!(
        memory.plan("peer-2", &policy, 1_000),
        vec!["wss".to_string()]
    );

    // A success clears prior failure backoff for that transport.
    memory.remember_success("peer-2", "iroh-direct", 1_050);
    assert_eq!(memory.ready_at("peer-2", "iroh-direct", &policy), 0);
}

#[test]
fn failed_remembered_transport_falls_back_to_remaining_policy_order() -> TestResult {
    let policy = sample_policy();
    let mut memory = PeerMemory::new();
    memory.remember_success("peer-3", "wss", 1_000);

    let mut neg = Negotiation::start("peer-3", &policy, &memory, 2_000);
    assert_eq!(neg.plan(), &["wss".to_string()]);
    assert_eq!(neg.state(), &NegotiationState::Probing);

    let Some(first) = neg.next_probe(2_000) else {
        return Err("expected remembered transport probe".into());
    };
    assert_eq!(first.transport, "wss");
    assert_eq!(first.deadline, 2_500);

    neg.report(&first, ProbeResult::Failed, 2_100, &mut memory);
    assert_eq!(neg.state(), &NegotiationState::Probing);
    assert_eq!(
        neg.plan(),
        &[
            "wss".to_string(),
            "iroh-direct".to_string(),
            "iroh-relay".to_string(),
        ]
    );

    let Some(second) = neg.next_probe(2_100) else {
        return Err("expected fallback probe".into());
    };
    assert_eq!(second.transport, "iroh-direct");
    neg.report(&second, ProbeResult::Connected, 2_300, &mut memory);

    assert_eq!(
        neg.state(),
        &NegotiationState::Connected("iroh-direct".to_string())
    );
    assert_eq!(neg.probes(), 2);
    assert_eq!(neg.next_probe(2_300), None);
    assert_eq!(
        memory.fresh_success("peer-3", &policy, 2_300),
        Some("iroh-direct")
    );
    Ok(())
}

#[test]
fn late_connection_budget_clamp_and_zero_probe_policy_exhaust_cleanly() -> TestResult {
    let mut zero_probe_policy = sample_policy();
    zero_probe_policy.max_probes = 0;
    let mut memory = PeerMemory::new();
    let mut zero_neg = Negotiation::start("peer-4", &zero_probe_policy, &memory, 0);
    assert_eq!(zero_neg.state(), &NegotiationState::Exhausted);
    assert_eq!(zero_neg.next_probe(0), None);

    let policy = sample_policy();
    let mut neg = Negotiation::start("peer-4", &policy, &memory, 1_000);
    // Budget ends at 1_000 + 1_200 = 2_200.
    let Some(p1) = neg.next_probe(1_000) else {
        return Err("expected first probe".into());
    };
    assert_eq!(p1.deadline, 1_500);
    // Connected AFTER deadline (1_501 > 1_500) counts as failure.
    neg.report(&p1, ProbeResult::Connected, 1_501, &mut memory);
    assert_eq!(neg.state(), &NegotiationState::Probing);

    // Next probe at 1_900 has deadline clamped to total budget end (2_200).
    let Some(p2) = neg.next_probe(1_900) else {
        return Err("expected second probe".into());
    };
    assert_eq!(p2.deadline, 2_200);
    neg.report(&p2, ProbeResult::Failed, 2_200, &mut memory);

    // At budget end (2_200), negotiation exhausts without starting a 3rd probe.
    assert_eq!(neg.next_probe(2_200), None);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);
    assert_eq!(neg.probes(), 2);
    Ok(())
}
