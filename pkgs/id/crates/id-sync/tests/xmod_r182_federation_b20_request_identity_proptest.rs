//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! request-ID derivation, binding verification, deduplication lifecycle, replay
//! and cycle detection, expiry tombstones, pruning, and snapshot invariants.
//!
//! Producer batch: `gemini-id-sync-audit-r182` (`Refs #10184, #9106`).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..=48),
        0u64..1_000_000u64,
        1u64..100_000u64,
        1u32..=16u32,
    )
        .prop_map(
            |(query_digest, scope, issued_at, ttl, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at + ttl,
                initial_max_hops,
            },
        )
}

fn arb_identity() -> impl Strategy<Value = RequestIdentity> {
    (any::<OriginKey>(), any::<OriginNonce>(), arb_binding())
        .prop_map(|(origin, nonce, binding)| RequestIdentity::new(origin, nonce, binding))
}

proptest! {
    #[test]
    fn request_id_derivation_is_deterministic_and_input_sensitive(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(),
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, id1);

        let mut flipped_origin = origin;
        flipped_origin[0] ^= 0x01;
        prop_assert_ne!(RequestId::derive(&flipped_origin, &nonce, &binding), id1);

        let mut flipped_nonce = nonce;
        flipped_nonce[0] ^= 0x01;
        prop_assert_ne!(RequestId::derive(&origin, &flipped_nonce, &binding), id1);

        let mut mutated_scope = binding.clone();
        mutated_scope.scope.push(0xAA);
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &mutated_scope), id1);

        let mut mutated_hops = binding;
        mutated_hops.initial_max_hops = mutated_hops.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &mutated_hops), id1);
    }

    #[test]
    fn tampered_identity_rejected_without_mutating_ledger(
        mut identity in arb_identity(),
        peer in any::<PeerKey>(),
        outcome in any::<OutcomeId>(),
        mask in 1u8..=u8::MAX,
    ) {
        let now = identity.binding.issued_at;
        identity.id.0[0] ^= mask;
        prop_assert!(!identity.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::BindingConflict);
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &[peer], &peer, now),
            Classification::BindingConflict
        );
        prop_assert_eq!(
            ledger.complete(&identity, outcome),
            Err(DedupError::InvalidIdentity)
        );
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn lifecycle_in_flight_completed_idempotent_and_conflict(
        identity in arb_identity(),
        outcome1 in any::<OutcomeId>(),
        outcome2 in any::<OutcomeId>(),
    ) {
        prop_assume!(outcome1 != outcome2);
        let now = identity.binding.issued_at;
        let mut ledger = DedupLedger::new(8, 60);

        prop_assert_eq!(
            ledger.complete(&identity, outcome1),
            Err(DedupError::UnknownRequest)
        );
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateInFlight
        );

        prop_assert_eq!(ledger.complete(&identity, outcome1), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome1));
        prop_assert_eq!(ledger.complete(&identity, outcome1), Ok(()));
        prop_assert_eq!(
            ledger.complete(&identity, outcome2),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome1));
        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateCompleted
        );
    }

    #[test]
    fn reused_origin_nonce_with_different_binding_is_replay(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding1 in arb_binding(),
        mut binding2 in arb_binding(),
    ) {
        if binding1.digest() == binding2.digest() {
            binding2.initial_max_hops = binding2.initial_max_hops.wrapping_add(1);
        }
        let id1 = RequestIdentity::new(origin, nonce, binding1);
        let id2 = RequestIdentity::new(origin, nonce, binding2);
        prop_assume!(id1.id != id2.id);

        let now = id1.binding.issued_at.min(id2.binding.issued_at);
        prop_assume!(now < id1.binding.expires_at && now < id2.binding.expires_at);

        let mut ledger = DedupLedger::new(8, 60);
        prop_assert_eq!(ledger.observe(&id1, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id2, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
    }

    #[test]
    fn cycle_detection_blocks_loop_without_mutating_ledger(
        identity in arb_identity(),
        prefix in prop::collection::vec(any::<PeerKey>(), 0..=4),
        suffix in prop::collection::vec(any::<PeerKey>(), 0..=4),
        local_peer in any::<PeerKey>(),
    ) {
        let now = identity.binding.issued_at;
        let mut loop_path = prefix.clone();
        loop_path.push(local_peer);
        loop_path.extend_from_slice(&suffix);

        let mut ledger = DedupLedger::new(8, 60);
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &loop_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        let clean_path: Vec<PeerKey> = prefix
            .into_iter()
            .chain(suffix)
            .filter(|peer| *peer != local_peer)
            .collect();
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &clean_path, &local_peer, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn expiry_tombstone_and_grace_window_pruning(
        identity in arb_identity(),
        outcome in any::<OutcomeId>(),
        grace in 1u64..=10_000u64,
    ) {
        let mut ledger = DedupLedger::new(8, grace);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        let live_now = identity.binding.issued_at;
        prop_assert_eq!(ledger.observe(&identity, live_now), Classification::New);
        prop_assert_eq!(ledger.complete(&identity, outcome), Ok(()));

        let exp_now = identity.binding.expires_at;
        prop_assert_eq!(ledger.observe(&identity, exp_now), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(
            ledger.complete(&identity, outcome),
            Err(DedupError::OutcomeConflict)
        );

        let before_prune = exp_now.saturating_add(grace - 1);
        prop_assert_eq!(ledger.prunable_count(before_prune), 0);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.len(), 1);

        let at_prune = exp_now.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(at_prune), 1);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn capacity_enforcement_and_snapshot_invariants(
        capacity in 0usize..=6usize,
        grace in 0u64..=120u64,
        identities in prop::collection::vec(arb_identity(), 1..=8),
        probe_now in 0u64..2_000_000u64,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        prop_assert_eq!(ledger.capacity(), capacity);

        for (idx, identity) in identities.iter().enumerate() {
            let now = identity.binding.issued_at;
            let verdict = ledger.observe(identity, now);
            if capacity == 0 {
                prop_assert_eq!(verdict, Classification::LedgerFull);
            }
            if verdict == Classification::New && idx % 2 == 0 {
                let outcome = [u8::try_from(idx).unwrap_or(0); 32];
                prop_assert_eq!(ledger.complete(identity, outcome), Ok(()));
            }
        }

        prop_assert!(ledger.len() <= capacity);

        let snap = ledger.snapshot_at(probe_now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(probe_now));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }
    }
}
