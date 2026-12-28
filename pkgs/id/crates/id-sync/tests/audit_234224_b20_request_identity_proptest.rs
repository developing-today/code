#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b20_request_identity`] (Run 115).
//!
//! Covers canonical `QueryBinding` wire layout and `RequestId` derivation sensitivity,
//! `DedupLedger::observe` verdict precedence (binding conflict, expiry/tombstone,
//! in-flight and completed duplicates, origin-nonce replay, finite capacity without
//! live-entry eviction), `observe_with_path` cycle detection without ledger mutation,
//! `complete` idempotency and conflict errors, `prune` with `u64::MAX` grace saturation,
//! and `DedupLedgerSnapshot` accounting conservation invariants.
//!
//! Refs #10184, #9106.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OutcomeId, PeerKey, QueryBinding, RequestId,
    RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..64),
        0u64..1_000_000,
        1u64..100_000,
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
    fn canonical_bytes_layout_and_field_tamper_sensitivity(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        other_nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
    ) {
        prop_assume!(nonce != other_nonce);

        let bytes = binding.canonical_bytes();
        let expected_len = 32 + 4 + binding.scope.len() + 8 + 8 + 4;
        prop_assert_eq!(bytes.len(), expected_len);
        prop_assert_eq!(&bytes[..32], &binding.query_digest);
        let scope_len = u32::try_from(binding.scope.len()).unwrap();
        prop_assert_eq!(&bytes[32..36], &scope_len.to_be_bytes());
        prop_assert_eq!(&bytes[36..36 + binding.scope.len()], binding.scope.as_slice());

        let id = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(id.binding_is_valid());

        // Distinct nonce for identical (origin, binding) yields a distinct RequestId.
        let id_other_nonce = RequestIdentity::new(origin, other_nonce, binding.clone());
        prop_assert_ne!(id.id, id_other_nonce.id);

        // Mutating any single binding field under the original ID invalidates it.
        let mut t_digest = id.clone();
        t_digest.binding.query_digest[0] ^= 1;
        prop_assert!(!t_digest.binding_is_valid());

        let mut t_scope = id.clone();
        t_scope.binding.scope.push(0xAA);
        prop_assert!(!t_scope.binding_is_valid());

        let mut t_issued = id.clone();
        t_issued.binding.issued_at = t_issued.binding.issued_at.wrapping_add(1);
        prop_assert!(!t_issued.binding_is_valid());

        let mut t_expires = id.clone();
        t_expires.binding.expires_at = t_expires.binding.expires_at.wrapping_add(1);
        prop_assert!(!t_expires.binding_is_valid());

        let mut t_hops = id.clone();
        t_hops.binding.initial_max_hops = t_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!t_hops.binding_is_valid());

        let mut t_id = id;
        t_id.id = RequestId({
            let mut raw = t_id.id.0;
            raw[0] ^= 0xFF;
            raw
        });
        prop_assert!(!t_id.binding_is_valid());
    }

    #[test]
    fn lifecycle_duplicates_replay_completion_and_tombstone_transition(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        outcome_a in any::<OutcomeId>(),
        outcome_b in any::<OutcomeId>(),
        grace in 1u64..10_000,
    ) {
        prop_assume!(outcome_a != outcome_b);

        let mut ledger = DedupLedger::new(4, grace);
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        let live_now = binding.issued_at;

        // First sight registers in-flight; second sight is DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::New);
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);

        // Same (origin, nonce) with a different binding is Replay.
        let mut alt_binding = binding.clone();
        alt_binding.initial_max_hops = alt_binding.initial_max_hops.wrapping_add(1);
        let replay_id = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_ne!(replay_id.id, id.id);
        prop_assert_eq!(ledger.observe(&replay_id, live_now), Classification::Replay);

        // Complete once, repeat idempotently, reject conflicting outcome.
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&id, live_now), Classification::DuplicateCompleted);

        // At expires_at, observe returns Expired and converts entry to Tombstone.
        prop_assert_eq!(ledger.observe(&id, binding.expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.complete(&id, outcome_a), Err(DedupError::OutcomeConflict));

        // Tombstone remains unprunable before expires_at + grace, and prunable at/after.
        let before_prune = binding.expires_at.saturating_add(grace - 1);
        prop_assert_eq!(ledger.prunable_count(before_prune), 0);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.len(), 1);

        let at_prune = binding.expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(at_prune), 1);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn observe_with_path_precedence_and_no_mutation_on_cycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        local_peer in any::<PeerKey>(),
        other_peer in any::<PeerKey>(),
    ) {
        prop_assume!(local_peer != other_peer);
        let mut ledger = DedupLedger::new(4, 10);
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        let path_with_cycle = vec![other_peer, local_peer];

        // Invalid binding takes precedence over Cycle.
        let mut bad = id.clone();
        bad.binding.initial_max_hops = bad.binding.initial_max_hops.wrapping_add(1);
        prop_assert_eq!(
            ledger.observe_with_path(&bad, &path_with_cycle, &local_peer, binding.issued_at),
            Classification::BindingConflict
        );

        // Expired takes precedence over Cycle.
        prop_assert_eq!(
            ledger.observe_with_path(&id, &path_with_cycle, &local_peer, binding.expires_at),
            Classification::Expired
        );

        // Live cycle does not register work or consume capacity.
        prop_assert_eq!(
            ledger.observe_with_path(&id, &path_with_cycle, &local_peer, binding.issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        // Without local_peer in path, request registers normally.
        prop_assert_eq!(
            ledger.observe_with_path(&id, &[other_peer], &local_peer, binding.issued_at),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn capacity_bounds_snapshot_conservation_and_u64_max_grace_safety(
        origin in any::<[u8; 32]>(),
        capacity in 0usize..=6,
        num_requests in 1usize..=10,
        base_time in 10u64..1000,
    ) {
        let mut ledger = DedupLedger::new(capacity, u64::MAX);
        prop_assert_eq!(ledger.capacity(), capacity);
        prop_assert_eq!(ledger.cleanup_grace_secs(), u64::MAX);

        for i in 0..num_requests {
            let mut nonce = [0u8; 32];
            nonce[0] = u8::try_from(i).unwrap();
            let binding = QueryBinding {
                query_digest: [u8::try_from(i).unwrap(); 32],
                scope: b"scope:cap".to_vec(),
                issued_at: base_time,
                expires_at: base_time + 100,
                initial_max_hops: 2,
            };
            let id = RequestIdentity::new(origin, nonce, binding);
            let cls = ledger.observe(&id, base_time);
            if i < capacity {
                prop_assert_eq!(cls, Classification::New);
            } else {
                prop_assert_eq!(cls, Classification::LedgerFull);
            }
        }

        let snap = ledger.snapshot_at(base_time + 50);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.total_entries, snap.in_flight + snap.completed + snap.tombstones);
        prop_assert_eq!(snap.total_entries, snap.nonce_entries);
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(base_time + 50));

        // With u64::MAX grace, expires_at.saturating_add(u64::MAX) == u64::MAX,
        // so nothing is prunable at u64::MAX - 1, preventing wrap-around eviction.
        prop_assert_eq!(ledger.prunable_count(u64::MAX - 1), 0);
        prop_assert_eq!(ledger.prune(u64::MAX - 1), 0);
    }
}
