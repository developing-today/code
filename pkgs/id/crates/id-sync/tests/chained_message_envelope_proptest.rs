//! Property-based tests for `id_sync::chained_message` and `id_sync::envelope`.
//!
//! Verifies `ChainedEnvelope` sign/verify/message_id determinism, JSON
//! round-trips, tamper detection, `RelayedMessage` hop chains and loop/max-hop
//! refusal (`relay_refusal` / `check_hop_chain`), `DedupeSet` capacity and
//! eviction accounting, and friend `Envelope` sign/verify/JSON invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, check_hop_chain,
    relay_refusal,
};
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

/// Lowercase hex encoding, matching `id_sync::hex::hex_encode` (that
/// module is crate-private; other integration tests in this crate
/// define the same local helper, e.g. `tests/forwarding_sink.rs`).
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn arb_short_ascii() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._-]{0,23}"
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #[test]
    fn chained_envelope_sign_verify_json_and_hop_chain_invariants(
        origin_seed in any::<[u8; 32]>(),
        relay1_seed in any::<[u8; 32]>(),
        relay2_seed in any::<[u8; 32]>(),
        group in arb_short_ascii(),
        sequence in any::<u64>(),
        class in arb_short_ascii(),
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        at in any::<u64>(),
        hop1_at in any::<u64>(),
        hop2_at in any::<u64>(),
    ) {
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let relay1_sk = SigningKey::from_bytes(&relay1_seed);
        let relay2_sk = SigningKey::from_bytes(&relay2_seed);
        let relay1_id = hex_encode(&relay1_sk.verifying_key().to_bytes());
        let relay2_id = hex_encode(&relay2_sk.verifying_key().to_bytes());
        prop_assume!(relay1_id != relay2_id);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes },
            at,
        )
        .unwrap();
        prop_assert!(env.verify().is_ok());

        let msg_id = env.message_id().unwrap();
        prop_assert_eq!(msg_id.len(), 64);

        // JSON round-trip preserves message_id and signature validity.
        let json = serde_json::to_string(&env).unwrap();
        let decoded: ChainedEnvelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.message_id().unwrap(), msg_id.clone());
        prop_assert!(decoded.verify().is_ok());

        // Tampering with sequence fails closed.
        let mut tampered = env.clone();
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());

        // Appending hops never alters envelope message_id; loop & max-hop refusals hold.
        let mut relayed = RelayedMessage::new(env);
        let _ = relayed.append_hop(&relay1_sk, hop1_at).unwrap();
        prop_assert_eq!(relayed.message_id().unwrap(), msg_id.clone());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, 4).is_ok());

        // Loop refusal when relay1 appears again.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay1_id, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Cap refusal when ceiling == current hop len.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay2_id, 1),
            Some(RelayRefusal::CapReached)
        );

        let _ = relayed.append_hop(&relay2_sk, hop2_at).unwrap();
        prop_assert_eq!(relayed.message_id().unwrap(), msg_id);
        prop_assert!(relayed.check_hops().is_ok());
    }

    #[test]
    fn dedupe_set_enforces_capacity_and_counts_evictions(
        cap in 1usize..6,
        seqs in prop::collection::vec(0u64..12, 1..20),
    ) {
        let sk = SigningKey::from_bytes(&[3u8; 32]);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert_eq!(set.capacity(), cap);
        prop_assert!(set.is_empty());

        let mut unique_inserts = 0usize;
        for seq in seqs {
            let env = ChainedEnvelope::signed(
                &sk,
                "grp-dedupe",
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![1, 2, 3] },
                1_000,
            )
            .unwrap();
            let id = env.message_id().unwrap();
            let was_present = set.contains(&id);
            let inserted = set.observe(&env).unwrap();
            prop_assert_eq!(inserted, !was_present);
            if inserted {
                unique_inserts += 1;
            }
            prop_assert!(set.len() <= cap);
            prop_assert!(set.contains(&id));
        }

        let expected_evictions = u64::try_from(unique_inserts.saturating_sub(cap)).unwrap_or(0);
        prop_assert_eq!(set.evicted(), expected_evictions);
    }

    #[test]
    fn friend_envelope_sign_verify_json_and_sender_binding(
        seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_envelope_kind(),
        to in arb_short_ascii(),
        audience in arb_short_ascii(),
        request in prop::option::of(arb_short_ascii()),
        at in any::<u64>(),
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let from_hex = hex_encode(&sk.verifying_key().to_bytes());
        let other_hex = hex_encode(&SigningKey::from_bytes(&other_seed).verifying_key().to_bytes());
        prop_assume!(from_hex != other_hex);

        // Mismatched `from` fails closed at sign time.
        prop_assert!(
            Envelope::signed(&sk, kind, &other_hex, &to, &audience, request.as_deref(), at).is_err()
        );

        let env = Envelope::signed(&sk, kind, &from_hex, &to, &audience, request.as_deref(), at)
            .unwrap();
        prop_assert!(env.verify().is_ok());

        // JSON round-trip preserves exact struct and verification.
        let json = serde_json::to_string(&env).unwrap();
        let decoded: Envelope = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        // Tampering with audience fails closed.
        let mut tampered = env;
        tampered.audience.push('x');
        prop_assert!(tampered.verify().is_err());
    }
}
