//! Property-based tests for `id_sync::chained_message` (`Crate Audit 1A`, `Refs #4406`, `Refs #25105`).
//!
//! Covers `ChainedEnvelope` signing, verification, tamper rejection, JSON serde
//! round-trips, and hop-invariant `message_id`; `RelayedMessage::append_hop`,
//! `relay_refusal` (`AlreadyInChain` / `CapReached`), and `check_hop_chain`
//! linkage & cap guards; and `DedupeSet` idempotence and bounded FIFO eviction.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, chain_contains_relay,
    check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn arb_ascii_token() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-')], 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn arb_hex64() -> impl Strategy<Value = String> {
    let hex_chars: Vec<u8> = b"0123456789abcdef".to_vec();
    prop::collection::vec(proptest::sample::select(hex_chars), 64..=64)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

proptest! {
    #[test]
    fn chained_envelope_sign_verify_serde_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        hop_seed in any::<[u8; 32]>(),
        group in arb_ascii_token(),
        class in arb_ascii_token(),
        sequence in any::<u64>(),
        at in any::<u64>(),
        inline_bytes in prop::collection::vec(any::<u8>(), 0..=128),
        blob_hash in arb_hex64(),
        blob_size in any::<u64>(),
        use_blob in any::<bool>(),
        tamper_kind in 0_u8..=2_u8,
    ) {
        let origin_key = SigningKey::from_bytes(&seed);
        let content = if use_blob {
            ChainedContent::Blob {
                hash: blob_hash,
                size: blob_size,
            }
        } else {
            ChainedContent::Inline {
                bytes: inline_bytes,
            }
        };

        let envelope = match ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            &class,
            content,
            at,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };

        prop_assert!(envelope.verify().is_ok());

        let msg_id_before = match envelope.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err}"))),
        };

        // JSON serde round-trip preserves equality and verification.
        let encoded = match serde_json::to_string(&envelope) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ChainedEnvelope = match serde_json::from_str(&encoded) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &envelope);
        prop_assert!(decoded.verify().is_ok());

        // Appending a hop never changes the envelope's message_id.
        let hop_key = SigningKey::from_bytes(&hop_seed);
        let mut relayed = RelayedMessage::new(envelope.clone());
        let hop_res = relayed.append_hop(&hop_key, at.saturating_add(1));
        prop_assert!(hop_res.is_ok());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        let msg_id_after = match relayed.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("relayed message_id failed: {err}"))),
        };
        prop_assert_eq!(msg_id_after, msg_id_before);

        // Tampering any signed field invalidates verification.
        let mut tampered = envelope;
        match tamper_kind {
            0 => tampered.sequence = tampered.sequence.wrapping_add(1),
            1 => tampered.at = tampered.at.wrapping_add(1),
            _ => tampered.class = format!("{}-x", tampered.class),
        }
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn hop_chain_enforces_loop_detection_cap_and_linkage(
        origin_seed in any::<[u8; 32]>(),
        r1_seed in any::<[u8; 32]>(),
        r2_seed in any::<[u8; 32]>(),
        r3_seed in any::<[u8; 32]>(),
        group in arb_ascii_token(),
        at in 1_u64..=100_000_u64,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let k1 = SigningKey::from_bytes(&r1_seed);
        let k2 = SigningKey::from_bytes(&r2_seed);
        let k3 = SigningKey::from_bytes(&r3_seed);
        let pk1 = k1.verifying_key().to_bytes();
        let pk2 = k2.verifying_key().to_bytes();
        let pk3 = k3.verifying_key().to_bytes();
        prop_assume!(pk1 != pk2 && pk2 != pk3 && pk1 != pk3);

        let envelope = match ChainedEnvelope::signed(
            &origin_key,
            &group,
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            at,
        ) {
            Ok(env) => env,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        let msg_id = match envelope.message_id() {
            Ok(id) => id,
            Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err}"))),
        };

        let mut relayed = RelayedMessage::new(envelope);
        let h1 = match relayed.append_hop(&k1, at.saturating_add(1)) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("append hop 1 failed: {err}"))),
        };
        let h2 = match relayed.append_hop(&k2, at.saturating_add(2)) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("append hop 2 failed: {err}"))),
        };

        prop_assert!(chain_contains_relay(&relayed.hops, &h1.relay));
        prop_assert!(chain_contains_relay(&relayed.hops, &h2.relay));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &h1.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "fresh-relay-hex", 2),
            Some(RelayRefusal::CapReached)
        );
        prop_assert_eq!(relay_refusal(&relayed.hops, "fresh-relay-hex", 3), None);

        // Valid under cap 2, rejected under cap 1.
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, 2).is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, 1).is_err());

        // Swapping hop order breaks linkage.
        let swapped = vec![h2, h1];
        prop_assert!(check_hop_chain(&msg_id, &swapped, 4).is_err());

        // Appending a third distinct hop succeeds and verifies under cap 3.
        prop_assert!(relayed.append_hop(&k3, at.saturating_add(3)).is_ok());
        prop_assert!(check_hop_chain(&msg_id, &relayed.hops, 3).is_ok());
    }

    #[test]
    fn dedupe_set_is_idempotent_and_bounds_capacity(
        seed in any::<[u8; 32]>(),
        cap in 1_usize..=6_usize,
        extra in 1_usize..=6_usize,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut set = DedupeSet::with_capacity(cap);
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.capacity(), cap);
        prop_assert_eq!(set.evicted(), 0);

        let total = cap + extra;
        for seq in 0..total {
            let seq_u64 = u64::try_from(seq).unwrap_or(u64::MAX);
            let env = match ChainedEnvelope::signed(
                &key,
                "grp-dedupe",
                seq_u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![0x42] },
                1_000_u64.saturating_add(seq_u64),
            ) {
                Ok(e) => e,
                Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
            };
            let msg_id = match env.message_id() {
                Ok(id) => id,
                Err(err) => return Err(TestCaseError::fail(format!("message_id failed: {err}"))),
            };

            let first = match set.observe(&env) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("observe 1 failed: {err}"))),
            };
            prop_assert!(first);
            prop_assert!(set.contains(&msg_id));

            // Re-observing the same envelope immediately returns false.
            let second = match set.observe(&env) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("observe 2 failed: {err}"))),
            };
            prop_assert!(!second);
            prop_assert!(set.len() <= cap);
        }

        let expected_evicted = u64::try_from(extra).unwrap_or(u64::MAX);
        prop_assert_eq!(set.len(), cap);
        prop_assert_eq!(set.evicted(), expected_evicted);
    }
}
