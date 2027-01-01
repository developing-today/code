//! Property-based tests for `id_sync::federation::slices::b20_request_identity`:
//! canonical binding layout, stateless `RequestId` derivation sensitivity,
//! `DedupLedger` verdict precedence (`BindingConflict`, `Cycle`, `Expired`,
//! `DuplicateInFlight`, `DuplicateCompleted`, `Replay`, `LedgerFull`),
//! completion idempotency/conflict, grace-window pruning, and snapshot accounting.
//!
//! Refs #4406

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, DedupLedgerSnapshot, OutcomeId, PeerKey, QueryBinding,
    RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..64),
        0u64..1_000_000u64,
        1u64..100_000u64,
        any::<u32>(),
    )
        .prop_map(
            |(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at.saturating_add(ttl),
                initial_max_hops,
            },
        )
}

proptest! {
    #[test]
    fn query_binding_canonical_bytes_and_request_id_sensitivity(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        flip_byte in 0usize..32usize,
    ) {
        let bytes = binding.canonical_bytes();
        prop_assert_eq!(bytes.len(), 32 + 4 + binding.scope.len() + 8 + 8 + 4);
        prop_assert_eq!(&bytes[0..32], &binding.query_digest);
        prop_assert_eq!(&bytes[32..36], &(binding.scope.len() as u32).to_be_bytes());
        let tail = 36 + binding.scope.len();
        prop_assert_eq!(&bytes[36..tail], binding.scope.as_slice());
        prop_assert_eq!(&bytes[tail..tail + 8], &binding.issued_at.to_be_bytes());
        prop_assert_eq!(&bytes[tail + 8..tail + 16], &binding.expires_at.to_be_bytes());
        prop_assert_eq!(&bytes[tail + 16..tail + 20], &binding.initial_max_hops.to_be_bytes());

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        // Flipping any bit in the claimed id breaks binding_is_valid
        let mut tampered_id = identity.clone();
        tampered_id.id.0[flip_byte] ^= 0x01;
        prop_assert!(!tampered_id.binding_is_valid());

        // Altering any binding field under the same id breaks binding_is_valid
        let mut tampered_hops = identity.clone();
        tampered_hops.binding.initial_max_hops = tampered_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered_hops.binding_is_valid());

        let mut tampered_scope = identity.clone();
        tampered_scope.binding.scope.push(0xAA);
        prop_assert!(!tampered_scope.binding_is_valid());
    }

    #[test]
    fn dedup_ledger_lifecycle_replay_and_outcome_idempotency(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        outcome_a in any::<OutcomeId>(),
        outcome_b in any::<OutcomeId>(),
        grace in 1u64..10_000u64,
    ) {
        prop_assume!(outcome_a != outcome_b);
        let mut ledger = DedupLedger::new(4, grace);
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        let live_now = binding.issued_at;

        // Invalid identity is rejected before registration
        let mut bad = id.clone();
        bad.id.0[0] ^= 0xFF;
        prop_assert_eq!(ledger.observe(&bad, live_now), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.complete(&bad, outcome_a), Err(DedupError::InvalidIdentity));

        // Completing unseen valid identity returns UnknownRequest
        prop_assert_eq!(ledger.complete(&id, outcome_a), Err(DedupError::UnknownRequest));

        // First sight registers as New; repeat is DuplicateInFlight
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::New);
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);

        // Same (origin, nonce) with modified binding derives a different id -> Replay
        let mut alt_binding = binding.clone();
        alt_binding.initial_max_hops = alt_binding.initial_max_hops.wrapping_add(1);
        let replay_id = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_ne!(replay_id.id, id.id);
        prop_assert_eq!(ledger.observe(&replay_id, live_now), Classification::Replay);

        // Completion is idempotent on same outcome, conflicts on different outcome
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::DuplicateCompleted);

        // At/after expires_at, observation transitions entry to Tombstone and returns Expired
        let expired_now = binding.expires_at;
        prop_assert_eq!(ledger.observe(&id, expired_now), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.complete(&id, outcome_a), Err(DedupError::OutcomeConflict));

        // Before expires_at + grace, prune removes nothing; at expires_at + grace, prune removes it
        prop_assert_eq!(ledger.prune(expired_now.saturating_add(grace - 1)), 0);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.prune(expired_now.saturating_add(grace)), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn observe_with_path_precedence_and_no_registration_on_cycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        local_peer in any::<PeerKey>(),
        other_peers in prop::collection::vec(any::<PeerKey>(), 0..5),
    ) {
        let mut ledger = DedupLedger::new(4, 10);
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        let mut path_with_local = other_peers.clone();
        path_with_local.push(local_peer);

        // Tampered binding beats Cycle
        let mut bad = id.clone();
        bad.id.0[31] ^= 0x01;
        prop_assert_eq!(
            ledger.observe_with_path(&bad, &path_with_local, &local_peer, binding.issued_at),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());

        // Live request with local_peer in path -> Cycle without registering work
        prop_assert_eq!(
            ledger.observe_with_path(&id, &path_with_local, &local_peer, binding.issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Expired request with local_peer in path -> Expired (expiry beats Cycle)
        prop_assert_eq!(
            ledger.observe_with_path(&id, &path_with_local, &local_peer, binding.expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn capacity_bounds_prune_recovery_and_snapshot_invariants(
        capacity in 0usize..8usize,
        grace in 0u64..100u64,
        count in 1usize..12usize,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let mut inserted = 0usize;
        for i in 0..count {
            let mut nonce = [0u8; 32];
            nonce[0] = i as u8;
            let binding = QueryBinding {
                query_digest: [7u8; 32],
                scope: b"scope:cap".to_vec(),
                issued_at: 10,
                expires_at: 50,
                initial_max_hops: 2,
            };
            let id = RequestIdentity::new([3u8; 32], nonce, binding);
            let cls = ledger.observe(&id, 20);
            if i < capacity {
                prop_assert_eq!(cls, Classification::New);
                inserted += 1;
            } else {
                prop_assert_eq!(cls, Classification::LedgerFull);
            }
        }

        let snap: DedupLedgerSnapshot = ledger.snapshot_at(20);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, inserted);
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(20));
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }

        // After expires_at + grace, inserting a new live request triggers auto-prune
        if capacity > 0 {
            let after_grace = 50u64.saturating_add(grace);
            let fresh_binding = QueryBinding {
                query_digest: [8u8; 32],
                scope: b"scope:fresh".to_vec(),
                issued_at: after_grace,
                expires_at: after_grace.saturating_add(100),
                initial_max_hops: 2,
            };
            let fresh_id = RequestIdentity::new([3u8; 32], [0xFE; 32], fresh_binding);
            prop_assert_eq!(ledger.observe(&fresh_id, after_grace), Classification::New);
            // Production observe() auto-prunes only under capacity pressure
            // (entries.len() >= capacity, b20_request_identity.rs observe);
            // below capacity the expired entries are retained until prune()
            // is called explicitly, so the fresh entry is added to them.
            if inserted >= capacity {
                prop_assert_eq!(ledger.len(), 1);
            } else {
                prop_assert_eq!(ledger.len(), inserted + 1);
            }
        }
    }
}
