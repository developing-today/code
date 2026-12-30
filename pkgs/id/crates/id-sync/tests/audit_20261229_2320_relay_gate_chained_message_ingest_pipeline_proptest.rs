//! Property-based integration tests for the `chained_message` + `relay_gate` +
//! `relay_ingest` signed relay forwarding, dedupe/eviction, hop-bound, loop
//! prevention, and ingest telemetry pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use id_sync::relay_ingest::RelayIngestMetrics;
use proptest::prelude::*;

fn make_signed_msg(
    origin_key: &SigningKey,
    group: &str,
    seq: u64,
    payload: Vec<u8>,
    at: u64,
) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        seq,
        Vec::new(),
        "sync.op",
        ChainedContent::Inline { bytes: payload },
        at,
    )
    .unwrap();
    RelayedMessage::new(env)
}

proptest! {
    #[test]
    fn relay_gate_enforces_authorization_dedupe_loop_and_hop_cap(
        origin_seed in any::<[u8; 32]>(),
        relay_a_seed in any::<[u8; 32]>(),
        relay_b_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        seq in 1u64..10_000,
        at in 100u64..100_000,
    ) {
        prop_assume!(origin_seed != relay_a_seed && relay_a_seed != relay_b_seed && origin_seed != relay_b_seed);

        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_a_key = SigningKey::from_bytes(&relay_a_seed);
        let relay_b_key = SigningKey::from_bytes(&relay_b_seed);

        let msg = make_signed_msg(&origin_key, "group-alpha", seq, payload, at);
        let origin_id = msg.envelope.origin.clone();

        // 1. Unauthorized origin is refused with NotAuthorized before dedupe tracking.
        let mut gate_a = RelayGate::with_max_hops(&relay_a_key, AllowlistFrontier::new(), 2);
        let unauthorized = gate_a.decide(&msg, at + 1);
        prop_assert!(!unauthorized.is_forward());
        prop_assert!(matches!(
            unauthorized.refusal(),
            Some(GateRefusal::NotAuthorized { .. })
        ), "expected the asserted variant");;
        prop_assert_eq!(gate_a.forwarded(), 0);
        prop_assert_eq!(gate_a.dedupe_len(), 0);

        // 2. Authorize origin -> Relay A forwards and appends its hop, preserving message_id.
        gate_a.frontier_mut().allow("group-alpha", &origin_id);
        prop_assert_eq!(gate_a.frontier().group_count(), 1);
        prop_assert_eq!(gate_a.frontier().member_count("group-alpha"), 1);

        let GateDecision::Forward(fwd_a) = gate_a.decide(&msg, at + 2) else {
            return Err(TestCaseError::fail("expected Forward at Relay A"));
        };
        prop_assert_eq!(fwd_a.hops.len(), 1);
        prop_assert_eq!(fwd_a.message_id().unwrap(), msg.message_id().unwrap());
        prop_assert_eq!(gate_a.forwarded(), 1);
        prop_assert_eq!(gate_a.dedupe_len(), 1);

        // 3. Re-presenting original message to Relay A is refused as Duplicate.
        prop_assert_eq!(
            gate_a.decide(&msg, at + 3),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );

        // 4. Presenting already-hopped message back to Relay A triggers loop/duplicate refusal.
        let back_to_a = gate_a.decide(&fwd_a, at + 4);
        prop_assert!(!back_to_a.is_forward());
        prop_assert!(matches!(
            back_to_a.refusal(),
            Some(GateRefusal::AlreadyInChain | GateRefusal::Duplicate)
        ), "expected the asserted variant");;

        // 5. Relay B with max_hops = 1 refuses fwd_a (which already has 1 hop) with CapReached.
        let mut frontier_b = AllowlistFrontier::new();
        frontier_b.allow("group-alpha", &origin_id);
        let mut gate_b_tight = RelayGate::with_max_hops(&relay_b_key, frontier_b.clone(), 1);
        prop_assert_eq!(
            gate_b_tight.decide(&fwd_a, at + 5),
            GateDecision::Refuse(GateRefusal::CapReached)
        );

        // 6. Relay B with max_hops = 2 forwards fwd_a, appending a 2nd hop.
        let mut gate_b = RelayGate::with_max_hops(&relay_b_key, frontier_b, 2);
        let GateDecision::Forward(fwd_b) = gate_b.decide(&fwd_a, at + 5) else {
            return Err(TestCaseError::fail("expected Forward at Relay B"));
        };
        prop_assert_eq!(fwd_b.hops.len(), 2);
        prop_assert_eq!(fwd_b.message_id().unwrap(), msg.message_id().unwrap());
    }

    #[test]
    fn relay_gate_dedupe_limit_bounds_memory_and_evicts_oldest(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        cap in 2usize..8,
        extra in 1usize..6,
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let first = make_signed_msg(&origin_key, "g", 1, vec![1u8], 100);
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("g", &first.envelope.origin);
        let mut gate = RelayGate::new(&relay_key, frontier).with_dedupe_limit(cap);
        prop_assert_eq!(gate.dedupe_capacity(), cap);

        let total = cap + extra;
        for i in 1..=(total as u64) {
            let m = make_signed_msg(&origin_key, "g", i, vec![(i & 0xFF) as u8], 100 + i);
            let dec = gate.decide(&m, 200 + i);
            prop_assert!(dec.is_forward());
            prop_assert!(gate.dedupe_len() <= cap);
        }

        prop_assert!(gate.is_dedupe_full());
        prop_assert_eq!(gate.dedupe_len(), cap);
        prop_assert_eq!(gate.dedupe_remaining(), 0);
        prop_assert_eq!(gate.evicted_count(), extra as u64);
    }

    #[test]
    fn relay_ingest_metrics_rates_and_deltas_are_consistent(
        fwd1 in 0u64..1_000,
        dup1 in 0u64..1_000,
        dec1 in 0u64..1_000,
        bnd1 in 0u64..1_000,
        gate1 in 0u64..1_000,
        dfwd in 0u64..500,
        ddup in 0u64..500,
        dgate in 0u64..500,
    ) {
        let m1 = RelayIngestMetrics {
            forwarded: fwd1,
            duplicates: dup1,
            decode_refused: dec1,
            boundary_refused: bnd1,
            gate_refused: gate1,
        };
        prop_assert_eq!(m1.total_refused(), dec1 + bnd1 + gate1);
        prop_assert_eq!(m1.total_received(), fwd1 + dup1 + dec1 + bnd1 + gate1);
        prop_assert_eq!(m1.is_empty(), m1.total_received() == 0);
        prop_assert!(m1.acceptance_rate_bps() <= 10_000);
        prop_assert!(m1.refusal_rate_bps() <= 10_000);
        prop_assert!(m1.acceptance_rate_bps() + m1.refusal_rate_bps() <= 10_000);

        let m2 = RelayIngestMetrics {
            forwarded: fwd1 + dfwd,
            duplicates: dup1 + ddup,
            decode_refused: dec1,
            boundary_refused: bnd1,
            gate_refused: gate1 + dgate,
        };
        let delta = m2.delta_since(&m1);
        prop_assert_eq!(delta.forwarded, dfwd);
        prop_assert_eq!(delta.duplicates, ddup);
        prop_assert_eq!(delta.decode_refused, 0);
        prop_assert_eq!(delta.boundary_refused, 0);
        prop_assert_eq!(delta.gate_refused, dgate);
    }
}
