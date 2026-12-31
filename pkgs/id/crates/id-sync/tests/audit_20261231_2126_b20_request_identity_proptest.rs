//! Property-based audit tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers `QueryBinding` canonical encoding and digest determinism, `RequestId`
//! derivation and collision sensitivity, `RequestIdentity` validation, and
//! `DedupLedger` state transitions (`New`, `DuplicateInFlight`,
//! `DuplicateCompleted`, `Replay`, `Cycle`, `BindingConflict`, `Expired`,
//! `LedgerFull`), pruning, and snapshot accounting invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=48)
}

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `QueryBinding::canonical_bytes`, `QueryBinding::digest`, and
    /// `RequestId::derive` are deterministic, and mutating any bound field
    /// changes the derived `RequestId`.
    #[test]
    fn request_id_derivation_is_deterministic_and_field_sensitive(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 0u64..=1_000_000,
        ttl in 1u64..=100_000,
        max_hops in 1u32..=16,
    ) {
        let binding = make_binding(query_digest, scope.clone(), issued_at, ttl, max_hops);
        prop_assert_eq!(binding.canonical_bytes(), binding.canonical_bytes());
        prop_assert_eq!(binding.digest(), binding.digest());

        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(identity.id, id1);
        prop_assert!(identity.binding_is_valid());

        // Flip origin bit -> different RequestId.
        let mut alt_origin = origin;
        alt_origin[0] ^= 1;
        prop_assert_ne!(RequestId::derive(&alt_origin, &nonce, &binding), id1);

        // Flip nonce bit -> different RequestId.
        let mut alt_nonce = nonce;
        alt_nonce[0] ^= 1;
        prop_assert_ne!(RequestId::derive(&origin, &alt_nonce, &binding), id1);

        // Append byte to scope -> different binding digest and RequestId.
        let mut alt_binding = binding.clone();
        alt_binding.scope.push(0xAA);
        prop_assert_ne!(alt_binding.digest(), binding.digest());
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &alt_binding), id1);

        // Alter max_hops -> different RequestId.
        let mut alt_hops = binding;
        alt_hops.initial_max_hops = max_hops.wrapping_add(1);
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &alt_hops), id1);
    }

    /// Full lifecycle on `DedupLedger`:
    /// `New` -> `DuplicateInFlight` -> `complete` -> `DuplicateCompleted` ->
    /// `cached_outcome` -> `prune` after `expires_at + grace`, while
    /// preserving snapshot accounting invariants.
    #[test]
    fn dedup_ledger_lifecycle_and_snapshot_invariants(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        outcome in arb_bytes32(),
        other_outcome in arb_bytes32(),
        issued_at in 10u64..=100_000,
        ttl in 1u64..=10_000,
        grace in 0u64..=5_000,
        capacity in 1usize..=16,
    ) {
        let binding = make_binding(query_digest, scope, issued_at, ttl, 3);
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(capacity, grace);

        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.len(), 0);
        prop_assert_eq!(ledger.capacity(), capacity);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        // First observation before expiry is New.
        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        // Second observation while in-flight is DuplicateInFlight.
        prop_assert_eq!(
            ledger.observe(&identity, issued_at),
            Classification::DuplicateInFlight
        );

        let snap_in_flight = ledger.snapshot_at(issued_at);
        prop_assert_eq!(snap_in_flight.capacity, capacity);
        prop_assert_eq!(snap_in_flight.total_entries, 1);
        prop_assert_eq!(snap_in_flight.in_flight, 1);
        prop_assert_eq!(snap_in_flight.completed, 0);
        prop_assert_eq!(snap_in_flight.remaining_capacity, capacity - 1);

        // Completing caches the outcome and is idempotent for the same outcome.
        prop_assert_eq!(ledger.complete(&identity, outcome), Ok(()));
        prop_assert_eq!(ledger.complete(&identity, outcome), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));

        // Conflicting outcome fails with OutcomeConflict.
        if other_outcome != outcome {
            prop_assert_eq!(
                ledger.complete(&identity, other_outcome),
                Err(DedupError::OutcomeConflict)
            );
        }

        // Re-observing after completion returns DuplicateCompleted.
        prop_assert_eq!(
            ledger.observe(&identity, issued_at),
            Classification::DuplicateCompleted
        );

        let snap_done = ledger.snapshot_at(issued_at);
        prop_assert_eq!(snap_done.in_flight, 0);
        prop_assert_eq!(snap_done.completed, 1);
        prop_assert_eq!(
            snap_done.in_flight + snap_done.completed + snap_done.tombstones,
            snap_done.total_entries
        );

        // At or after expires_at + grace, entry is prunable and pruned to empty.
        let prune_time = binding.expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(prune_time), 1);
        let pruned = ledger.prune(prune_time);
        prop_assert_eq!(pruned, 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
    }

    /// Reusing `(origin, nonce)` with a different `QueryBinding` is classified
    /// as `Classification::Replay`, presenting an invalid `id` triggers
    /// `Classification::BindingConflict`, and observing with `self_peer`
    /// already in `path` triggers `Classification::Cycle`.
    #[test]
    fn dedup_ledger_detects_replay_binding_conflict_cycle_and_expired(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        self_peer in arb_bytes32(),
        other_peer in arb_bytes32(),
        issued_at in 10u64..=100_000,
        ttl in 1u64..=10_000,
    ) {
        let binding1 = make_binding(query_digest, scope.clone(), issued_at, ttl, 2);
        let id1 = RequestIdentity::new(origin, nonce, binding1.clone());

        let mut alt_digest = query_digest;
        alt_digest[0] ^= 0x55;
        let binding2 = make_binding(alt_digest, scope, issued_at, ttl, 2);
        let id2 = RequestIdentity::new(origin, nonce, binding2);

        let mut ledger = DedupLedger::new(8, 60);

        // Expired observation is rejected without consuming capacity.
        prop_assert_eq!(
            ledger.observe(&id1, binding1.expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());

        // Tampered identity fails binding_is_valid() -> BindingConflict.
        let mut tampered = id1.clone();
        tampered.id.0[0] ^= 0xAA;
        prop_assert_eq!(
            ledger.observe(&tampered, issued_at),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());

        // Path containing self_peer triggers Cycle without consuming capacity.
        let cyclic_path: Vec<PeerKey> = vec![other_peer, self_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &cyclic_path, &self_peer, issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Record id1 cleanly, then reuse (origin, nonce) with id2 -> Replay.
        prop_assert_eq!(ledger.observe(&id1, issued_at), Classification::New);
        prop_assert_eq!(
            ledger.observe(&id2, issued_at),
            Classification::Replay
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    /// When a `DedupLedger` reaches capacity with live entries, distinct new
    /// requests receive `Classification::LedgerFull` while existing entries
    /// continue to be deduplicated.
    #[test]
    fn dedup_ledger_enforces_capacity_and_error_paths(
        origin in arb_bytes32(),
        nonce_a in arb_bytes32(),
        nonce_b in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        outcome in arb_bytes32(),
        issued_at in 10u64..=100_000,
        ttl in 5u64..=10_000,
    ) {
        prop_assume!(nonce_a != nonce_b);
        let binding = make_binding(query_digest, scope, issued_at, ttl, 2);
        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        let id_b = RequestIdentity::new(origin, nonce_b, binding);

        let mut ledger = DedupLedger::new(1, 60);

        // Completing an unknown request returns UnknownRequest.
        prop_assert_eq!(
            ledger.complete(&id_a, outcome),
            Err(DedupError::UnknownRequest)
        );

        prop_assert_eq!(ledger.observe(&id_a, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, issued_at), Classification::LedgerFull);
        prop_assert_eq!(
            ledger.observe(&id_a, issued_at),
            Classification::DuplicateInFlight
        );

        // Tampering with id field causes InvalidIdentity on complete.
        let mut tampered = id_a;
        tampered.id.0[0] ^= 0xFF;
        prop_assert!(!tampered.binding_is_valid());
        prop_assert_eq!(
            ledger.complete(&tampered, outcome),
            Err(DedupError::InvalidIdentity)
        );
    }
}

#[test]
fn empty_ledger_snapshot_has_zero_utilization() {
    let ledger = DedupLedger::new(4, 30);
    let snap = ledger.snapshot_at(100);
    assert_eq!(snap.capacity, 4);
    assert_eq!(snap.total_entries, 0);
    assert_eq!(snap.nonce_entries, 0);
    assert_eq!(snap.in_flight, 0);
    assert_eq!(snap.completed, 0);
    assert_eq!(snap.tombstones, 0);
    assert_eq!(snap.prunable_at, 0);
    assert_eq!(snap.remaining_capacity, 4);
    assert_eq!(snap.utilization_bps, 0);
}

#[test]
fn types_are_usable_with_explicit_aliases() {
    let origin: OriginKey = [1u8; 32];
    let nonce: OriginNonce = [2u8; 32];
    let outcome: OutcomeId = [3u8; 32];
    let binding = make_binding([4u8; 32], b"world:test".to_vec(), 10, 20, 1);
    let identity = RequestIdentity::new(origin, nonce, binding);
    let mut ledger = DedupLedger::new(2, 10);
    assert_eq!(ledger.observe(&identity, 10), Classification::New);
    assert_eq!(ledger.complete(&identity, outcome), Ok(()));
    assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
}
