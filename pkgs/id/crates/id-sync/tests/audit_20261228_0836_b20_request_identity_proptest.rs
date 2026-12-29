//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! (Crate Audit 1A, 2026-12-28 08:36 UTC; Refs #4406, Refs #25105).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..32)
}

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops,
    }
}

proptest! {
    #[test]
    fn canonical_bytes_and_request_id_sensitivity(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        issued_at in 0u64..1_000_000,
        ttl in 1u64..100_000,
        max_hops in 1u32..16,
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, max_hops);
        let expected_len = 32 + 4 + scope.len() + 8 + 8 + 4;
        prop_assert_eq!(binding.canonical_bytes().len(), expected_len);

        let ident = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(ident.binding_is_valid());
        prop_assert_eq!(ident.id, RequestId::derive(&origin, &nonce, &binding));

        // Mutating any committed field under the same claimed ID invalidates the binding.
        let mut ledger = DedupLedger::new(4, 10);

        let mut bad_origin = ident.clone();
        bad_origin.origin[0] ^= 0xff;
        prop_assert!(!bad_origin.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_origin, issued_at), Classification::BindingConflict);

        let mut bad_nonce = ident.clone();
        bad_nonce.nonce[0] ^= 0xff;
        prop_assert!(!bad_nonce.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_nonce, issued_at), Classification::BindingConflict);

        let mut bad_scope = ident.clone();
        bad_scope.binding.scope.push(0x55);
        prop_assert!(!bad_scope.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_scope, issued_at), Classification::BindingConflict);

        let mut bad_hops = ident;
        bad_hops.binding.initial_max_hops = bad_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_hops.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_hops, issued_at), Classification::BindingConflict);

        // None of the rejected conflicts mutated the ledger.
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn observe_lifecycle_completion_and_outcome_conflict(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        other_nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
        outcome_a in arb_bytes32(),
        outcome_b in arb_bytes32(),
        issued_at in 1_000u64..100_000,
        ttl in 10u64..10_000,
    ) {
        prop_assume!(nonce != other_nonce);
        prop_assume!(outcome_a != outcome_b);

        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, scope, issued_at, expires_at, 4);
        let ident = RequestIdentity::new(origin, nonce, binding.clone());
        let unknown = RequestIdentity::new(origin, other_nonce, binding);

        let mut ledger = DedupLedger::new(8, 30);

        // Unknown request cannot be completed.
        prop_assert_eq!(ledger.complete(&unknown, outcome_a), Err(DedupError::UnknownRequest));

        // Invalid identity cannot be completed.
        let mut tampered = ident.clone();
        tampered.id.0[0] ^= 0xff;
        prop_assert_eq!(ledger.complete(&tampered, outcome_a), Err(DedupError::InvalidIdentity));

        // New -> DuplicateInFlight -> Completed -> DuplicateCompleted.
        prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);
        prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));
        // Idempotent re-completion with the same outcome succeeds.
        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));
        // Conflicting second outcome is rejected and first outcome stands.
        prop_assert_eq!(ledger.complete(&ident, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome_a));
        prop_assert_eq!(
            ledger.observe(&ident, expires_at.saturating_sub(1)),
            Classification::DuplicateCompleted
        );
    }

    #[test]
    fn replay_cycle_tombstone_capacity_and_snapshot_invariants(
        origin in arb_bytes32(),
        n1 in arb_bytes32(),
        n2 in arb_bytes32(),
        n3 in arb_bytes32(),
        q1 in arb_bytes32(),
        q2 in arb_bytes32(),
        local_peer in arb_bytes32(),
        other_peer in arb_bytes32(),
        issued_at in 1_000u64..100_000,
        ttl in 10u64..5_000,
        grace in 1u64..1_000,
    ) {
        prop_assume!(n1 != n2 && n1 != n3 && n2 != n3);
        prop_assume!(q1 != q2);
        prop_assume!(local_peer != other_peer);

        let expires_at = issued_at.saturating_add(ttl);
        let b1 = make_binding(q1, b"s1".to_vec(), issued_at, expires_at, 3);
        let b2 = make_binding(q2, b"s2".to_vec(), issued_at, expires_at, 3);

        let id1 = RequestIdentity::new(origin, n1, b1.clone());
        let id1_replay = RequestIdentity::new(origin, n1, b2.clone());
        let id2 = RequestIdentity::new(origin, n2, b1);
        let id3 = RequestIdentity::new(origin, n3, b2);

        let mut ledger = DedupLedger::new(2, grace);
        prop_assert_eq!(ledger.capacity(), 2);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        // Cycle detection via observe_with_path does not register state.
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[other_peer, local_peer], &local_peer, issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Non-looping path registers New.
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[other_peer], &local_peer, issued_at),
            Classification::New
        );

        // Same (origin, nonce) with different binding -> Replay.
        prop_assert_eq!(ledger.observe(&id1_replay, issued_at), Classification::Replay);

        // Fill second slot; third unexpired request hits LedgerFull.
        prop_assert_eq!(ledger.observe(&id2, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&id3, issued_at), Classification::LedgerFull);

        let snap_full = ledger.snapshot_at(issued_at);
        prop_assert_eq!(snap_full.total_entries, 2);
        prop_assert_eq!(snap_full.in_flight + snap_full.completed + snap_full.tombstones, snap_full.total_entries);
        prop_assert_eq!(snap_full.total_entries + snap_full.remaining_capacity, snap_full.capacity);
        prop_assert_eq!(snap_full.utilization_bps, 10_000);
        prop_assert_eq!(snap_full.prunable_at, ledger.prunable_count(issued_at));
        prop_assert_eq!(snap_full.prunable_at, 0);

        // At expires_at, id1 transitions to Tombstone and is still retained during grace.
        prop_assert_eq!(ledger.observe(&id1, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id1.id), None);
        let snap_exp = ledger.snapshot_at(expires_at);
        prop_assert_eq!(snap_exp.tombstones, 1);
        prop_assert_eq!(snap_exp.in_flight, 1);
        prop_assert_eq!(snap_exp.prunable_at, 0);

        // At expires_at + grace, both entries become prunable and prune() clears them.
        let after_grace = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(after_grace), 2);
        prop_assert_eq!(ledger.prune(after_grace), 2);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }
}
