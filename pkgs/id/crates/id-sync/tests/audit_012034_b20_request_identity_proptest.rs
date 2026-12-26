//! Property-based audit suite for B20 request identity and dedup ledger (#10184).
//!
//! Covers:
//! - Canonical binding encoding determinism and single-field sensitivity.
//! - Stateless request identity derivation and tamper rejection.
//! - DedupLedger lifecycle (`New` -> `DuplicateInFlight` -> `DuplicateCompleted`),
//!   idempotent vs. conflicting completions, replay detection, expiry tombstones,
//!   and grant-chain cycle detection.
//! - Capacity bounds, zero-capacity fail-closed behavior, `u64::MAX` saturating
//!   prune boundaries, and `DedupLedgerSnapshot` accounting invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b20_request_identity.rs"]
mod b20;

use b20::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        prop::collection::vec(any::<u8>(), 0..64),
        0u64..10_000_000,
        1u64..10_000_000,
        0u32..64,
    )
        .prop_map(|(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at.saturating_add(ttl),
            initial_max_hops,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn binding_canonical_bytes_and_request_id_are_deterministic_and_tamper_evident(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        flip_byte in any::<u8>().prop_filter("non-zero xor", |b| *b != 0),
    ) {
        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(binding.canonical_bytes(), id2.binding.canonical_bytes());
        prop_assert_eq!(binding.digest(), id2.binding.digest());
        prop_assert_eq!(id1.id, id2.id);
        prop_assert!(id1.binding_is_valid());

        // Mutating any committed field must invalidate the claimed RequestId.
        let mut bad_origin = id1.clone();
        bad_origin.origin[0] ^= flip_byte;
        prop_assert!(!bad_origin.binding_is_valid());

        let mut bad_nonce = id1.clone();
        bad_nonce.nonce[0] ^= flip_byte;
        prop_assert!(!bad_nonce.binding_is_valid());

        let mut bad_digest = id1.clone();
        bad_digest.binding.query_digest[0] ^= flip_byte;
        prop_assert!(!bad_digest.binding_is_valid());

        let mut bad_scope = id1.clone();
        bad_scope.binding.scope.push(flip_byte);
        prop_assert!(!bad_scope.binding_is_valid());

        let mut bad_hops = id1.clone();
        bad_hops.binding.initial_max_hops = bad_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_hops.binding_is_valid());

        let mut bad_id = id1;
        bad_id.id = RequestId([bad_id.id.0[0] ^ flip_byte; 32]);
        prop_assert!(!bad_id.binding_is_valid());
    }

    #[test]
    fn dedup_ledger_lifecycle_idempotence_and_outcome_conflict(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        outcome_a in arb_bytes32(),
        outcome_b in arb_bytes32(),
    ) {
        prop_assume!(outcome_a != outcome_b);
        let now = binding.issued_at;
        prop_assume!(now < binding.expires_at);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(8, 60);

        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        // Repeat while in-flight attaches without duplicating.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.len(), 1);

        // Complete once, then idempotently with same outcome, then reject different outcome.
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(
            ledger.complete(&identity, outcome_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);

        // At or past expires_at, entry transitions to Tombstone and reports Expired.
        prop_assert_eq!(
            ledger.observe(&identity, binding.expires_at),
            Classification::Expired
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(
            ledger.complete(&identity, outcome_a),
            Err(DedupError::OutcomeConflict)
        );
    }

    #[test]
    fn replay_and_cycle_detection_do_not_corrupt_ledger_state(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        peer_a in arb_bytes32(),
        peer_b in arb_bytes32(),
    ) {
        let now = binding.issued_at;
        prop_assume!(now < binding.expires_at);

        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let mut other_binding = binding;
        other_binding.initial_max_hops = other_binding.initial_max_hops.wrapping_add(1);
        let id_replay = RequestIdentity::new(origin, nonce, other_binding);

        let mut ledger = DedupLedger::new(8, 30);

        // Cycle detected before registering when local_peer is in path.
        let path: [PeerKey; 2] = [peer_a, peer_b];
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &path, &peer_a, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Normal registration succeeds; reusing (origin, nonce) for a new binding is Replay.
        prop_assert_eq!(ledger.observe(&id1, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_replay, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);

        // Tampered identity always returns BindingConflict even if local_peer is in path.
        let mut tampered = id1;
        tampered.id.0[0] ^= 0xFF;
        prop_assert_eq!(
            ledger.observe_with_path(&tampered, &path, &peer_a, now),
            Classification::BindingConflict
        );
        prop_assert_eq!(
            ledger.complete(&tampered, [0x42; 32] as OutcomeId),
            Err(DedupError::InvalidIdentity)
        );
    }

    #[test]
    fn saturating_prune_and_snapshot_invariants_hold_near_u64_max(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        grace in prop::num::u64::ANY,
        expires_at in (u64::MAX - 10_000)..=u64::MAX,
    ) {
        let issued_at = expires_at.saturating_sub(100);
        prop_assume!(issued_at < expires_at);

        let binding = QueryBinding {
            query_digest,
            scope: b"sync/scope".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 4,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);

        // Zero-capacity ledger fails closed with utilization_bps == 0.
        let mut zero_ledger = DedupLedger::new(0, grace);
        prop_assert_eq!(zero_ledger.observe(&identity, issued_at), Classification::LedgerFull);
        let zsnap = zero_ledger.snapshot_at(issued_at);
        prop_assert_eq!(zsnap.utilization_bps, 0);
        prop_assert_eq!(zsnap.total_entries, 0);

        // Capacity-1 ledger respects saturating expiry + grace without overflow.
        let mut ledger = DedupLedger::new(1, grace);
        prop_assert_eq!(ledger.capacity(), 1);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);

        let snap = ledger.snapshot_at(issued_at);
        prop_assert_eq!(
            snap.in_flight + snap.completed + snap.tombstones,
            snap.total_entries
        );
        prop_assert_eq!(snap.total_entries + snap.remaining_capacity, snap.capacity);
        prop_assert!(snap.utilization_bps <= 10_000);
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(issued_at));

        // Pruning at u64::MAX removes the entry iff u64::MAX >= expires_at.saturating_add(grace)
        // (always true since saturating_add <= u64::MAX).
        let removed = ledger.prune(u64::MAX);
        prop_assert_eq!(removed, 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn unknown_request_completion_is_rejected(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        outcome in arb_bytes32(),
    ) {
        let mut ledger = DedupLedger::new(4, 10);
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert_eq!(ledger.complete(&identity, outcome), Err(DedupError::UnknownRequest));
        prop_assert!(ledger.is_empty());
    }
}
