//! Property-based audit suite for `id_sync::federation::slices::b20_request_identity`
//! (Run 160, Refs #10184).
//!
//! Covers `RequestIdentity` derivation determinism and field sensitivity, `DedupLedger`
//! classification order (`BindingConflict`, `Cycle`, `Expired`, `DuplicateInFlight`,
//! `DuplicateCompleted`, `Replay`, `LedgerFull`, `New`), `complete` idempotence and
//! `OutcomeConflict` immutability, finite capacity with grace-window pruning, and
//! `DedupLedgerSnapshot` accounting invariants.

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
    #[test]
    fn request_identity_derivation_is_deterministic_and_field_sensitive(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..=24),
        issued_at in 1_u64..=100_000_u64,
        span in 1_u64..=10_000_u64,
        max_hops in 1_u32..=8_u32,
    ) {
        let binding = make_binding(q_digest, scope, issued_at, issued_at + span, max_hops);
        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce, binding);
        prop_assert_eq!(&id1, &id2);
        prop_assert!(id1.binding_is_valid());
        prop_assert_eq!(id1.id, RequestId::derive(&origin, &nonce, &id1.binding));

        // Mutating any binding field under the old ID invalidates binding_is_valid and yields BindingConflict.
        let mut ledger = DedupLedger::new(8, 30);

        let mut bad_scope = id1.clone();
        bad_scope.binding.scope.push(0x42);
        prop_assert!(!bad_scope.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_scope, issued_at), Classification::BindingConflict);

        let mut bad_hops = id1.clone();
        bad_hops.binding.initial_max_hops = bad_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_hops.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_hops, issued_at), Classification::BindingConflict);

        let mut bad_exp = id1;
        bad_exp.binding.expires_at = bad_exp.binding.expires_at.wrapping_add(1);
        prop_assert!(!bad_exp.binding_is_valid());
        prop_assert_eq!(ledger.observe(&bad_exp, issued_at), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_lifecycle_cycle_duplicate_replay_and_outcome_immutability(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest_a in any::<[u8; 32]>(),
        q_digest_b in any::<[u8; 32]>(),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
        issued_at in 10_u64..=10_000_u64,
        span in 20_u64..=5_000_u64,
    ) {
        prop_assume!(q_digest_a != q_digest_b);
        prop_assume!(local_peer != other_peer);
        prop_assume!(outcome_a != outcome_b);

        let expires_at = issued_at + span;
        let id_a = RequestIdentity::new(
            origin,
            nonce,
            make_binding(q_digest_a, b"scope:a".to_vec(), issued_at, expires_at, 4),
        );
        let id_replay = RequestIdentity::new(
            origin,
            nonce,
            make_binding(q_digest_b, b"scope:a".to_vec(), issued_at, expires_at, 4),
        );

        let mut ledger = DedupLedger::new(8, 30);

        // Cycle detection does not register work.
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &[other_peer, local_peer], &local_peer, issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // First observation without local_peer in path registers New; repeat is DuplicateInFlight.
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &[other_peer], &local_peer, issued_at),
            Classification::New
        );
        prop_assert_eq!(ledger.observe(&id_a, issued_at + 1), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), None);

        // Reusing the same (origin, nonce) for a different request ID is Replay.
        prop_assert_eq!(ledger.observe(&id_replay, issued_at + 1), Classification::Replay);

        // Completion is idempotent for same outcome and rejects different outcomes.
        prop_assert_eq!(ledger.complete(&id_a, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id_a, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id_a, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&id_a, issued_at + 2), Classification::DuplicateCompleted);

        // At expiry, observe returns Expired and converts entry to Tombstone.
        prop_assert_eq!(ledger.observe(&id_a, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), None);
        prop_assert_eq!(ledger.complete(&id_a, outcome_a), Err(DedupError::OutcomeConflict));
    }

    #[test]
    fn dedup_ledger_capacity_grace_pruning_and_snapshot_accounting(
        origin in any::<[u8; 32]>(),
        cap in 1_usize..=6_usize,
        grace in 10_u64..=200_u64,
        base_exp in 100_u64..=1_000_u64,
    ) {
        let mut ledger = DedupLedger::new(cap, grace);
        for idx in 0..cap {
            let mut nonce = [0_u8; 32];
            nonce[0] = idx as u8;
            let id = RequestIdentity::new(
                origin,
                nonce,
                make_binding([idx as u8; 32], b"s".to_vec(), 10, base_exp, 3),
            );
            prop_assert_eq!(ledger.observe(&id, 50), Classification::New);
        }

        // Next live request beyond capacity must fail with LedgerFull without evicting live entries.
        let extra = RequestIdentity::new(
            origin,
            [0xFF; 32],
            make_binding([0xEE; 32], b"s".to_vec(), 10, base_exp, 3),
        );
        prop_assert_eq!(ledger.observe(&extra, 50), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), cap);
        prop_assert_eq!(ledger.nonce_len(), cap);

        let snap_live = ledger.snapshot_at(50);
        prop_assert_eq!(snap_live.total_entries, cap);
        prop_assert_eq!(
            snap_live.in_flight + snap_live.completed + snap_live.tombstones,
            snap_live.total_entries
        );
        prop_assert_eq!(snap_live.remaining_capacity, 0);
        prop_assert_eq!(snap_live.utilization_bps, 10_000);
        prop_assert_eq!(snap_live.prunable_at, 0);

        // Before base_exp + grace, nothing may be pruned.
        prop_assert_eq!(ledger.prunable_count(base_exp + grace - 1), 0);
        prop_assert_eq!(ledger.prune(base_exp + grace - 1), 0);

        // At base_exp + grace, all entries become prunable and prune clears both maps.
        prop_assert_eq!(ledger.prunable_count(base_exp + grace), cap);
        prop_assert_eq!(ledger.prune(base_exp + grace), cap);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }
}
