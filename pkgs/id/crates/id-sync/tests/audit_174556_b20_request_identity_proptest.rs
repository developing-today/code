#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b20_request_identity` (Run 109).
//!
//! Covers canonical `QueryBinding` / `RequestId` derivation sensitivity to every field,
//! `DedupLedger::observe` verdict precedence (BindingConflict, Expired/Tombstone,
//! DuplicateInFlight, DuplicateCompleted, Replay, LedgerFull, New), `observe_with_path`
//! cycle detection without mutation, `complete` idempotency and conflict errors,
//! `prune` grace-window saturation, and `snapshot_at` conservation invariants.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        prop::collection::vec(any::<u8>(), 0..48),
        any::<u64>(),
        any::<u64>(),
        any::<u32>(),
    )
        .prop_map(
            |(query_digest, scope, issued_at, expires_at, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at,
                initial_max_hops,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_id_derivation_is_deterministic_and_sensitive_to_every_field(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        flip_idx in 0usize..32,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let ident = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(ident.binding_is_valid());
        prop_assert_eq!(ident.id, RequestId::derive(&origin, &nonce, &binding));

        // Canonical bytes length exact formula: 32 + 4 + scope.len() + 8 + 8 + 4
        prop_assert_eq!(binding.canonical_bytes().len(), 56 + binding.scope.len());

        // Mutating any single input invalidates binding_is_valid
        let mut bad_origin = ident.clone();
        bad_origin.origin[flip_idx] ^= flip_mask;
        prop_assert!(!bad_origin.binding_is_valid());

        let mut bad_nonce = ident.clone();
        bad_nonce.nonce[flip_idx] ^= flip_mask;
        prop_assert!(!bad_nonce.binding_is_valid());

        let mut bad_qdigest = ident.clone();
        bad_qdigest.binding.query_digest[flip_idx] ^= flip_mask;
        prop_assert!(!bad_qdigest.binding_is_valid());

        let mut bad_scope = ident.clone();
        bad_scope.binding.scope.push(flip_mask);
        prop_assert!(!bad_scope.binding_is_valid());

        let mut bad_issued = ident.clone();
        bad_issued.binding.issued_at ^= 1;
        prop_assert!(!bad_issued.binding_is_valid());

        let mut bad_expires = ident.clone();
        bad_expires.binding.expires_at ^= 1;
        prop_assert!(!bad_expires.binding_is_valid());

        let mut bad_hops = ident.clone();
        bad_hops.binding.initial_max_hops ^= 1;
        prop_assert!(!bad_hops.binding_is_valid());

        let mut bad_id = ident.clone();
        bad_id.id.0[flip_idx] ^= flip_mask;
        prop_assert!(!bad_id.binding_is_valid());
    }

    #[test]
    fn observe_complete_duplicate_replay_and_tombstone_lifecycle(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        mut binding in arb_binding(),
        outcome1 in arb_bytes32(),
        mut outcome2 in arb_bytes32(),
        now in 0u64..100_000,
        ttl in 1u64..500,
        grace in 0u64..500,
    ) {
        if outcome1 == outcome2 {
            outcome2[0] ^= 1;
        }
        binding.expires_at = now + ttl;
        let ident = RequestIdentity::new(origin, nonce, binding.clone());

        let mut ledger = DedupLedger::new(4, grace);
        prop_assert_eq!(ledger.observe(&ident, now), Classification::New);
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);

        // Same (origin, nonce) with different binding -> Replay
        let mut alt_binding = binding.clone();
        alt_binding.initial_max_hops = alt_binding.initial_max_hops.wrapping_add(1);
        let replay_ident = RequestIdentity::new(origin, nonce, alt_binding);
        prop_assert_ne!(replay_ident.id, ident.id);
        prop_assert_eq!(ledger.observe(&replay_ident, now), Classification::Replay);

        // Completing with invalid identity fails without mutation
        let mut invalid_ident = ident.clone();
        invalid_ident.id.0[0] ^= 1;
        prop_assert_eq!(
            ledger.complete(&invalid_ident, outcome1),
            Err(DedupError::InvalidIdentity)
        );
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);

        // Complete idempotency and conflict rejection
        prop_assert_eq!(ledger.complete(&ident, outcome1), Ok(()));
        prop_assert_eq!(ledger.complete(&ident, outcome1), Ok(()));
        prop_assert_eq!(
            ledger.complete(&ident, outcome2),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome1));
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateCompleted);

        // At expires_at, observe transitions entry to Tombstone and returns Expired
        let exp = binding.expires_at;
        prop_assert_eq!(ledger.observe(&ident, exp), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);
        // Once tombstoned, even observing at an earlier time still returns Expired
        prop_assert_eq!(ledger.observe(&ident, now), Classification::Expired);
        // Completing a tombstoned entry fails with OutcomeConflict
        prop_assert_eq!(
            ledger.complete(&ident, outcome1),
            Err(DedupError::OutcomeConflict)
        );

        // Pruning before expires_at + grace keeps tombstone; at expires_at + grace removes it
        if grace > 0 {
            prop_assert_eq!(ledger.prune(exp + grace - 1), 0);
            prop_assert_eq!(ledger.len(), 1);
        }
        prop_assert_eq!(ledger.prune(exp + grace), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn observe_with_path_classifies_cycle_without_mutating_ledger(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        mut binding in arb_binding(),
        local_peer in arb_bytes32(),
        other_peers in prop::collection::vec(arb_bytes32(), 0..6),
        now in 0u64..100_000,
        ttl in 1u64..500,
    ) {
        binding.expires_at = now + ttl;
        let ident = RequestIdentity::new(origin, nonce, binding.clone());

        let mut path = other_peers.clone();
        path.push(local_peer);

        let mut ledger = DedupLedger::new(2, 10);
        // Active request with local_peer in path -> Cycle, does not register work
        prop_assert_eq!(
            ledger.observe_with_path(&ident, &path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        // Expired request returns Expired even if local_peer is in path
        prop_assert_eq!(
            ledger.observe_with_path(&ident, &path, &local_peer, binding.expires_at),
            Classification::Expired
        );

        // Invalid binding returns BindingConflict even if local_peer is in path
        let mut bad = ident.clone();
        bad.id.0[0] ^= 1;
        prop_assert_eq!(
            ledger.observe_with_path(&bad, &path, &local_peer, now),
            Classification::BindingConflict
        );
    }

    #[test]
    fn capacity_enforcement_auto_prune_and_snapshot_conservation(
        capacity in 0usize..8,
        grace in prop_oneof![0u64..50, Just(u64::MAX)],
        specs in prop::collection::vec((1u64..100, any::<bool>()), 0..14),
        query_now in 0u64..200,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let origin = [0xAA; 32];
        let base_now = 10u64;

        for (idx, (ttl, should_complete)) in specs.iter().enumerate() {
            let mut nonce = [0u8; 32];
            nonce[0] = (idx as u8).wrapping_add(1);
            let binding = QueryBinding {
                query_digest: [idx as u8; 32],
                scope: b"scope:cap".to_vec(),
                issued_at: base_now,
                expires_at: base_now + *ttl,
                initial_max_hops: 4,
            };
            let ident = RequestIdentity::new(origin, nonce, binding);
            let class = ledger.observe(&ident, base_now);
            if capacity == 0 {
                prop_assert_eq!(class, Classification::LedgerFull);
            } else if ledger.len() <= capacity && class == Classification::New && *should_complete {
                prop_assert_eq!(ledger.complete(&ident, [idx as u8; 32]), Ok(()));
            }
            prop_assert!(ledger.len() <= capacity);
        }

        let snap = ledger.snapshot_at(query_now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(query_now));
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }

        // Pruning at query_now removes exactly snap.prunable_at entries
        let removed = ledger.prune(query_now);
        prop_assert_eq!(removed, snap.prunable_at);
        prop_assert_eq!(ledger.len(), snap.total_entries - removed);
    }
}
