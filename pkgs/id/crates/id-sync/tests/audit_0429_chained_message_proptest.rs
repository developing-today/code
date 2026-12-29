//! Property-based tests for `id_sync::chained_message` (Crate Audit 1A, Run 0429).
//!
//! Covers `ChainedEnvelope` sign/verify/JSON round-trips, hop-invariance of
//! `message_id`, `RelayedMessage::append_hop` loop/cap enforcement,
//! `DedupeSet` first-seen vs. duplicate observation without collapsing forks,
//! and oversized inline payload refusal.

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DEFAULT_MAX_HOPS, DedupeSet, MAX_INLINE_CONTENT_BYTES,
    RelayRefusal, RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn envelope_sign_verify_json_round_trip_and_hop_invariant_message_id(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        sequence in any::<u64>(),
        class in "[a-z][a-z0-9._-]{0,16}",
        payload in proptest::collection::vec(any::<u8>(), 0..128),
        at in any::<u64>(),
        received_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);

        let envelope = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        prop_assert!(envelope.verify().is_ok());
        let id_before = envelope
            .message_id()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(id_before.len(), 64);

        let json = serde_json::to_string(&envelope)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: ChainedEnvelope = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&decoded, &envelope);
        prop_assert!(decoded.verify().is_ok());

        // Appending a hop must not change the envelope's message_id.
        let mut relayed = RelayedMessage::new(envelope);
        let hop = relayed
            .append_hop(&relay_key, received_at)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let id_after = relayed
            .message_id()
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(id_after, id_before.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(chain_contains_relay(&relayed.hops, &hop.relay));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hop.relay, DEFAULT_MAX_HOPS),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert!(check_hop_chain(&id_before, &relayed.hops, DEFAULT_MAX_HOPS).is_ok());
    }

    #[test]
    fn dedupe_set_deduplicates_same_envelope_but_distinguishes_forks(
        origin_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,16}",
        sequence in any::<u64>(),
        payload_a in proptest::collection::vec(any::<u8>(), 1..32),
        at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let mut payload_b = payload_a.clone();
        payload_b[0] ^= 0xff;

        let env_a = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload_a },
            at,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let env_b = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload_b },
            at,
        )
        .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let mut dedupe = DedupeSet::new();
        prop_assert!(dedupe.is_empty());
        prop_assert!(
            dedupe
                .observe(&env_a)
                .map_err(|err| TestCaseError::fail(err.to_string()))?
        );
        prop_assert!(
            !dedupe
                .observe(&env_a)
                .map_err(|err| TestCaseError::fail(err.to_string()))?
        );
        // A fork at the same (origin, group, sequence) with different content has a distinct ID.
        prop_assert!(
            dedupe
                .observe(&env_b)
                .map_err(|err| TestCaseError::fail(err.to_string()))?
        );
        prop_assert_eq!(dedupe.len(), 2);
        prop_assert!(!dedupe.is_empty());
    }

    #[test]
    fn oversized_inline_payload_is_refused(
        origin_seed in any::<[u8; 32]>(),
        extra in 1_usize..=64_usize,
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let oversized = vec![0x42_u8; MAX_INLINE_CONTENT_BYTES + extra];
        let res = ChainedEnvelope::signed(
            &origin_key,
            "grp-oversize",
            1,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: oversized },
            100,
        );
        prop_assert!(res.is_err());
    }
}
