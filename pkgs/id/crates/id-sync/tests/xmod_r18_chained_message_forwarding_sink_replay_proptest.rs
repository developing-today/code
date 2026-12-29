//! Cross-module property-based tests for `chained_message`, `forwarding_sink`, and `replay`
//! (Run 18 audit slice: `chained_message+forwarding_sink+replay`).

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    CHAINED_MESSAGE_KIND, ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, HopRecord, MAX_HOPS,
    MAX_INLINE_CONTENT_BYTES, MAX_PREDECESSORS, MAX_TEXT_BYTES, RelayedMessage,
};
use id_sync::forwarding_sink::{DropLocal, LocalSink};
use id_sync::replay::ALPN as REPLAY_ALPN;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn chained_envelope_sign_verify_message_id_determinism_and_tamper_rejection(
        origin_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,32}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..=256),
        at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&origin_seed);
        let env = ChainedEnvelope::signed(
            &key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .map_err(|err| TestCaseError::fail(format!("ChainedEnvelope::signed failed: {err}")))?;

        prop_assert!(env.validate().is_ok());
        prop_assert!(env.verify().is_ok());

        let id1 = env
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("message_id failed: {err}")))?;
        let id2 = env
            .message_id()
            .map_err(|err| TestCaseError::fail(format!("second message_id failed: {err}")))?;
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);

        // JSON round-trip preserves verification and message_id.
        let json = serde_json::to_vec(&env)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: ChainedEnvelope = serde_json::from_slice(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        // DropLocal sink accepts any RelayedMessage without panic.
        let relayed = RelayedMessage::new(env.clone());
        DropLocal.deliver(&relayed);

        // Mutating sequence invalidates signature.
        let mut tampered = env;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn chained_envelope_rejects_oversized_inline_and_duplicate_predecessors(
        origin_seed in any::<[u8; 32]>(),
        extra_bytes in 1_usize..=128_usize,
        dup_pred in "[0-9a-f]{64}",
    ) {
        let key = SigningKey::from_bytes(&origin_seed);

        let oversized = ChainedEnvelope::signed(
            &key,
            "grp-1",
            0,
            Vec::new(),
            "durable",
            ChainedContent::Inline {
                bytes: vec![0_u8; MAX_INLINE_CONTENT_BYTES + extra_bytes],
            },
            1_000,
        );
        prop_assert!(oversized.is_err());

        let dup_preds = ChainedEnvelope::signed(
            &key,
            "grp-1",
            0,
            vec![dup_pred.clone(), dup_pred],
            "durable",
            ChainedContent::Inline { bytes: vec![1, 2, 3] },
            1_000,
        );
        prop_assert!(dup_preds.is_err());
    }

    #[test]
    fn hop_record_sign_verify_and_mismatch_rejection(
        relay_seed in any::<[u8; 32]>(),
        msg_id in "[0-9a-f]{64}",
        other_msg_id in "[0-9a-f]{64}",
        prev_hop in proptest::option::of("[0-9a-f]{64}"),
        received_at in any::<u64>(),
    ) {
        prop_assume!(msg_id != other_msg_id);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let hop = HopRecord::signed(&relay_key, &msg_id, prev_hop.as_deref(), received_at)
            .map_err(|err| TestCaseError::fail(format!("HopRecord::signed failed: {err}")))?;

        prop_assert!(hop.validate(&msg_id).is_ok());
        prop_assert!(hop.verify(&msg_id).is_ok());

        // Verifying against a different message_id must fail.
        prop_assert!(hop.verify(&other_msg_id).is_err());

        // Tampering with received_at must fail verification.
        let mut tampered = hop;
        tampered.received_at = tampered.received_at.wrapping_add(1);
        prop_assert!(tampered.verify(&msg_id).is_err());
    }
}

#[test]
fn chained_message_and_replay_constants_hold() {
    assert_eq!(CHAINED_MESSAGE_KIND, "chained.message");
    assert!(DEFAULT_MAX_HOPS <= MAX_HOPS);
    assert!(MAX_INLINE_CONTENT_BYTES > 0);
    assert!(MAX_PREDECESSORS > 0);
    assert!(MAX_TEXT_BYTES > 0);
    assert_eq!(REPLAY_ALPN, b"/id/replay/1");
}
