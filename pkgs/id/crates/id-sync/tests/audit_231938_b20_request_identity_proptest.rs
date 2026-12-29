//! Property-based invariants for `federation::slices::b20_request_identity`.
//!
//! Covers `QueryBinding` canonical encoding and digest sensitivity,
//! `RequestId::derive` determinism, `DedupLedger` lifecycle transitions
//! (`New` -> `DuplicateInFlight` -> `complete` -> `DuplicateCompleted`),
//! replay/cycle/expiry/binding-conflict classification, capacity enforcement
//! (`LedgerFull`), grace-window pruning, and `DedupLedgerSnapshot` accounting.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..32),
        10u64..10_000,
        10u64..10_000,
        1u32..16,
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
    fn request_id_derivation_is_deterministic_and_tamper_evident(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(),
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);
        prop_assert!(!binding.canonical_bytes().is_empty());

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(identity.id, id1);
        prop_assert!(identity.binding_is_valid());

        let mut alt_binding = binding;
        alt_binding.initial_max_hops = alt_binding.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &alt_binding), id1);

        let mut tampered = identity;
        tampered.id.0[0] ^= 0x01;
        prop_assert!(!tampered.binding_is_valid());
    }

    #[test]
    fn lifecycle_new_duplicate_complete_and_outcome_immutability(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(),
        outcome_a in any::<OutcomeId>(),
        outcome_b in any::<OutcomeId>(),
    ) {
        let mut ledger = DedupLedger::new(8, 60);
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let now = binding.issued_at;

        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert!(!ledger.is_empty());
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));

        if outcome_b != outcome_a {
            prop_assert_eq!(
                ledger.complete(&identity, outcome_b),
                Err(DedupError::OutcomeConflict)
            );
            prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        }

        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);
        prop_assert_eq!(ledger.observe(&identity, binding.expires_at), Classification::Expired);
    }

    #[test]
    fn replay_cycle_and_binding_conflict_classifications(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(),
        local_peer in any::<PeerKey>(),
        other_peer in any::<PeerKey>(),
    ) {
        let mut ledger = DedupLedger::new(8, 30);
        let id_a = RequestIdentity::new(origin, nonce, binding.clone());
        let now = binding.issued_at;

        let cycle_path = vec![other_peer, local_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &cycle_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        let mut tampered = id_a.clone();
        tampered.id.0[31] ^= 0xFF;
        prop_assert_eq!(ledger.observe(&tampered, now), Classification::BindingConflict);
        prop_assert_eq!(
            ledger.complete(&tampered, [0u8; 32]),
            Err(DedupError::InvalidIdentity)
        );

        prop_assert_eq!(ledger.observe(&id_a, now), Classification::New);

        let mut replay_binding = binding;
        replay_binding.scope.push(0x42);
        let id_b = RequestIdentity::new(origin, nonce, replay_binding);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::Replay);
    }

    #[test]
    fn capacity_enforcement_and_grace_window_pruning(
        capacity in 1usize..12,
        grace in 0u64..500,
        origin in any::<OriginKey>(),
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        prop_assert_eq!(ledger.capacity(), capacity);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        let issued_at = 1_000u64;
        let expires_at = 1_100u64;

        for idx in 0..capacity {
            let mut nonce = [0u8; 32];
            let idx_u64 = u64::try_from(idx).unwrap_or(0);
            let idx_u8 = u8::try_from(idx).unwrap_or(0);
            nonce[..8].copy_from_slice(&idx_u64.to_be_bytes());
            let binding = QueryBinding {
                query_digest: [idx_u8; 32],
                scope: b"scope".to_vec(),
                issued_at,
                expires_at,
                initial_max_hops: 3,
            };
            let identity = RequestIdentity::new(origin, nonce, binding);
            prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        }

        let snap_full = ledger.snapshot_at(issued_at);
        prop_assert_eq!(snap_full.total_entries, capacity);
        prop_assert_eq!(snap_full.in_flight, capacity);
        prop_assert_eq!(snap_full.completed, 0);
        prop_assert_eq!(snap_full.remaining_capacity, 0);
        prop_assert_eq!(snap_full.utilization_bps, 10_000);
        prop_assert_eq!(
            snap_full.in_flight + snap_full.completed + snap_full.tombstones,
            snap_full.total_entries
        );

        let overflow_binding = QueryBinding {
            query_digest: [0xEE; 32],
            scope: b"scope".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 3,
        };
        let overflow_id = RequestIdentity::new(origin, [0xFF; 32], overflow_binding);
        prop_assert_eq!(ledger.observe(&overflow_id, issued_at), Classification::LedgerFull);

        prop_assert_eq!(ledger.prune(issued_at), 0);
        let after_grace = expires_at.saturating_add(grace).saturating_add(1);
        prop_assert_eq!(ledger.prunable_count(after_grace), capacity);
        prop_assert_eq!(ledger.prune(after_grace), capacity);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }
}

#[test]
fn unknown_request_completion_and_zero_capacity_boundaries() {
    let mut ledger = DedupLedger::new(0, 10);
    let binding = QueryBinding {
        query_digest: [1u8; 32],
        scope: b"s".to_vec(),
        issued_at: 10,
        expires_at: 100,
        initial_max_hops: 2,
    };
    let identity = RequestIdentity::new([2u8; 32], [3u8; 32], binding);
    assert_eq!(ledger.observe(&identity, 10), Classification::LedgerFull);
    assert_eq!(
        ledger.complete(&identity, [4u8; 32]),
        Err(DedupError::UnknownRequest)
    );
    let snap = ledger.snapshot_at(10);
    assert_eq!(snap.total_entries, 0);
    assert_eq!(snap.remaining_capacity, 0);
    assert!(snap.utilization_bps <= 10_000);
}
