//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! (request identity derivation, binding conflicts, duplicate/replay/cycle
//! classification, tombstones, finite capacity, and observability snapshots;
//! Refs #10184, #9106, #4406).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding(issued_at: u64, expires_at: u64) -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..=48),
        any::<u32>(),
    )
        .prop_map(
            move |(query_digest, scope, initial_max_hops)| QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at,
                initial_max_hops,
            },
        )
}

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

    /// `RequestIdentity::new` produces a valid canonical binding whose
    /// `canonical_bytes` length is `56 + scope.len()`; mutating any field
    /// invalidates the binding and causes `observe` to return `BindingConflict`
    /// and `complete` to return `InvalidIdentity`.
    #[test]
    fn prop_request_id_is_deterministic_and_sensitive_to_every_field(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 0..=32),
        issued_at in 0_u64..1_000_000_u64,
        ttl in 1_u64..1_000_000_u64,
        initial_max_hops in any::<u32>(),
        outcome in any::<[u8; 32]>(),
    ) {
        let expires_at = issued_at + ttl;
        let binding = make_binding(query_digest, scope.clone(), issued_at, expires_at, initial_max_hops);
        prop_assert_eq!(binding.canonical_bytes().len(), 56 + scope.len());

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        let mut ledger = DedupLedger::new(8, 10);

        // Mutate scope.
        let mut altered_scope = identity.clone();
        altered_scope.binding.scope.push(0xAA);
        prop_assert!(!altered_scope.binding_is_valid());
        prop_assert_eq!(ledger.observe(&altered_scope, issued_at), Classification::BindingConflict);
        prop_assert_eq!(ledger.complete(&altered_scope, outcome), Err(DedupError::InvalidIdentity));

        // Mutate expires_at.
        let mut altered_exp = identity.clone();
        altered_exp.binding.expires_at = expires_at.wrapping_add(1);
        prop_assert!(!altered_exp.binding_is_valid());
        prop_assert_eq!(ledger.observe(&altered_exp, issued_at), Classification::BindingConflict);

        // Mutate initial_max_hops.
        let mut altered_hops = identity.clone();
        altered_hops.binding.initial_max_hops = initial_max_hops.wrapping_add(1);
        prop_assert!(!altered_hops.binding_is_valid());
        prop_assert_eq!(ledger.observe(&altered_hops, issued_at), Classification::BindingConflict);

        // Mutate claimed RequestId.
        let mut altered_id = identity;
        altered_id.id.0[0] ^= 0xFF;
        prop_assert!(!altered_id.binding_is_valid());
        prop_assert_eq!(ledger.observe(&altered_id, issued_at), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
    }

    /// Lifecycle invariants: `New` -> `DuplicateInFlight` -> `complete` ->
    /// idempotent re-complete -> `OutcomeConflict` on distinct outcome ->
    /// `DuplicateCompleted` with cached deterministic outcome.
    #[test]
    fn prop_observe_complete_duplicate_and_outcome_conflict_lifecycle(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(100, 500),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
        now in 100_u64..500_u64,
    ) {
        prop_assume!(outcome_a != outcome_b);
        let identity = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(8, 30);

        prop_assert_eq!(ledger.complete(&identity, outcome_a), Err(DedupError::UnknownRequest));
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&identity, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&identity, now), Classification::DuplicateCompleted);
    }

    /// Presenting the same `(origin, nonce)` with a different query binding
    /// classifies as `Replay` without growing the ledger or nonce registry.
    #[test]
    fn prop_reused_origin_nonce_with_distinct_binding_is_replay(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding_a in arb_binding(10, 200),
        binding_b in arb_binding(10, 200),
        now in 10_u64..200_u64,
    ) {
        prop_assume!(binding_a != binding_b);
        let id_a = RequestIdentity::new(origin, nonce, binding_a);
        let id_b = RequestIdentity::new(origin, nonce, binding_b);
        prop_assume!(id_a.id != id_b.id);

        let mut ledger = DedupLedger::new(8, 20);
        prop_assert_eq!(ledger.observe(&id_a, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
    }

    /// `observe_with_path` checks binding validity first, then expiry, then
    /// cycle membership without registering work when a cycle is detected.
    #[test]
    fn prop_observe_with_path_cycle_precedence_and_non_registration(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(50, 250),
        prefix in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        suffix in prop::collection::vec(any::<[u8; 32]>(), 0..=4),
        local_peer in any::<[u8; 32]>(),
        now in 50_u64..250_u64,
    ) {
        let identity = RequestIdentity::new(origin, nonce, binding);
        let mut path_with_local = prefix.clone();
        path_with_local.push(local_peer);
        path_with_local.extend_from_slice(&suffix);

        let mut ledger = DedupLedger::new(8, 20);

        // Invalid binding takes precedence over cycle.
        let mut bad_id = identity.clone();
        bad_id.id.0[0] ^= 0x01;
        prop_assert_eq!(
            ledger.observe_with_path(&bad_id, &path_with_local, &local_peer, now),
            Classification::BindingConflict
        );

        // Expired takes precedence over cycle.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path_with_local, &local_peer, 250),
            Classification::Expired
        );

        // Valid unexpired path containing local_peer -> Cycle, no registration.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path_with_local, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Path without local_peer registers normally.
        let filtered_path: Vec<[u8; 32]> = prefix
            .into_iter()
            .filter(|peer| *peer != local_peer)
            .collect();
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &filtered_path, &local_peer, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    /// Expiry transitions entries to tombstones that clear cached outcomes,
    /// block completion, resist pruning before `expires_at + grace`, and prune
    /// cleanly with their nonce entries once `now >= expires_at + grace`.
    #[test]
    fn prop_expiry_tombstone_retention_and_grace_window_pruning(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        issued_at in 0_u64..100_000_u64,
        ttl in 1_u64..100_000_u64,
        grace in 1_u64..100_000_u64,
        outcome in any::<[u8; 32]>(),
    ) {
        let expires_at = issued_at + ttl;
        let binding = make_binding([7_u8; 32], b"scope:grace".to_vec(), issued_at, expires_at, 4);
        let identity = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(4, grace);

        prop_assert_eq!(ledger.observe(&identity, issued_at), Classification::New);
        prop_assert_eq!(ledger.complete(&identity, outcome), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));

        // At exact expiry: transitions to Tombstone and returns Expired.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(ledger.complete(&identity, outcome), Err(DedupError::OutcomeConflict));

        // Before expires_at + grace: not prunable.
        let before_prune = expires_at + grace - 1;
        prop_assert_eq!(ledger.prunable_count(before_prune), 0);
        prop_assert_eq!(ledger.prune(before_prune), 0);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);

        // At expires_at + grace: prunes both entry and nonce mapping.
        let at_prune = expires_at + grace;
        prop_assert_eq!(ledger.prunable_count(at_prune), 1);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    /// Finite capacity refuses new entries with `LedgerFull` while live, and
    /// automatically prunes expired+grace entries on `observe` to admit fresh
    /// requests without exceeding capacity.
    #[test]
    fn prop_capacity_enforcement_and_automatic_prune_on_full_ledger(
        cap in 1_usize..=6_usize,
        grace in 1_u64..500_u64,
        origin in any::<[u8; 32]>(),
    ) {
        let mut ledger = DedupLedger::new(cap, grace);
        let expires_at = 1_000_u64;

        for idx in 0..cap {
            let nonce_byte = u8::try_from(idx).unwrap_or(u8::MAX);
            let binding = make_binding([nonce_byte; 32], b"cap".to_vec(), 100, expires_at, 2);
            let identity = RequestIdentity::new(origin, [nonce_byte; 32], binding);
            prop_assert_eq!(ledger.observe(&identity, 100), Classification::New);
        }
        prop_assert_eq!(ledger.len(), cap);

        // Next distinct unexpired identity is refused with LedgerFull.
        let overflow_binding = make_binding([0xEE; 32], b"cap".to_vec(), 100, expires_at + grace + 500, 2);
        let overflow_id = RequestIdentity::new(origin, [0xEE; 32], overflow_binding);
        prop_assert_eq!(ledger.observe(&overflow_id, 100), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), cap);

        // Once past expires_at + grace, observe prunes old entries and admits overflow_id.
        let after_grace = expires_at + grace;
        prop_assert_eq!(ledger.observe(&overflow_id, after_grace), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
    }

    /// Zero-capacity ledger always returns `LedgerFull` for valid unexpired
    /// identities and keeps `utilization_bps == 0`.
    #[test]
    fn prop_zero_capacity_ledger_never_registers(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_binding(10, 100),
        grace in any::<u64>(),
    ) {
        let mut ledger = DedupLedger::new(0, grace);
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert_eq!(ledger.observe(&identity, 50), Classification::LedgerFull);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
        let snap = ledger.snapshot_at(50);
        prop_assert_eq!(snap.capacity, 0);
        prop_assert_eq!(snap.total_entries, 0);
        prop_assert_eq!(snap.utilization_bps, 0);
    }

    /// `snapshot_at` accounting invariants hold across arbitrary mixes of
    /// in-flight, completed, and tombstoned entries, and `utilization_bps`
    /// never exceeds `10_000`.
    #[test]
    fn prop_snapshot_accounting_invariants_across_mixed_states(
        cap in 3_usize..=10_usize,
        grace in 0_u64..1_000_u64,
        query_now in 0_u64..5_000_u64,
        origin in any::<[u8; 32]>(),
    ) {
        let mut ledger = DedupLedger::new(cap, grace);

        let id_inflight = RequestIdentity::new(
            origin,
            [1_u8; 32],
            make_binding([1_u8; 32], b"s".to_vec(), 10, 1_000, 1),
        );
        let id_completed = RequestIdentity::new(
            origin,
            [2_u8; 32],
            make_binding([2_u8; 32], b"s".to_vec(), 10, 2_000, 1),
        );
        let id_tombstone = RequestIdentity::new(
            origin,
            [3_u8; 32],
            make_binding([3_u8; 32], b"s".to_vec(), 10, 500, 1),
        );

        prop_assert_eq!(ledger.observe(&id_inflight, 20), Classification::New);
        prop_assert_eq!(ledger.observe(&id_completed, 20), Classification::New);
        prop_assert_eq!(ledger.observe(&id_tombstone, 20), Classification::New);
        prop_assert_eq!(ledger.complete(&id_completed, [9_u8; 32]), Ok(()));
        prop_assert_eq!(ledger.observe(&id_tombstone, 500), Classification::Expired);

        let snap = ledger.snapshot_at(query_now);
        prop_assert_eq!(snap.capacity, cap);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.in_flight, 1);
        prop_assert_eq!(snap.completed, 1);
        prop_assert_eq!(snap.tombstones, 1);
        prop_assert_eq!(snap.remaining_capacity, cap.saturating_sub(snap.total_entries));
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(query_now));
        prop_assert!(snap.utilization_bps <= 10_000);
    }
}
