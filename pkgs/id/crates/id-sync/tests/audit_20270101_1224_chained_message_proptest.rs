//! Property-based tests for `id_sync::chained_message` (`ChainedEnvelope`,
//! `HopRecord`, `RelayedMessage`, `relay_refusal`, `check_hop_chain`, and
//! message-ID immutability across relay hops).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, HopRecord,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, RelayRefusal, RelayedMessage, chain_contains_relay,
    check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn arb_group_or_class() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}"
}

fn arb_content() -> impl Strategy<Value = ChainedContent> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128)
            .prop_map(|bytes| ChainedContent::Inline { bytes }),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(digest, size)| ChainedContent::Blob {
            hash: hex_encode(&digest),
            size,
        }),
    ]
}

#[test]
fn chained_message_constants_and_bounds() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    assert_eq!(DEFAULT_MAX_HOPS, 4);

    let key = SigningKey::from_bytes(&[1u8; 32]);
    let oversized = ChainedContent::Inline {
        bytes: vec![0u8; MAX_INLINE_CONTENT_BYTES + 1],
    };
    assert!(
        ChainedEnvelope::signed(&key, "grp", 1, Vec::new(), "durable", oversized, 100).is_err()
    );

    let too_many_preds: Vec<String> = (0..=MAX_PREDECESSORS)
        .map(|i| hex_encode(&[u8::try_from(i).unwrap_or(0); 32]))
        .collect();
    assert!(
        ChainedEnvelope::signed(
            &key,
            "grp",
            1,
            too_many_preds,
            "durable",
            ChainedContent::Inline { bytes: vec![1] },
            100,
        )
        .is_err()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn signed_envelope_verifies_roundtrips_json_and_detects_tamper(
        seed in any::<[u8; 32]>(),
        group in arb_group_or_class(),
        class in arb_group_or_class(),
        sequence in any::<u64>(),
        content in arb_content(),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let env = ChainedEnvelope::signed(&key, &group, sequence, Vec::new(), &class, content, at)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        prop_assert!(env.verify().is_ok());
        let id = env
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("message_id failed: {err}")))?;
        prop_assert_eq!(id.len(), 64);

        let json = serde_json::to_string(&env)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ChainedEnvelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let mut tampered = env;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn duplicate_predecessors_and_self_hop_are_rejected(
        seed in any::<[u8; 32]>(),
        pred_bytes in any::<[u8; 32]>(),
        group in arb_group_or_class(),
        received_at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let pred = hex_encode(&pred_bytes);
        let dup_res = ChainedEnvelope::signed(
            &key,
            &group,
            1,
            vec![pred.clone(), pred.clone()],
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2] },
            1_000,
        );
        prop_assert!(dup_res.is_err());

        let relay_hex = hex_encode(key.verifying_key().as_bytes());
        let self_hop = HopRecord::signed(&key, &pred, Some(&relay_hex), received_at);
        prop_assert!(self_hop.is_err());
    }

    #[test]
    fn relayed_message_preserves_id_and_enforces_loop_and_cap_rules(
        origin_seed in any::<[u8; 32]>(),
        hop_seeds in prop::collection::vec(1u8..=250u8, 4),
        group in arb_group_or_class(),
        at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: b"hello".to_vec() },
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("origin sign failed: {err}")))?;

        let orig_id = env
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("orig id failed: {err}")))?;
        let mut msg = RelayedMessage::new(env);
        prop_assert!(msg.verify_envelope().is_ok());
        prop_assert!(msg.check_hops().is_ok());

        // Use 4 distinct relay keys derived deterministically from hop_seeds.
        let mut keys: Vec<SigningKey> = Vec::with_capacity(DEFAULT_MAX_HOPS);
        for (i, s) in hop_seeds.iter().enumerate() {
            let mut key_bytes = [*s; 32];
            key_bytes[0] = u8::try_from(i).unwrap_or(0).wrapping_add(1);
            keys.push(SigningKey::from_bytes(&key_bytes));
        }

        for (i, rk) in keys.iter().enumerate() {
            let r_hex = hex_encode(rk.verifying_key().as_bytes());
            prop_assert!(!chain_contains_relay(&msg.hops, &r_hex));
            prop_assert_eq!(relay_refusal(&msg.hops, &r_hex, DEFAULT_MAX_HOPS), None);

            msg.append_hop(rk, at.saturating_add(u64::try_from(i).unwrap_or(0)))
                .map_err(|err| TestCaseError::fail(format!("append_hop {i} failed: {err}")))?;

            // Message ID and envelope validity never change when hops are appended.
            let current_id = msg
                .message_id()
                .map_err(|err| TestCaseError::fail(format!("msg id failed: {err}")))?;
            prop_assert_eq!(&current_id, &orig_id);
            prop_assert!(msg.verify_envelope().is_ok());
            prop_assert!(msg.check_hops().is_ok());
            prop_assert!(chain_contains_relay(&msg.hops, &r_hex));
            prop_assert_eq!(
                relay_refusal(&msg.hops, &r_hex, DEFAULT_MAX_HOPS),
                Some(RelayRefusal::AlreadyInChain)
            );
        }

        // A 5th distinct relay hits the default hop cap.
        let extra_key = SigningKey::from_bytes(&[0xFFu8; 32]);
        let extra_hex = hex_encode(extra_key.verifying_key().as_bytes());
        prop_assert_eq!(
            relay_refusal(&msg.hops, &extra_hex, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::CapReached)
        );
        prop_assert!(msg.append_hop(&extra_key, at.saturating_add(99)).is_err());

        // Transplanting the hop chain to a different message ID must fail check_hop_chain.
        let other_id = hex_encode(&[0xABu8; 32]);
        prop_assert!(check_hop_chain(&other_id, &msg.hops, DEFAULT_MAX_HOPS).is_err());
    }
}
