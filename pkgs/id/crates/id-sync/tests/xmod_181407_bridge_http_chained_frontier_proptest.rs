//! Cross-module property-based tests for `bridge_http`, `chained_message`,
//! and `graph_frontier` (Run 20261224-181407).
//!
//! Covers:
//! - `chained_message::ChainedEnvelope` signing, verification, tamper rejection,
//!   and message-ID invariance across appended relay hops (`RelayedMessage`).
//! - `chained_message::{relay_refusal, chain_contains_relay, check_hop_chain}`
//!   loop prevention (`AlreadyInChain`) and hop-cap enforcement (`CapReached`).
//! - `chained_message::DedupeSet` idempotent observation, bounded capacity, and
//!   FIFO eviction accounting.
//! - `bridge_http::{B02SnapshotPublisher, TransferReport}` TTL boundary
//!   validation and default refresh-due / counter invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{B02_SNAPSHOT_MAX_TTL_MS, B02SnapshotPublisher, TransferReport};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, MAX_INLINE_CONTENT_BYTES, RelayRefusal,
    RelayedMessage, chain_contains_relay, check_hop_chain, relay_refusal,
};
use proptest::prelude::*;

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn chained_envelope_message_id_is_hop_invariant_and_detects_tampering(
        origin_seed in 1u8..60,
        relay_a_seed in 61u8..120,
        relay_b_seed in 121u8..180,
        group in "[a-z0-9_-]{1,24}",
        class in "[a-z0-9._-]{1,24}",
        sequence in any::<u64>(),
        at in any::<u64>(),
        hop1_at in any::<u64>(),
        hop2_at in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let origin_key = key_from_seed(origin_seed);
        let relay_a = key_from_seed(relay_a_seed);
        let relay_b = key_from_seed(relay_b_seed);

        let envelope = ChainedEnvelope::signed(
            &origin_key,
            &group,
            sequence,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .expect("sign valid chained envelope");

        prop_assert!(envelope.verify().is_ok());
        let id_before = envelope.message_id().expect("message id");

        let mut relayed = RelayedMessage::new(envelope.clone());
        prop_assert!(relayed.check_hops().is_ok());

        let hop1 = relayed.append_hop(&relay_a, hop1_at).expect("append hop 1");
        prop_assert!(chain_contains_relay(&relayed.hops, &hop1.relay));
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &hop1.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "other-relay", 1),
            Some(RelayRefusal::CapReached)
        );

        let hop2 = relayed.append_hop(&relay_b, hop2_at).expect("append hop 2");
        prop_assert!(chain_contains_relay(&relayed.hops, &hop2.relay));
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&id_before, &relayed.hops, 4).is_ok());
        prop_assert!(check_hop_chain(&id_before, &relayed.hops, 1).is_err());

        // Appending hops must never alter the envelope's message_id.
        let id_after = relayed.message_id().expect("message id after hops");
        prop_assert_eq!(id_before, id_after);

        // Tampering with sequence invalidates signature verification.
        let mut tampered = envelope;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn dedupe_set_respects_capacity_and_eviction_accounting(
        origin_seed in 1u8..=250,
        cap in 1usize..=8,
        extra in 1usize..=10,
        group in "[a-z0-9_-]{1,12}",
    ) {
        let origin_key = key_from_seed(origin_seed);
        let mut dedupe = DedupeSet::with_capacity(cap);
        prop_assert_eq!(dedupe.capacity(), cap);
        prop_assert!(dedupe.is_empty());

        let total = cap + extra;
        let mut envelopes = Vec::with_capacity(total);
        for seq in 0..total as u64 {
            let env = ChainedEnvelope::signed(
                &origin_key,
                &group,
                seq,
                Vec::new(),
                "durable",
                ChainedContent::Inline {
                    bytes: seq.to_be_bytes().to_vec(),
                },
                seq,
            )
            .expect("sign envelope");
            envelopes.push(env);
        }

        for env in &envelopes {
            let first = dedupe.observe(env).expect("first observe");
            prop_assert!(first);
            let second = dedupe.observe(env).expect("duplicate observe");
            prop_assert!(!second);
            prop_assert!(dedupe.len() <= cap);
        }

        prop_assert_eq!(dedupe.len(), cap);
        prop_assert_eq!(dedupe.evicted(), extra as u64);

        let last_id = envelopes
            .last()
            .expect("non-empty")
            .message_id()
            .expect("last id");
        prop_assert!(dedupe.contains(&last_id));
    }

    #[test]
    fn bridge_http_snapshot_publisher_ttl_bounds_and_oversized_inline_rejection(
        valid_ttl in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
        excess_ttl in 1u64..=10_000,
        now_ms in any::<u64>(),
        origin_seed in 1u8..=250,
    ) {
        // Zero and above-max TTLs are rejected fail-closed.
        prop_assert!(B02SnapshotPublisher::new(0).is_err());
        prop_assert!(
            B02SnapshotPublisher::new(B02_SNAPSHOT_MAX_TTL_MS.saturating_add(excess_ttl)).is_err()
        );

        let publisher = B02SnapshotPublisher::new(valid_ttl).expect("valid ttl");
        prop_assert_eq!(publisher.refresh_due_at_ms(), None);
        prop_assert!(publisher.refresh_due(now_ms));

        let default_pub = B02SnapshotPublisher::with_default_ttl();
        prop_assert_eq!(default_pub.refresh_due_at_ms(), None);
        prop_assert!(default_pub.refresh_due(now_ms));

        let report = TransferReport::default();
        prop_assert_eq!(report.events, 0);
        prop_assert_eq!(report.calls, 0);
        prop_assert_eq!(report.accepted, 0);
        prop_assert_eq!(report.duplicate, 0);
        prop_assert_eq!(report.waiting, 0);
        prop_assert_eq!(report.forks, 0);
        prop_assert!(report.refused.is_empty());
        prop_assert!(report.heads.is_empty());

        // Inline payloads above MAX_INLINE_CONTENT_BYTES are rejected at sign time.
        let origin_key = key_from_seed(origin_seed);
        let oversized = vec![0u8; MAX_INLINE_CONTENT_BYTES + 1];
        prop_assert!(
            ChainedEnvelope::signed(
                &origin_key,
                "grp",
                0,
                Vec::new(),
                "durable",
                ChainedContent::Inline { bytes: oversized },
                0,
            )
            .is_err(),
            "signing must reject oversized inline content"
        );
    }
}
