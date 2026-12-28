//! Property-based tests for `id_sync::federation::slices::b20_request_identity` (Run 106).
//!
//! Covers `RequestId::derive`/`binding_is_valid` determinism and tamper
//! sensitivity, `DedupLedger` capacity/snapshot/pruning invariants across
//! arbitrary request lifecycles, and `observe_with_path` cycle detection +
//! `complete` outcome-conflict immutability.
//!
//! Refs #4406

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..=48),
        0_u64..=10_000,
        1_u64..=5_000,
        0_u32..=16,
    )
        .prop_map(|(query_digest, scope, issued_at, ttl, initial_max_hops)| {
            QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at.saturating_add(ttl),
                initial_max_hops,
            }
        })
}

proptest! {
    /// `RequestId::derive` is deterministic, `RequestIdentity::new` always
    /// yields a valid binding, and mutating any identity/binding field
    /// invalidates `binding_is_valid()`.
    #[test]
    fn prop_request_id_derive_and_tamper_sensitivity(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        flip_byte in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(identity.id, id1);
        prop_assert!(identity.binding_is_valid());

        let mut bad_id = identity.clone();
        bad_id.id.0[flip_byte] ^= flip_mask;
        prop_assert!(!bad_id.binding_is_valid());

        let mut bad_hops = identity;
        bad_hops.binding.initial_max_hops = bad_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_hops.binding_is_valid());
    }

    /// `DedupLedger::snapshot_at` accounting invariants hold after arbitrary
    /// observe/complete/expire steps, and `prune(now)` removes exactly
    /// `prunable_count(now)` entries.
    #[test]
    fn prop_dedup_ledger_snapshot_and_prune_invariants(
        capacity in 0_usize..=12,
        grace in 0_u64..=500,
        seeds in prop::collection::vec((any::<u8>(), any::<u8>(), 100_u64..=2_000, any::<bool>()), 0..=24),
        prune_now in 0_u64..=3_000,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        prop_assert_eq!(ledger.capacity(), capacity);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        for (i, (orig_seed, nonce_seed, expires_at, should_complete)) in seeds.into_iter().enumerate() {
            let mut origin = [orig_seed; 32];
            origin[0] = orig_seed;
            let mut nonce = [nonce_seed; 32];
            nonce[1] = (i & 0xFF) as u8;
            let binding = QueryBinding {
                query_digest: [nonce_seed; 32],
                scope: vec![orig_seed, nonce_seed],
                issued_at: 0,
                expires_at,
                initial_max_hops: 4,
            };
            let ident = RequestIdentity::new(origin, nonce, binding);
            let verdict = ledger.observe(&ident, 50);
            if capacity == 0 {
                prop_assert_eq!(verdict, Classification::LedgerFull);
            } else if verdict == Classification::New && should_complete {
                let outcome = [orig_seed ^ nonce_seed; 32];
                prop_assert_eq!(ledger.complete(&ident, outcome), Ok(()));
                prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome));
            }
        }

        let snap = ledger.snapshot_at(prune_now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert!(snap.total_entries <= capacity);
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(prune_now));

        let expected_pruned = snap.prunable_at;
        let removed = ledger.prune(prune_now);
        prop_assert_eq!(removed, expected_pruned);
        prop_assert_eq!(ledger.prunable_count(prune_now), 0);
    }

    /// `observe_with_path` reports `Cycle` without registering work when
    /// `local_peer` is in the path before expiry, and `complete` preserves
    /// the first outcome against conflicting completions.
    #[test]
    fn prop_cycle_detection_and_outcome_conflict_immutability(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(outcome_a != outcome_b);
        let ident = RequestIdentity::new(origin, nonce, binding.clone());
        let now = binding.issued_at;
        let mut ledger = DedupLedger::new(8, 60);

        let cycle_verdict = ledger.observe_with_path(&ident, &[other_peer, local_peer], &local_peer, now);
        prop_assert_eq!(cycle_verdict, Classification::Cycle);
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(ledger.observe(&ident, now), Classification::New);
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&ident, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateCompleted);
    }
}
