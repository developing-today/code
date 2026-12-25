//! Defensive offline-replay verification suite for `id_sync::transport_negotiation` (Refs #23083).
//!
//! Validates fresh peer-memory TTL boundaries and policy-revocation filtering,
//! exponential backoff doubling and cap with soonest-ready anti-starvation,
//! single fallback expansion on remembered-transport failure, total-budget and
//! max-probe enforcement, duplicate policy deduplication, and saturation under
//! clock skew or `u64::MAX` timestamps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::transport_negotiation::{
    FallbackPolicy, Negotiation, NegotiationState, PeerMemory, ProbeResult,
};

fn sample_policy() -> FallbackPolicy {
    FallbackPolicy {
        order: vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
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
fn fresh_memory_avoids_probing_theatre_until_ttl_expires_or_policy_removes_transport() {
    let mut policy = sample_policy();
    let mut mem = PeerMemory::new();
    mem.remember_success("peer-a", "wss", 1_000);

    // Inclusive TTL boundary: fresh at 1_000 + 10_000, stale at +10_001.
    assert_eq!(mem.fresh_success("peer-a", &policy, 11_000), Some("wss"));
    assert_eq!(mem.plan("peer-a", &policy, 11_000), vec!["wss".to_owned()]);
    assert_eq!(mem.fresh_success("peer-a", &policy, 11_001), None);
    assert_eq!(
        mem.plan("peer-a", &policy, 11_001),
        vec![
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
            "wss".to_owned(),
        ]
    );

    // If policy removes the remembered transport, fresh_success must refuse it.
    policy.order.retain(|t| t != "wss");
    assert_eq!(mem.fresh_success("peer-a", &policy, 1_500), None);
    assert_eq!(
        mem.plan("peer-a", &policy, 1_500),
        vec!["iroh-direct".to_owned(), "iroh-relay".to_owned()]
    );
}

#[test]
fn exponential_backoff_doubles_to_cap_and_soonest_ready_prevents_starvation() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();

    // Backoff doubles: 1000, 2000, 4000, then stays capped at 4000.
    mem.remember_failure("peer-b", "iroh-direct", 100);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 1_100);
    mem.remember_failure("peer-b", "iroh-direct", 200);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 2_200);
    mem.remember_failure("peer-b", "iroh-direct", 300);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 4_300);
    mem.remember_failure("peer-b", "iroh-direct", 400);
    assert_eq!(mem.ready_at("peer-b", "iroh-direct", &policy), 4_400);

    // Backing off transports are skipped while ready ones remain.
    mem.remember_failure("peer-b", "iroh-relay", 500); // ready at 1_500
    assert_eq!(mem.plan("peer-b", &policy, 600), vec!["wss".to_owned()]);

    // When every transport is backing off, plan returns the single soonest-ready transport.
    mem.remember_failure("peer-b", "wss", 800); // ready at 1_800
    assert_eq!(
        mem.plan("peer-b", &policy, 900),
        vec!["iroh-relay".to_owned()]
    );
}

#[test]
fn remembered_transport_failure_clears_last_good_and_falls_back_once() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();
    mem.remember_success("peer-c", "wss", 1_000);

    let mut neg = Negotiation::start("peer-c", &policy, &mem, 1_100);
    assert_eq!(neg.plan(), &["wss".to_owned()]);

    let p1 = neg.next_probe(1_100).expect("first probe");
    assert_eq!(p1.transport, "wss");
    neg.report(&p1, ProbeResult::Failed, 1_200, &mut mem);

    // Failure of remembered transport forgets last_good and appends remaining policy order once.
    assert_eq!(mem.fresh_success("peer-c", &policy, 1_200), None);
    assert_eq!(
        neg.plan(),
        &[
            "wss".to_owned(),
            "iroh-direct".to_owned(),
            "iroh-relay".to_owned(),
        ]
    );

    let p2 = neg.next_probe(1_200).expect("fallback probe");
    assert_eq!(p2.transport, "iroh-direct");
    neg.report(&p2, ProbeResult::Failed, 1_300, &mut mem);
    // Plan must not grow again after fallback already occurred.
    assert_eq!(neg.plan().len(), 3);
}

