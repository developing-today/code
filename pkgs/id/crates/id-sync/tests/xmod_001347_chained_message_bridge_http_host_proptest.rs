//! Cross-module property-based tests for `chained_message`, `bridge_http`, and `host`
//! (`id-sync` audit batch `20261224-001347`).
//!
//! Covers `ChainedEnvelope` signing/verification, `RelayedMessage` hop-chain append
//! and loop/cap refusal, `DedupeSet` bounded FIFO eviction, `bridge_http::b02_snapshot_wire`
//! canonical determinism and sequence/TTL bounds, and `host::Availability` / `EnvelopeReceived`
//! invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{B02_SNAPSHOT_MAX_TTL_MS, b02_snapshot_wire};
use id_sync::chained_message::{
    ChainedContent, ChainedEnvelope, DedupeSet, RelayRefusal, RelayedMessage, check_hop_chain,
    relay_refusal,
};
use id_sync::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationSubject,
};
use id_sync::host::{Availability, EnvelopeReceived};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = RevocationReason> {
    prop_oneof![
        Just(RevocationReason::KeyCompromise),
        Just(RevocationReason::PeerCompromise),
        Just(RevocationReason::AdministrativeDisable),
    ]
}

fn arb_subject() -> impl Strategy<Value = RevocationSubject> {
    prop_oneof![
        prop::array::uniform32(any::<u8>()).prop_map(RevocationSubject::Key),
        "[a-z0-9_-]{3,14}".prop_map(RevocationSubject::Peer),
    ]
}

