//! Property-based tests for `id_sync::relay_gate`.
//!
//! Covers secret-redacting `Debug`, validate-before-forward ordering,
//! authorization/dedupe/loop/hop-cap invariants, and bounded dedupe eviction.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn make_message(
    origin_key: &SigningKey,
    group: &str,
    sequence: u64,
    payload: Vec<u8>,
    at: u64,
) -> RelayedMessage {
    let env = ChainedEnvelope::signed(
        origin_key,
        group,
        sequence,
        Vec::new(),
        "durable",
        ChainedContent::Inline { bytes: payload },
        at,
    )
    .unwrap();
    RelayedMessage::new(env)
}

proptest! {
    #[test]
    fn debug_redacts_relay_secret_and_exposes_relay_id(seed in any::<[u8; 32]>()) {
        let relay_key = SigningKey::from_bytes(&seed);
        let gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let debug_str = format!("{gate:?}");
        let secret_hex = hex_bytes(&seed);
        prop_assert!(debug_str.contains("RelayGate"));
        prop_assert!(debug_str.contains("<redacted>"));
        prop_assert!(debug_str.contains(&gate.relay_id()));
        prop_assert!(!debug_str.contains(&secret_hex));
    }

    #[test]
    fn authorized_forward_then_duplicate_and_echo_loop_stop(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        sequence in 1u64..10_000,
        at in 1u64..1_000_000,
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(origin_seed != relay_seed);
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_bytes(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-a", &origin_id);
        let mut gate = RelayGate::new(&relay_key, frontier);

        let msg = make_message(&origin_key, "group-a", sequence, payload, at);
        let forwarded = match gate.decide(&msg, at.saturating_add(1)) {
            GateDecision::Forward(out) => out,
            GateDecision::Refuse(reason) => {
                prop_assert!(false, "expected Forward, got Refuse({reason:?})");
                unreachable!()
            }
        };

        prop_assert_eq!(&forwarded.envelope, &msg.envelope);
        prop_assert_eq!(forwarded.hops.len(), 1);
        let relay_id = gate.relay_id();
        prop_assert_eq!(forwarded.hops[0].relay.as_str(), relay_id.as_str());
        prop_assert_eq!(gate.forwarded(), 1);

        // Redelivering the original message hits Duplicate without changing count.
        prop_assert_eq!(
            gate.decide(&msg, at.saturating_add(2)),
            GateDecision::Refuse(GateRefusal::Duplicate)
        );
        prop_assert_eq!(gate.forwarded(), 1);

        // Echoing the forwarded message carrying our own hop hits AlreadyInChain.
        prop_assert_eq!(
            gate.decide(&forwarded, at.saturating_add(3)),
            GateDecision::Refuse(GateRefusal::AlreadyInChain)
        );
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn unauthorized_and_tampered_messages_never_occupy_dedupe(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        sequence in 1u64..10_000,
        at in 1u64..1_000_000,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let origin_id = hex_bytes(&origin_key.verifying_key().to_bytes());

        let mut gate = RelayGate::new(&relay_key, AllowlistFrontier::new());
        let msg = make_message(&origin_key, "group-secret", sequence, b"ping".to_vec(), at);

        prop_assert_eq!(
            gate.decide(&msg, at),
            GateDecision::Refuse(GateRefusal::NotAuthorized {
                origin: origin_id,
                group: "group-secret".to_owned(),
            })
        );
        prop_assert_eq!(gate.forwarded(), 0);

        let mut tampered = msg;
        tampered.envelope.sequence = tampered.envelope.sequence.saturating_add(1);
        prop_assert!(matches!(
            gate.decide(&tampered, at),
            GateDecision::Refuse(GateRefusal::InvalidEnvelope(_))
        ));
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn hop_cap_and_dedupe_capacity_bounds_hold(
        cap in 1usize..=6,
        extra in 1usize..=8,
        max_hops in 0usize..=3,
    ) {
        let origin_key = SigningKey::from_bytes(&[11u8; 32]);
        let relay_key = SigningKey::from_bytes(&[22u8; 32]);
        let origin_id = hex_bytes(&origin_key.verifying_key().to_bytes());

        let mut frontier = AllowlistFrontier::new();
        frontier.allow("group-cap", &origin_id);
        let mut gate = RelayGate::with_dedupe_capacity(&relay_key, frontier.clone(), cap);

        let total_msgs = cap.saturating_add(extra);
        for seq in 1..=(total_msgs as u64) {
            let msg = make_message(&origin_key, "group-cap", seq, b"data".to_vec(), seq);
            prop_assert!(matches!(gate.decide(&msg, seq), GateDecision::Forward(_)));
        }
        prop_assert_eq!(gate.dedupe_capacity(), cap);
        prop_assert_eq!(gate.dedupe_len(), cap);
        prop_assert_eq!(gate.evicted_count(), extra as u64);

        // Build a message with exactly `max_hops` distinct upstream relay hops.
        let mut capped_msg = make_message(&origin_key, "group-cap", 99_999, b"cap".to_vec(), 1);
        for i in 0..max_hops {
            let hop_key = SigningKey::from_bytes(&[(i as u8).saturating_add(50); 32]);
            capped_msg.append_hop(&hop_key, (i as u64).saturating_add(2)).unwrap();
        }
        let mut hop_gate = RelayGate::with_max_hops(&relay_key, frontier, max_hops);
        prop_assert_eq!(
            hop_gate.decide(&capped_msg, 100),
            GateDecision::Refuse(GateRefusal::CapReached)
        );
    }
}
