#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b20_request_identity` (#10184, #9106, #9110, #4406).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_canonical_bytes_and_request_id_sensitivity(
        origin_b in any::<u8>(),
        nonce_b in any::<u8>(),
        qdigest_b in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 0..64),
        issued_at in 0u64..10_000u64,
        ttl in 1u64..10_000u64,
        max_hops in 1u32..16u32,
        flip in 1u8..=255u8,
    ) {
        let expires_at = issued_at + ttl;
        let binding = make_binding([qdigest_b; 32], scope.clone(), issued_at, expires_at, max_hops);
        let canonical = binding.canonical_bytes();
        prop_assert_eq!(canonical.len(), 32 + 4 + scope.len() + 8 + 8 + 4);

        let origin = [origin_b; 32];
        let nonce = [nonce_b; 32];
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(id.binding_is_valid());
        prop_assert_eq!(id.id, RequestId::derive(&origin, &nonce, &binding));

        // Flipping any field under the same claimed RequestId invalidates binding_is_valid()
        // and yields BindingConflict at ingress.
        let mut tampered_scope = id.clone();
        tampered_scope.binding.scope.push(flip);
        prop_assert!(!tampered_scope.binding_is_valid());

        let mut tampered_hops = id.clone();
        tampered_hops.binding.initial_max_hops = tampered_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered_hops.binding_is_valid());

        let mut ledger = DedupLedger::new(4, 10);
        prop_assert_eq!(ledger.observe(&tampered_scope, issued_at), Classification::BindingConflict);
        prop_assert_eq!(ledger.observe(&tampered_hops, issued_at), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn prop_duplicate_in_flight_completed_and_outcome_idempotence(
        origin_b in any::<u8>(),
        nonce_b in any::<u8>(),
        outcome_a in any::<u8>(),
        outcome_delta in 1u8..=255u8,
    ) {
        let mut ledger = DedupLedger::new(4, 30);
        let id = RequestIdentity::new(
            [origin_b; 32],
            [nonce_b; 32],
            make_binding([1u8; 32], b"world:alpha".to_vec(), 100, 1_000, 3),
        );

        // Unknown request completion fails.
        prop_assert_eq!(ledger.complete(&id, [outcome_a; 32]), Err(DedupError::UnknownRequest));

        // First observe -> New; second while in flight -> DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&id, 150), Classification::New);
        prop_assert_eq!(ledger.observe(&id, 200), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);

        // Invalid identity completion fails without mutating entry.
        let mut invalid = id.clone();
        invalid.binding.initial_max_hops += 1;
        prop_assert_eq!(ledger.complete(&invalid, [outcome_a; 32]), Err(DedupError::InvalidIdentity));

        // Complete with outcome_a -> idempotent on repeat, OutcomeConflict on different outcome.
        let out_a = [outcome_a; 32];
        let out_b = [outcome_a.wrapping_add(outcome_delta); 32];
        prop_assert_eq!(ledger.complete(&id, out_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, out_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, out_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(out_a));
        prop_assert_eq!(ledger.observe(&id, 250), Classification::DuplicateCompleted);
    }

    #[test]
    fn prop_replay_detection_and_cycle_without_registration(
        origin_b in 1u8..50u8,
        nonce_b in 1u8..50u8,
        local_b in 60u8..120u8,
        other_b in 121u8..200u8,
    ) {
        let mut ledger = DedupLedger::new(4, 20);
        let origin = [origin_b; 32];
        let nonce = [nonce_b; 32];
        let local_peer = [local_b; 32];
        let other_peer = [other_b; 32];

        let id_cycle = RequestIdentity::new(
            origin,
            [nonce_b.wrapping_add(1); 32],
            make_binding([2u8; 32], b"s1".to_vec(), 100, 1_000, 3),
        );
        // Cycle detected before expiry without registering entry or nonce.
        prop_assert_eq!(
            ledger.observe_with_path(&id_cycle, &[other_peer, local_peer], &local_peer, 200),
            Classification::Cycle
        );
        prop_assert_eq!(ledger.len(), 0);
        prop_assert_eq!(ledger.nonce_len(), 0);

        // Register id_a, then present id_b with same (origin, nonce) but different binding -> Replay.
        let id_a = RequestIdentity::new(
            origin,
            nonce,
            make_binding([3u8; 32], b"scope:a".to_vec(), 100, 1_000, 3),
        );
        let id_b = RequestIdentity::new(
            origin,
            nonce,
            make_binding([4u8; 32], b"scope:b".to_vec(), 100, 1_000, 3),
        );
        prop_assert_eq!(ledger.observe(&id_a, 200), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, 200), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn prop_expiry_tombstone_grace_and_pruning(
        expires_at in 200u64..2_000u64,
        grace in 1u64..500u64,
    ) {
        let mut ledger = DedupLedger::new(4, grace);
        let id = RequestIdentity::new(
            [1u8; 32],
            [2u8; 32],
            make_binding([3u8; 32], b"scope".to_vec(), 100, expires_at, 2),
        );

        prop_assert_eq!(ledger.observe(&id, 150), Classification::New);
        prop_assert_eq!(ledger.complete(&id, [9u8; 32]), Ok(()));

        // At expires_at, observe transitions entry to Tombstone and returns Expired.
        prop_assert_eq!(ledger.observe(&id, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.prunable_count(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.len(), 1);

        // At expires_at + grace, entry and nonce become prunable and are removed.
        prop_assert_eq!(ledger.prunable_count(expires_at + grace), 1);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert_eq!(ledger.len(), 0);
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn prop_capacity_enforcement_and_snapshot_invariants(
        cap in 0usize..=6usize,
        grace in 0u64..60u64,
    ) {
        let mut ledger = DedupLedger::new(cap, grace);
        prop_assert_eq!(ledger.capacity(), cap);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        for i in 0..cap {
            let id = RequestIdentity::new(
                [1u8; 32],
                [u8::try_from(i).unwrap(); 32],
                make_binding([5u8; 32], b"s".to_vec(), 100, 1_000, 3),
            );
            prop_assert_eq!(ledger.observe(&id, 200), Classification::New);
            if i % 2 == 0 {
                prop_assert_eq!(ledger.complete(&id, [7u8; 32]), Ok(()));
            }
        }

        // Next distinct live request must be rejected with LedgerFull.
        let overflow = RequestIdentity::new(
            [1u8; 32],
            [250u8; 32],
            make_binding([5u8; 32], b"s".to_vec(), 100, 1_000, 3),
        );
        prop_assert_eq!(ledger.observe(&overflow, 200), Classification::LedgerFull);

        let snap = ledger.snapshot_at(200);
        prop_assert_eq!(snap.capacity, cap);
        prop_assert_eq!(snap.total_entries, cap);
        prop_assert_eq!(snap.nonce_entries, cap);
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.remaining_capacity, 0);
        if cap == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        } else {
            prop_assert_eq!(snap.utilization_bps, 10_000);
        }
    }
}
