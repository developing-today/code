//! Cross-module property-based tests for `chained_message`, `relay_gate`,
//! and `checked_json` unique-key framing invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::json_unique::from_slice_without_duplicate_keys as from_slice_unique;
use id_sync::chained_message::{ChainedContent, ChainedEnvelope, RelayedMessage};
use id_sync::relay_gate::{AllowlistFrontier, GateDecision, GateRefusal, RelayGate};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_key_id(seed: u8) -> String {
    use std::fmt::Write as _;
    key(seed)
        .verifying_key()
        .to_bytes()
        .iter()
        .fold(String::new(), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

proptest! {
    #[test]
    fn relay_gate_forwards_authorized_message_round_trips_checked_json_and_dedups(
        origin_seed in 1u8..=32,
        relay_seed in 33u8..=64,
        group in "[a-z0-9_-]{1,24}",
        sequence in 0u64..100_000,
        payload in proptest::collection::vec(any::<u8>(), 0..=128),
        sent_at in 1u64..2_000_000_000,
        repeats in 1usize..=4,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &hex_key_id(origin_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let env = ChainedEnvelope::signed(
            &key(origin_seed),
            &group,
            sequence,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            sent_at,
        )
        .unwrap();
        let incoming = RelayedMessage::new(env.clone());

        let wire = serde_json::to_vec(&incoming).unwrap();
        let parsed: RelayedMessage = from_slice_unique(&wire).unwrap();
        prop_assert_eq!(&parsed, &incoming);

        let forwarded = match gate.decide(&parsed, sent_at.saturating_add(1)) {
            GateDecision::Forward(fwd) => fwd,
            other => {
                prop_assert!(false, "expected Forward, got {other:?}");
                unreachable!()
            }
        };
        prop_assert_eq!(&forwarded.envelope, &env);
        prop_assert_eq!(forwarded.hops.len(), 1);
        prop_assert_eq!(gate.forwarded(), 1);

        let fwd_wire = serde_json::to_vec(&forwarded).unwrap();
        let fwd_parsed: RelayedMessage = from_slice_unique(&fwd_wire).unwrap();
        prop_assert_eq!(fwd_parsed, forwarded);

        for _ in 0..repeats {
            let dup = gate.decide(&parsed, sent_at.saturating_add(2));
            prop_assert_eq!(dup, GateDecision::Refuse(GateRefusal::Duplicate));
        }
        prop_assert_eq!(gate.forwarded(), 1);
    }

    #[test]
    fn relay_gate_refuses_unauthorized_origin_without_advancing_state(
        origin_seed in 1u8..=32,
        other_seed in 33u8..=64,
        relay_seed in 65u8..=96,
        group in "[a-z0-9_-]{1,24}",
        sequence in 0u64..10_000,
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &hex_key_id(other_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let env = ChainedEnvelope::signed(
            &key(origin_seed),
            &group,
            sequence,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_000,
        )
        .unwrap();
        let incoming = RelayedMessage::new(env);

        let decision = gate.decide(&incoming, 1_001);
        prop_assert!(matches!(decision, GateDecision::Refuse(_)));
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn relay_gate_refuses_tampered_inline_payload_even_when_allowlisted(
        origin_seed in 1u8..=32,
        relay_seed in 33u8..=64,
        group in "[a-z0-9_-]{1,24}",
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        flip_idx in any::<prop::sample::Index>(),
        mask in 1u8..=255,
    ) {
        let mut frontier = AllowlistFrontier::new();
        frontier.allow(&group, &hex_key_id(origin_seed));
        let mut gate = RelayGate::new(&key(relay_seed), frontier);

        let mut env = ChainedEnvelope::signed(
            &key(origin_seed),
            &group,
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_000,
        )
        .unwrap();
        if let ChainedContent::Inline { ref mut bytes } = env.content {
            let idx = flip_idx.index(bytes.len());
            bytes[idx] ^= mask;
        }
        let incoming = RelayedMessage::new(env);

        let decision = gate.decide(&incoming, 1_001);
        prop_assert!(matches!(decision, GateDecision::Refuse(_)));
        prop_assert_eq!(gate.forwarded(), 0);
    }

    #[test]
    fn checked_json_rejects_duplicate_hops_key_in_relayed_message(
        origin_seed in 1u8..=32,
        group in "[a-z0-9_-]{1,16}",
        payload in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        let env = ChainedEnvelope::signed(
            &key(origin_seed),
            &group,
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            1_000,
        )
        .unwrap();
        let incoming = RelayedMessage::new(env);
        let json = serde_json::to_string(&incoming).unwrap();
        // Inject a duplicate top-level `"hops":[]` key before the closing brace.
        let dup_json = format!("{},\"hops\":[]}}", &json[..json.len() - 1]);
        prop_assert!(from_slice_unique::<RelayedMessage>(dup_json.as_bytes()).is_err());
    }
}