#[test]
fn probe_deadline_clamps_to_total_budget_and_exhausts_at_budget_or_max_probes() {
    let mut policy = sample_policy();
    policy.total_budget_ms = 900;
    policy.probe_deadline_ms = 500;
    policy.max_probes = 2;
    let mut mem = PeerMemory::new();

    let mut neg = Negotiation::start("peer-d", &policy, &mem, 1_000);
    let p1 = neg.next_probe(1_000).expect("probe 1");
    assert_eq!(p1.deadline, 1_500);
    neg.report(&p1, ProbeResult::Failed, 1_500, &mut mem);

    // Remaining total budget is 400ms (1_900 - 1_500), which clamps the 500ms probe deadline.
    let p2 = neg.next_probe(1_500).expect("probe 2");
    assert_eq!(p2.deadline, 1_900);
    assert_eq!(neg.probes(), 2);
    neg.report(&p2, ProbeResult::Failed, 1_800, &mut mem);

    // max_probes == 2 reached -> Exhausted.
    assert_eq!(neg.next_probe(1_800), None);
    assert_eq!(neg.state(), &NegotiationState::Exhausted);

    // Zero max_probes or empty policy immediately starts Exhausted.
    policy.max_probes = 0;
    let zero_neg = Negotiation::start("peer-d", &policy, &mem, 2_000);
    assert_eq!(zero_neg.state(), &NegotiationState::Exhausted);
}

#[test]
fn duplicate_policy_entries_deduplicated_and_success_clears_failure_backoff() {
    let mut policy = sample_policy();
    policy.order = vec![
        "iroh-direct".to_owned(),
        "iroh-direct".to_owned(),
        "wss".to_owned(),
        "iroh-direct".to_owned(),
    ];
    let mut mem = PeerMemory::new();
    mem.remember_failure("peer-e", "wss", 100);
    assert!(mem.ready_at("peer-e", "wss", &policy) > 100);

    // Deduped order with wss backing off leaves only iroh-direct.
    assert_eq!(
        mem.plan("peer-e", &policy, 200),
        vec!["iroh-direct".to_owned()]
    );

    let mut neg = Negotiation::start("peer-e", &policy, &mem, 2_000);
    assert_eq!(neg.plan(), &["iroh-direct".to_owned(), "wss".to_owned()]);
    let p1 = neg.next_probe(2_000).expect("probe 1");
    neg.report(&p1, ProbeResult::Failed, 2_100, &mut mem);
    let p2 = neg.next_probe(2_100).expect("probe 2");
    assert_eq!(p2.transport, "wss");
    neg.report(&p2, ProbeResult::Connected, 2_200, &mut mem);

    // Connecting clears prior failure backoff and terminates probing.
    assert_eq!(neg.state(), &NegotiationState::Connected("wss".to_owned()));
    assert_eq!(neg.next_probe(2_200), None);
    assert_eq!(mem.ready_at("peer-e", "wss", &policy), 0);
}

#[test]
fn clock_skew_and_u64_max_saturation_never_panic_or_wrap() {
    let policy = sample_policy();
    let mut mem = PeerMemory::new();
    mem.remember_success("peer-f", "iroh-direct", 5_000);

    // Backward clock skew (now < recorded_at) saturates to 0 elapsed and does not underflow.
    assert_eq!(
        mem.fresh_success("peer-f", &policy, 4_000),
        Some("iroh-direct")
    );

    // Repeated failures past 32 shifts and timestamps near u64::MAX saturate safely.
    for _ in 0..40 {
        mem.remember_failure("peer-f", "iroh-relay", u64::MAX - 10);
    }
    assert_eq!(mem.ready_at("peer-f", "iroh-relay", &policy), u64::MAX);

    let mut neg = Negotiation::start("peer-f", &policy, &mem, u64::MAX - 50);
    let p1 = neg.next_probe(u64::MAX - 50).expect("probe near u64::MAX");
    assert_eq!(p1.deadline, u64::MAX);
}
