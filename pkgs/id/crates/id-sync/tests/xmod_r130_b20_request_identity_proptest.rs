//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! (Run 130 audit, Refs #10184, #4406).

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
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn request_id_derivation_and_tampered_binding_conflict_invariants(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..32),
        issued_at in any::<u64>(),
        expires_at in any::<u64>(),
        initial_max_hops in any::<u32>(),
        flip_idx in 0usize..32usize,
        outcome in any::<[u8; 32]>(),
    ) {
        let binding = make_binding(query_digest, scope, issued_at, expires_at, initial_max_hops);
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(RequestId::derive(&origin, &nonce, &binding), identity.id);

        let mut ledger = DedupLedger::new(8, 60);

        let mut bad_id = identity.clone();
        if let Some(byte) = bad_id.id.0.get_mut(flip_idx) {
            *byte ^= 0x01;
        }
        prop_assert!(!bad_id.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_id, issued_at), Classification::BindingConflict);
        prop_assert_eq!(ledger.complete(&bad_id, outcome), Err(DedupError::InvalidIdentity));
        prop_assert!(ledger.is_empty());

        let mut bad_binding = identity;
        bad_binding.binding.initial_max_hops = bad_binding.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_binding.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_binding, issued_at), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn observe_complete_duplicate_replay_and_cycle_invariants(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        other_outcome in any::<[u8; 32]>(),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
        now in 100u64..1_000_000u64,
        ttl in 10u64..10_000u64,
    ) {
        let expires_at = now.saturating_add(ttl);
        let binding = make_binding(query_digest, b"scope:r130".to_vec(), now, expires_at, 3);
        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(8, 60);

        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[other_peer, local_peer], &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(ledger.observe(&id1, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&id1.id), None);
        prop_assert_eq!(ledger.observe(&id1, now), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&id1, outcome), Ok(()));
        prop_assert_eq!(ledger.complete(&id1, outcome), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&id1.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&id1, now), Classification::DuplicateCompleted);

        if other_outcome != outcome {
            prop_assert_eq!(ledger.complete(&id1, other_outcome), Err(DedupError::OutcomeConflict));
            prop_assert_eq!(ledger.cached_outcome(&id1.id), Some(outcome));
        }

        let binding2 = make_binding(query_digest, b"scope:r130".to_vec(), now, expires_at, 4);
        let id_replay = RequestIdentity::new(origin, nonce, binding2);
        if id_replay.id != id1.id {
            prop_assert_eq!(ledger.observe(&id_replay, now), Classification::Replay);
        }
    }

    #[test]
    fn capacity_expiry_tombstone_prune_and_snapshot_invariants(
        capacity in 1usize..5usize,
        grace in 1u64..500u64,
        now in 100u64..1_000_000u64,
        ttl in 10u64..500u64,
        origin in any::<[u8; 32]>(),
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut ledger = DedupLedger::new(capacity, grace);
        let mut ids = Vec::with_capacity(capacity);

        for idx in 0..capacity {
            let mut nonce = [0u8; 32];
            nonce[0] = u8::try_from(idx).unwrap_or(0);
            let b = make_binding([idx as u8; 32], b"cap".to_vec(), now, expires_at, 2);
            let id = RequestIdentity::new(origin, nonce, b);
            prop_assert_eq!(ledger.observe(&id, now), Classification::New);
            ids.push(id);
        }

        let extra_id = RequestIdentity::new(
            origin,
            [0xFFu8; 32],
            make_binding([0xAAu8; 32], b"cap".to_vec(), now, expires_at, 2),
        );
        prop_assert_eq!(ledger.observe(&extra_id, now), Classification::LedgerFull);

        let snap = ledger.snapshot_at(now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, capacity);
        prop_assert_eq!(snap.in_flight, capacity);
        prop_assert_eq!(snap.remaining_capacity, 0);
        prop_assert_eq!(snap.utilization_bps, 10_000);
        prop_assert_eq!(snap.prunable_at, 0);

        if let Some(first) = ids.first() {
            prop_assert_eq!(ledger.observe(first, expires_at), Classification::Expired);
        }
        prop_assert_eq!(ledger.prune(expires_at), 0);

        let t_prune = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(t_prune), capacity);
        prop_assert_eq!(ledger.prune(t_prune), capacity);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        let after_snap = ledger.snapshot_at(t_prune);
        prop_assert_eq!(after_snap.utilization_bps, 0);
        prop_assert_eq!(after_snap.remaining_capacity, capacity);
    }
}
