#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b20_request_identity` (#10184).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn binding_strategy() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        proptest::collection::vec(any::<u8>(), 0..32),
        0u64..10_000,
        1u64..1_000,
        1u32..32,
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

proptest! {
    #[test]
    fn request_id_derivation_deterministic_and_tamper_sensitive(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in binding_strategy(),
    ) {
        let req = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(req.binding_is_valid());
        prop_assert_eq!(req.id, RequestId::derive(&origin, &nonce, &binding));

        let mut tampered = req.clone();
        tampered.binding.initial_max_hops = tampered.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 10);
        prop_assert_eq!(
            ledger.observe(&tampered, binding.issued_at),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn observe_complete_duplicate_outcome_conflict_and_expiry(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in binding_strategy(),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(outcome_a != outcome_b);

        let req = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(8, 20);

        prop_assert_eq!(ledger.observe(&req, binding.issued_at), Classification::New);
        prop_assert_eq!(
            ledger.observe(&req, binding.issued_at),
            Classification::DuplicateInFlight
        );
        prop_assert_eq!(ledger.cached_outcome(&req.id), None);

        prop_assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
        prop_assert_eq!(
            ledger.complete(&req, outcome_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&req.id), Some(outcome_a));
        prop_assert_eq!(
            ledger.observe(&req, binding.issued_at),
            Classification::DuplicateCompleted
        );

        prop_assert_eq!(ledger.observe(&req, binding.expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&req.id), None);
    }

    #[test]
    fn nonce_reuse_is_replay_and_visited_path_is_cycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in binding_strategy(),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
    ) {
        let req1 = RequestIdentity::new(origin, nonce, binding.clone());
        let mut b2 = binding.clone();
        b2.query_digest[0] ^= 0x01;
        let req2 = RequestIdentity::new(origin, nonce, b2);

        let mut ledger = DedupLedger::new(8, 10);
        prop_assert_eq!(
            ledger.observe_with_path(&req1, &[other_peer, local_peer], &local_peer, binding.issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(ledger.observe(&req1, binding.issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&req2, binding.issued_at), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn capacity_full_and_prune_after_cleanup_grace(
        origin in any::<[u8; 32]>(),
        nonce1 in any::<[u8; 32]>(),
        nonce2 in any::<[u8; 32]>(),
        binding in binding_strategy(),
        grace in 1u64..200,
    ) {
        prop_assume!(nonce1 != nonce2);

        let req1 = RequestIdentity::new(origin, nonce1, binding.clone());
        let req2 = RequestIdentity::new(origin, nonce2, binding.clone());
        let mut ledger = DedupLedger::new(1, grace);

        prop_assert_eq!(ledger.observe(&req1, binding.issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&req2, binding.issued_at), Classification::LedgerFull);

        let snap = ledger.snapshot_at(binding.issued_at);
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.total_entries, 1);
        prop_assert_eq!(snap.remaining_capacity, 0);
        prop_assert_eq!(snap.utilization_bps, 10_000);

        let before_grace = binding.expires_at + grace - 1;
        prop_assert_eq!(ledger.prunable_count(before_grace), 0);
        prop_assert_eq!(ledger.prune(before_grace), 0);

        let at_grace = binding.expires_at + grace;
        prop_assert_eq!(ledger.prunable_count(at_grace), 1);
        prop_assert_eq!(ledger.prune(at_grace), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }
}
