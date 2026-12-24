//! Property-based tests for `id_sync::relay_gate`.
//!
//! Covers validate-before-forward invariants: authorized forwarding preserves
//! envelope bytes and message ID, appends a single hop, suppresses repeats as
//! `Duplicate` and echoes as `AlreadyInChain`, refuses forged envelopes and
//! unauthorized origins without consuming dedupe capacity, enforces `max_hops`,
//! and bounds retained dedupe entries with exact eviction counts.

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn account_id(seed: u8) -> String {
    hex_encode(&signing_key(seed).verifying_key().to_bytes())
}

fn make_signed_message(
    origin_seed: u8,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    created_at: u64,
) -> Option<RelayedMessage> {
    ChainedEnvelope::signed(
        &signing_key(origin_seed),
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        created_at,
    )
    .ok()
    .map(RelayedMessage::new)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn authorized_message_forwards_once_then_dedupes_and_detects_echo_loop(
        relay_seed in 1u8..=120u8,
        origin_seed in 121u8..=250u8,
        sequence in 0u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..64),
        created_at in 1u64..1_000_000u64,
        received_at in 1u64..1_000_000u64,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-prop", &account_id(origin_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let Some(inbound) = make_signed_message(origin_seed, "group-prop", sequence, payload, created_at) else {
            return Err(TestCaseError::fail("signed envelope construction failed"));
        };
        let Ok(expected_id) = inbound.message_id() else {
            return Err(TestCaseError::fail("message_id failed"));
        };

        let first = gate.decide(&inbound, received_at);
        let GateDecision::Forward(out) = first else {
            return Err(TestCaseError::fail("expected Forward for authorized valid message"));
        };
        prop_assert_eq!(out.envelope.clone(), inbound.envelope.clone());
        prop_assert_eq!(out.message_id().ok(), Some(expected_id));
        prop_assert_eq!(out.hops.len(), 1);
        prop_assert_eq!(&out.hops[0].relay, &gate.relay_id());
        prop_assert!(out.hops[0].previous_hop.is_none());
        prop_assert_eq!(gate.forwarded(), 1);

        // Redelivery of the same inbound message is suppressed as Duplicate.
        prop_assert_eq!(
            gate.decide(&inbound, received_at.saturating_add(1)),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );
        // Echoing back our own forwarded message is refused as AlreadyInChain.
        prop_assert_eq!(
            gate.decide(&out, received_at.saturating_add(2)),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn forged_envelope_and_unauthorized_origin_refused_without_dedupe_consumption(
        relay_seed in 1u8..=80u8,
        allowed_seed in 81u8..=160u8,
        unauth_seed in 161u8..=240u8,
        sequence in 0u64..10_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..48),
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-prop", &account_id(allowed_seed));
        let mut gate = RelayGate::new(&signing_key(relay_seed), frontier);

        let Some(mut forged) = make_signed_message(allowed_seed, "group-prop", sequence, payload.clone(), 1_000) else {
            return Err(TestCaseError::fail("signed envelope construction failed"));
        };
        let mut tampered_bytes = payload.clone();
        tampered_bytes[0] ^= 0xFF;
        forged.envelope.content = ChainedContent::Inline {
            bytes: tampered_bytes,
        };
        prop_assert!(matches!(
            gate.decide(&forged, 2_000),
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 0);

        let Some(unauth) = make_signed_message(unauth_seed, "group-prop", sequence, payload, 1_000) else {
            return Err(TestCaseError::fail("signed envelope construction failed"));
        };
        prop_assert_eq!(
            gate.decide(&unauth, 2_000),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: account_id(unauth_seed),
                group: String::from("group-prop"),
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn hop_cap_and_dedupe_capacity_bounds_are_enforced(
        relay_a_seed in 1u8..=60u8,
        relay_b_seed in 61u8..=120u8,
        origin_seed in 121u8..=200u8,
        cap in 1usize..=6usize,
        extra in 1usize..=6usize,
    ) {
        let origin_id = account_id(origin_seed);

        // max_hops == 0 refuses every 0-hop message with CapReached.
        let mut f0 = AllowlistFrontier::new();
        f0.allow("group-cap", &origin_id);
        let mut zero_cap_gate = RelayGate::with_max_hops(&signing_key(relay_a_seed), f0, 0);
        let Some(msg0) = make_signed_message(origin_seed, "group-cap", 0, vec![1, 2, 3], 1_000) else {
            return Err(TestCaseError::fail("signed envelope construction failed"));
        };
        prop_assert_eq!(
            zero_cap_gate.decide(&msg0, 2_000),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
        prop_assert_eq!(zero_cap_gate.forwarded(), 0);

        // max_hops == 1 forwards hop 1 on relay A, then relay B refuses with CapReached.
        let mut f1 = AllowlistFrontier::new();
        f1.allow("group-cap", &origin_id);
        let mut gate_a = RelayGate::with_max_hops(&signing_key(relay_a_seed), f1, 1);
        let mut f2 = AllowlistFrontier::new();
        f2.allow("group-cap", &origin_id);
        let mut gate_b = RelayGate::with_max_hops(&signing_key(relay_b_seed), f2, 1);

        let GateDecision::Forward(hop1) = gate_a.decide(&msg0, 2_000) else {
            return Err(TestCaseError::fail("expected Forward on hop 1"));
        };
        prop_assert_eq!(
            gate_b.decide(&hop1, 2_001),
            GateDecision::Refuse(GateRefusal::CapReached)
        );

        // Bounded dedupe set never exceeds cap and tracks exact evictions.
        let mut fd = AllowlistFrontier::new();
        fd.allow("group-dedupe", &origin_id);
        let mut bounded = RelayGate::with_dedupe_capacity(&signing_key(relay_a_seed), fd, cap);
        let total = cap + extra;
        for seq in 0..total {
            let Some(m) = make_signed_message(origin_seed, "group-dedupe", seq as u64, vec![seq as u8], 1_000) else {
                return Err(TestCaseError::fail("signed envelope construction failed"));
            };
            prop_assert!(matches!(bounded.decide(&m, 2_000 + seq as u64), GateDecision::Forward(_)));
        }
        prop_assert_eq!(bounded.dedupe_capacity(), cap);
        prop_assert_eq!(bounded.dedupe_len(), cap);
        prop_assert_eq!(bounded.evicted_count(), extra as u64);
    }
}
