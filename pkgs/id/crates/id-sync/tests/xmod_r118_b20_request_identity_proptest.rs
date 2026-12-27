//! Property-based tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers canonical `RequestId` derivation and binding tamper detection,
//! ingress classification (`New`, `DuplicateInFlight`, `DuplicateCompleted`,
//! `Replay`, `Cycle`, `BindingConflict`, `Expired`, `LedgerFull`), deterministic
//! completion semantics, and grace-window pruning/snapshot telemetry.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_id_derivation_binding_validity_and_tamper_detection(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 10u64..=10_000,
        ttl in 1u64..=5_000,
        max_hops in 1u32..=16,
    ) {
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: max_hops,
        };
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        // Flipping any field invalidates binding_is_valid and yields BindingConflict
        let mut ledger = DedupLedger::new(4, 30);

        let mut tampered_id = identity.clone();
        tampered_id.id.0[0] ^= 0xff;
        prop_assert!(!tampered_id.binding_is_valid());
        prop_assert_eq!(
            ledger.observe(&tampered_id, issued_at),
            Classification::BindingConflict
        );
        prop_assert_eq!(
            ledger.complete(&tampered_id, [9u8; 32]),
            Err(DedupError::InvalidIdentity)
        );

        let mut tampered_hops = identity.clone();
        tampered_hops.binding.initial_max_hops = max_hops.wrapping_add(1);
        prop_assert!(!tampered_hops.binding_is_valid());
        prop_assert_eq!(
            ledger.observe(&tampered_hops, issued_at),
            Classification::BindingConflict
        );

        let mut tampered_scope = identity;
        tampered_scope.binding.scope.push(0x42);
        prop_assert!(!tampered_scope.binding_is_valid());
        prop_assert_eq!(
            ledger.observe(&tampered_scope, issued_at),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn observe_complete_duplicate_replay_and_cycle_invariants(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        q1 in arb_bytes32(),
        q2 in arb_bytes32(),
        outcome1 in arb_bytes32(),
        outcome2 in arb_bytes32(),
        local_peer in arb_bytes32(),
        other_peer in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 100u64..=10_000,
        ttl in 10u64..=5_000,
    ) {
        prop_assume!(q1 != q2);
        prop_assume!(outcome1 != outcome2);
        prop_assume!(local_peer != other_peer);

        let expires_at = issued_at + ttl;
        let id1 = RequestIdentity::new(
            origin,
            nonce,
            QueryBinding {
                query_digest: q1,
                scope: scope.clone(),
                issued_at,
                expires_at,
                initial_max_hops: 3,
            },
        );
        let id_replay = RequestIdentity::new(
            origin,
            nonce,
            QueryBinding {
                query_digest: q2,
                scope,
                issued_at,
                expires_at,
                initial_max_hops: 3,
            },
        );

        let mut ledger = DedupLedger::new(4, 60);

        // Cycle detection before registration leaves ledger empty
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[other_peer, local_peer], &local_peer, issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Completing unknown request fails with UnknownRequest
        prop_assert_eq!(
            ledger.complete(&id1, outcome1),
            Err(DedupError::UnknownRequest)
        );

        // First non-cyclic observation registers as New, repeat is DuplicateInFlight
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[other_peer], &local_peer, issued_at),
            Classification::New
        );
        prop_assert_eq!(ledger.observe(&id1, issued_at), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id1.id), None);

        // Same (origin, nonce) with different binding -> Replay
        prop_assert_eq!(ledger.observe(&id_replay, issued_at), Classification::Replay);

        // Complete is idempotent for same outcome, conflicts on different outcome
        prop_assert_eq!(ledger.complete(&id1, outcome1), Ok(()));
        prop_assert_eq!(ledger.complete(&id1, outcome1), Ok(()));
        prop_assert_eq!(
            ledger.complete(&id1, outcome2),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&id1.id), Some(outcome1));
        prop_assert_eq!(
            ledger.observe(&id1, issued_at + 1),
            Classification::DuplicateCompleted
        );
    }

    #[test]
    fn capacity_full_expiry_tombstone_and_grace_pruning_invariants(
        origin in arb_bytes32(),
        capacity in 1usize..=6,
        issued_at in 100u64..=10_000,
        ttl in 10u64..=1_000,
        grace in 1u64..=500,
    ) {
        let expires_at = issued_at + ttl;
        let mut ledger = DedupLedger::new(capacity, grace);
        prop_assert_eq!(ledger.capacity(), capacity);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        let mut ids = Vec::with_capacity(capacity);
        for idx in 0..capacity {
            let mut nonce = [0u8; 32];
            nonce[0] = (idx as u8).saturating_add(1);
            let ident = RequestIdentity::new(
                origin,
                nonce,
                QueryBinding {
                    query_digest: [idx as u8; 32],
                    scope: b"scope".to_vec(),
                    issued_at,
                    expires_at,
                    initial_max_hops: 2,
                },
            );
            prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::New);
            ids.push(ident);
        }

        // Full ledger refuses additional new request before grace expires
        let overflow = RequestIdentity::new(
            origin,
            [0xffu8; 32],
            QueryBinding {
                query_digest: [0xffu8; 32],
                scope: b"scope".to_vec(),
                issued_at,
                expires_at,
                initial_max_hops: 2,
            },
        );
        prop_assert_eq!(ledger.observe(&overflow, issued_at), Classification::LedgerFull);

        let snap_full = ledger.snapshot_at(issued_at);
        prop_assert_eq!(snap_full.total_entries, capacity);
        prop_assert_eq!(snap_full.nonce_entries, capacity);
        prop_assert_eq!(snap_full.in_flight, capacity);
        prop_assert_eq!(snap_full.remaining_capacity, 0);
        prop_assert_eq!(snap_full.utilization_bps, 10_000);
        prop_assert_eq!(snap_full.prunable_at, 0);

        // At expires_at, observing first entry tombstones it and returns Expired
        if let Some(first) = ids.first() {
            prop_assert_eq!(ledger.observe(first, expires_at), Classification::Expired);
            prop_assert_eq!(ledger.cached_outcome(&first.id), None);
        }

        // Before grace elapses, prune removes nothing
        let before_grace = expires_at + grace - 1;
        prop_assert_eq!(ledger.prunable_count(before_grace), 0);
        prop_assert_eq!(ledger.prune(before_grace), 0);

        // At expires_at + grace, all entries and nonces are pruned
        let at_grace = expires_at + grace;
        prop_assert_eq!(ledger.prunable_count(at_grace), capacity);
        prop_assert_eq!(ledger.prune(at_grace), capacity);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }
}
