//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! (Refs #10184, #9106).
//!
//! Exercises canonical query-binding encoding, stateless request-ID derivation
//! and tamper detection, duplicate vs. replay vs. cycle vs. expiry classification,
//! idempotent completion and outcome-conflict rejection, finite capacity bounds,
//! cleanup-grace pruning, and `DedupLedgerSnapshot` accounting invariants.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding(min_expires: u64, max_expires: u64) -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        proptest::collection::vec(any::<u8>(), 0..=48),
        0u64..=min_expires,
        min_expires..=max_expires,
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
    #[test]
    fn prop_canonical_bytes_and_request_id_binding_sensitivity(
        origin in any::<OriginKey>(),
        nonce_a in any::<OriginNonce>(),
        nonce_b in any::<OriginNonce>(),
        binding in arb_binding(100, 10_000),
        alt_hops in any::<u32>(),
        outcome in any::<OutcomeId>(),
    ) {
        let canonical = binding.canonical_bytes();
        prop_assert_eq!(canonical.len(), 32 + 4 + binding.scope.len() + 8 + 8 + 4);

        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        prop_assert!(id_a.binding_is_valid());
        prop_assert_eq!(id_a.id, RequestId::derive(&origin, &nonce_a, &binding));

        if nonce_a != nonce_b {
            let id_b = RequestIdentity::new(origin, nonce_b, binding.clone());
            prop_assert_ne!(id_a.id, id_b.id);
        }

        if alt_hops != binding.initial_max_hops {
            let mut tampered = id_a;
            tampered.binding.initial_max_hops = alt_hops;
            prop_assert!(!tampered.binding_is_valid());

            let mut ledger = DedupLedger::new(8, 30);
            prop_assert_eq!(ledger.observe(&tampered, 50), Classification::BindingConflict);
            prop_assert!(ledger.is_empty());
            prop_assert_eq!(ledger.complete(&tampered, outcome), Err(DedupError::InvalidIdentity));
        }
    }

    #[test]
    fn prop_in_flight_duplicate_and_idempotent_completion_cache(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(200, 10_000),
        now in 0u64..200u64,
        outcome_a in any::<OutcomeId>(),
        outcome_b in any::<OutcomeId>(),
    ) {
        let identity = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(8, 60);

        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));

        if outcome_a != outcome_b {
            prop_assert_eq!(
                ledger.complete(&identity, outcome_b),
                Err(DedupError::OutcomeConflict)
            );
            prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        }
    }

    #[test]
    fn prop_same_origin_nonce_different_binding_is_replay(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding_a in arb_binding(200, 10_000),
        binding_b in arb_binding(200, 10_000),
        now in 0u64..200u64,
    ) {
        prop_assume!(binding_a != binding_b);
        let id_a = RequestIdentity::new(origin, nonce, binding_a);
        let id_b = RequestIdentity::new(origin, nonce, binding_b);
        prop_assume!(id_a.id != id_b.id);

        let mut ledger = DedupLedger::new(8, 60);
        prop_assert_eq!(ledger.observe(&id_a, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
    }

    #[test]
    fn prop_cycle_classification_does_not_register_work(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(200, 5_000),
        local_peer in any::<PeerKey>(),
        other_peers in proptest::collection::vec(any::<PeerKey>(), 0..=8),
        insert_idx in 0usize..=8usize,
        now in 0u64..200u64,
    ) {
        let expires_at = binding.expires_at;
        let identity = RequestIdentity::new(origin, nonce, binding);

        let clean_path: Vec<PeerKey> = other_peers
            .into_iter()
            .filter(|peer| *peer != local_peer)
            .collect();
        let mut looped_path = clean_path.clone();
        let pos = insert_idx.min(looped_path.len());
        looped_path.insert(pos, local_peer);

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &looped_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        prop_assert_eq!(
            ledger.observe_with_path(&identity, &looped_path, &local_peer, expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(
            ledger.observe_with_path(&identity, &clean_path, &local_peer, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn prop_expiry_tombstone_prevents_rerun_and_completion(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(100, 5_000),
        now_before in 0u64..100u64,
        after_offset in 0u64..=500u64,
        outcome in any::<OutcomeId>(),
    ) {
        let expires_at = binding.expires_at;
        let identity = RequestIdentity::new(origin, nonce, binding);

        let mut fresh_ledger = DedupLedger::new(4, 100);
        prop_assert_eq!(
            fresh_ledger.observe(&identity, expires_at.saturating_add(after_offset)),
            Classification::Expired
        );
        prop_assert!(fresh_ledger.is_empty());

        let mut ledger = DedupLedger::new(4, 100);
        prop_assert_eq!(ledger.observe(&identity, now_before), Classification::New);
        let expired_time = expires_at.saturating_add(after_offset);
        prop_assert_eq!(ledger.observe(&identity, expired_time), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(
            ledger.complete(&identity, outcome),
            Err(DedupError::OutcomeConflict)
        );
    }

    #[test]
    fn prop_capacity_bound_and_grace_window_pruning(
        origin in any::<OriginKey>(),
        capacity in 1usize..=8usize,
        grace in 0u64..=100u64,
        expires_at in 100u64..=2_000u64,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        for idx in 0..capacity {
            let mut nonce = [0u8; 32];
            nonce[0] = u8::try_from(idx).unwrap_or(u8::MAX);
            let binding = QueryBinding {
                query_digest: [7u8; 32],
                scope: b"scope:cap".to_vec(),
                issued_at: 10,
                expires_at,
                initial_max_hops: 2,
            };
            let id = RequestIdentity::new(origin, nonce, binding);
            prop_assert_eq!(ledger.observe(&id, 50), Classification::New);
        }

        let extra_id = RequestIdentity::new(
            origin,
            [0xffu8; 32],
            QueryBinding {
                query_digest: [7u8; 32],
                scope: b"scope:cap".to_vec(),
                issued_at: 10,
                expires_at,
                initial_max_hops: 2,
            },
        );
        prop_assert_eq!(ledger.observe(&extra_id, 50), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), capacity);

        let prune_at = expires_at.saturating_add(grace);
        if prune_at > 0 {
            let before_prune = prune_at - 1;
            prop_assert_eq!(ledger.prunable_count(before_prune), 0);
            prop_assert_eq!(ledger.prune(before_prune), 0);
            prop_assert_eq!(ledger.len(), capacity);
        }

        prop_assert_eq!(ledger.prunable_count(prune_at), capacity);
        prop_assert_eq!(ledger.prune(prune_at), capacity);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn prop_snapshot_accounting_invariants(
        origin in any::<OriginKey>(),
        capacity in 0usize..=10usize,
        grace in 0u64..=50u64,
        item_count in 0usize..=10usize,
        eval_now in 0u64..=400u64,
        outcome in any::<OutcomeId>(),
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        for idx in 0..item_count {
            let mut nonce = [0u8; 32];
            nonce[0] = u8::try_from(idx).unwrap_or(u8::MAX);
            nonce[1] = 0x5a;
            let expires_at = 100 + u64::try_from(idx).unwrap_or(0) * 30;
            let id = RequestIdentity::new(
                origin,
                nonce,
                QueryBinding {
                    query_digest: [3u8; 32],
                    scope: vec![u8::try_from(idx).unwrap_or(0)],
                    issued_at: 10,
                    expires_at,
                    initial_max_hops: 4,
                },
            );
            let verdict = ledger.observe(&id, 50);
            if verdict == Classification::New {
                match idx % 3 {
                    0 => {
                        let _ = ledger.complete(&id, outcome);
                    }
                    1 => {
                        let _ = ledger.observe(&id, expires_at);
                    }
                    _ => {}
                }
            }
        }

        let snap = ledger.snapshot_at(eval_now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(
            snap.total_entries,
            snap.in_flight + snap.completed + snap.tombstones
        );
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(eval_now));
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
        }
    }

    #[test]
    fn prop_unknown_request_completion_rejected(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        binding in arb_binding(100, 10_000),
        outcome in any::<OutcomeId>(),
    ) {
        let identity = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(4, 30);
        prop_assert_eq!(
            ledger.complete(&identity, outcome),
            Err(DedupError::UnknownRequest)
        );
        prop_assert!(ledger.is_empty());
    }
}