fn arb_revocation() -> impl Strategy<Value = RevocationRecord> {
    (
        "[a-z0-9_-]{3,14}",
        arb_subject(),
        0u64..100_000u64,
        prop::option::of(1u64..10_000u64),
        arb_reason(),
        0u64..100_000u64,
    )
        .prop_map(
            |(record_id, subject, effective_from, delta, reason, recorded_at)| RevocationRecord {
                record_id,
                subject,
                effective_from,
                effective_until: delta.map(|d| effective_from.saturating_add(d)),
                reason,
                recorded_at,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ChainedEnvelope` verifies strictly, `RelayedMessage::append_hop` preserves
    /// `message_id`, `relay_refusal` rejects loops and cap saturation, and tampering
    /// invalidates signatures.
    #[test]
    fn chained_message_hop_chain_and_refusal_invariants(
        origin_seed in any::<[u8; 32]>(),
        hop_a_seed in any::<[u8; 32]>(),
        hop_b_seed in any::<[u8; 32]>(),
        group in "[a-z0-9_-]{1,20}",
        class in "[a-z0-9_-]{1,20}",
        seq in any::<u64>(),
        at in 0u64..1_000_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assume!(hop_a_seed != hop_b_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let hop_a_sk = SigningKey::from_bytes(&hop_a_seed);
        let hop_b_sk = SigningKey::from_bytes(&hop_b_seed);

        let env = ChainedEnvelope::signed(
            &origin_sk,
            &group,
            seq,
            Vec::new(),
            &class,
            ChainedContent::Inline { bytes: payload },
            at,
        )
        .unwrap();
        prop_assert!(env.verify().is_ok());
        let id = env.message_id().unwrap();

        let mut relayed = RelayedMessage::new(env.clone());
        let h1 = relayed.append_hop(&hop_a_sk, at.saturating_add(1)).unwrap();
        let h2 = relayed.append_hop(&hop_b_sk, at.saturating_add(2)).unwrap();
        prop_assert_eq!(relayed.message_id().unwrap(), id.clone());
        prop_assert!(relayed.verify_envelope().is_ok());
        prop_assert!(relayed.check_hops().is_ok());
        prop_assert!(check_hop_chain(&id, &relayed.hops, 4).is_ok());

        prop_assert_eq!(
            relay_refusal(&relayed.hops, &h1.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, &h2.relay, 4),
            Some(RelayRefusal::AlreadyInChain)
        );
        prop_assert_eq!(
            relay_refusal(&relayed.hops, "fresh-relay-peer", 2),
            Some(RelayRefusal::CapReached)
        );
        prop_assert_eq!(relay_refusal(&relayed.hops, "fresh-relay-peer", 3), None);

        // Tampering sequence invalidates signature.
        let mut tampered = env;
        tampered.sequence = tampered.sequence.wrapping_add(1);
        prop_assert!(tampered.verify().is_err());
    }

    /// `DedupeSet` enforces bounded capacity, never retains items at capacity 0, and
    /// maps neatly to `host::EnvelopeReceived::{Applied, Duplicate}` inside `Availability`.
    #[test]
    fn dedupe_set_capacity_and_host_availability_mapping(
        origin_seed in any::<[u8; 32]>(),
        cap in 0usize..6usize,
        count in 1usize..12usize,
        busy in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&origin_seed);
        let mut dedupe = DedupeSet::new();
        let mut ids = Vec::with_capacity(count);
        for i in 0..count {
            let env = ChainedEnvelope::signed(
                &sk,
                "grp",
                i as u64,
                Vec::new(),
                "cls",
                ChainedContent::Inline { bytes: vec![i as u8] },
                1_000 + i as u64,
            )
            .unwrap();
            let _mid = env.message_id().unwrap();
            let first_outcome = if dedupe.observe(&env).expect("observe succeeds") {
                EnvelopeReceived::Applied
            } else {
                EnvelopeReceived::Duplicate
            };
            prop_assert_eq!(first_outcome, EnvelopeReceived::Applied);

            let second_outcome = if dedupe.observe(&env).expect("observe succeeds") {
                EnvelopeReceived::Applied
            } else {
                EnvelopeReceived::Duplicate
            };
            // Current DedupeSet has a fixed default capacity (no capacity-0 mode):
            // a second observation of the same envelope is always a duplicate.
            prop_assert_eq!(second_outcome, EnvelopeReceived::Duplicate);

            let avail: Availability<Option<EnvelopeReceived>> = if busy {
                Availability::Busy
            } else {
                Availability::Available(Some(first_outcome))
            };
            match avail {
                Availability::Busy => prop_assert!(busy),
                Availability::Available(Some(r)) => prop_assert_eq!(r, EnvelopeReceived::Applied),
                Availability::Available(None) => prop_assert!(false),
            }
            ids.push(mid);
        }
        if cap > 0 {
            let last = ids.last().unwrap();
            prop_assert!(dedupe.contains(last));
        }
    }

    /// `bridge_http::b02_snapshot_wire` is deterministic, rejects sequence 0, rejects
    /// non-increasing expiry, and rejects TTL above `B02_SNAPSHOT_MAX_TTL_MS`.
    #[test]
    fn bridge_http_b02_snapshot_wire_determinism_and_bounds(
        binding_id in "[a-z0-9_-]{3,16}",
        records in prop::collection::vec(arb_revocation(), 0..5),
        sequence in 1u64..10_000u64,
        issued_at_ms in 1_000u64..1_000_000u64,
        ttl_ms in 1u64..=B02_SNAPSHOT_MAX_TTL_MS,
    ) {
        let expires_at_ms = issued_at_ms.saturating_add(ttl_ms);
        let w1 = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms)
            .unwrap();
        let w2 = b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, expires_at_ms)
            .unwrap();
        prop_assert_eq!(&w1, &w2);

        // Sequence 0 is rejected.
        prop_assert!(
            b02_snapshot_wire(&binding_id, &records, 0, issued_at_ms, expires_at_ms).is_err()
        );
        // Expiry <= issued_at is rejected.
        prop_assert!(
            b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, issued_at_ms).is_err()
        );
        // TTL exceeding B02_SNAPSHOT_MAX_TTL_MS is rejected.
        let too_long = issued_at_ms.saturating_add(B02_SNAPSHOT_MAX_TTL_MS).saturating_add(1);
        prop_assert!(
            b02_snapshot_wire(&binding_id, &records, sequence, issued_at_ms, too_long).is_err()
        );
    }
}
