//! Property-based tests for `id_sync::chained_message` and `id_sync::envelope`.
//!
//! Run ID: `20261223-101048` (Rank 2 slice `chained_message_envelope`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, relay_refusal,
};
use id_sync::envelope::{Envelope, EnvelopeKind};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

proptest! {
    #[test]
    fn chained_message_sign_verify_hop_append_and_loop_refusal(
        origin_seed in any::<[u8; 32]>(),
        relay_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,24}",
        epoch in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        created_at in any::<u64>(),
        hop_at in any::<u64>(),
    ) {
        let origin_key = SigningKey::from_bytes(&origin_seed);
        let relay_key = SigningKey::from_bytes(&relay_seed);
        let relay_id = hex_lower(&relay_key.verifying_key().to_bytes());

        let env = ChainedEnvelope::signed(
            &origin_key,
            &group,
            epoch,
            Vec::new(),
            "durable",
            ChainedContent::Inline { bytes: payload },
            created_at,
        ).map_err(|err| TestCaseError::fail(format!("ChainedEnvelope::signed failed: {err}")))?;

        prop_assert!(env.verify().is_ok());

        let mut relayed = RelayedMessage::new(env);
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert_eq!(relay_refusal(&relayed.hops, &relay_id, 4), None);

        let hop = relayed
            .append_hop(&relay_key, hop_at)
            .map_err(|err| TestCaseError::fail(format!("append_hop failed: {err}")))?;
        prop_assert_eq!(hop.relay, relay_id.clone());
        prop_assert!(relayed.check_hops().is_ok());

        // Re-visiting the same relay is refused as a loop.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &relay_id, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        // Reaching max_hops == 1 is refused by HopLimit for a distinct relay.
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "other-relay", 1),
            Some(RelayRefusal::CapReached)
        );
    }

    #[test]
    fn dedupe_set_respects_capacity_and_eviction_accounting(
        capacity in 1usize..=8usize,
        seeds in prop::collection::vec((any::<[u8; 32]>(), any::<u64>()), 1..=16),
    ) {
        let mut set = DedupeSet::with_capacity(capacity);
        prop_assert_eq!(set.capacity(), capacity);
        prop_assert!(set.is_empty());

        let mut unique_inserted = 0u64;
        for (idx, (seed, ts)) in seeds.into_iter().enumerate() {
            let key = SigningKey::from_bytes(&seed);
            let env = ChainedEnvelope::signed(
                &key,
                "grp",
                idx as u64,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: vec![idx as u8] },
                ts,
            ).map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

            let first = set
                .observe(&env)
                .map_err(|err| TestCaseError::fail(format!("observe 1 failed: {err}")))?;
            prop_assert!(first);
            unique_inserted += 1;

            // Immediate duplicate observation returns false without evicting.
            let second = set
                .observe(&env)
                .map_err(|err| TestCaseError::fail(format!("observe 2 failed: {err}")))?;
            prop_assert!(!second);

            prop_assert!(set.len() <= capacity);
            prop_assert_eq!(set.len() as u64 + set.evicted(), unique_inserted);
        }
    }

    #[test]
    fn friend_envelope_sign_verify_and_sender_mismatch_rejection(
        sender_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        kind in arb_envelope_kind(),
        to in "[a-f0-9]{64}",
        audience in "[a-z0-9_-]{1,32}",
        at in any::<u64>(),
    ) {
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let from_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_hex = hex_lower(&other_key.verifying_key().to_bytes());

        let mut env = Envelope::signed(&sender_key, kind, &from_hex, &to, &audience, None, at)
            .map_err(|err| TestCaseError::fail(format!("Envelope::signed failed: {err}")))?;
        prop_assert!(env.verify().is_ok());

        // Tampering with audience invalidates the Ed25519 signature.
        env.audience.push('x');
        prop_assert!(env.verify().is_err());

        // Sender hex mismatch with signing key is rejected at sign time (#8843).
        if from_hex != other_hex {
            prop_assert!(
                Envelope::signed(&sender_key, kind, &other_hex, &to, &audience, None, at).is_err()
            );
        }
    }
}
