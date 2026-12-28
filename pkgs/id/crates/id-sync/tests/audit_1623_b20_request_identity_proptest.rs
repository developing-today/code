//! Property-based tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers canonical query-binding digest invariants, request-identity
//! derivation and tamper detection, dedup-ledger classification/lifecycle
//! state transitions, path-based cycle detection, capacity/pruning
//! conservation, and `u64::MAX` grace-window overflow safety.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..64)
}

fn arb_valid_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        arb_scope(),
        0u64..1_000_000_000u64,
        1u64..100_000u64,
        1u32..64u32,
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

fn arb_identity() -> impl Strategy<Value = RequestIdentity> {
    (arb_bytes32(), arb_bytes32(), arb_valid_binding())
        .prop_map(|(origin, nonce, binding)| RequestIdentity::new(origin, nonce, binding))
}

proptest! {
    #[test]
    fn query_binding_canonical_bytes_and_digest_are_deterministic(binding in arb_valid_binding()) {
        let bytes_a = binding.canonical_bytes();
        let bytes_b = binding.canonical_bytes();
        prop_assert_eq!(bytes_a, bytes_b);
        prop_assert_eq!(binding.digest(), binding.digest());
    }

    #[test]
    fn query_binding_digest_changes_when_any_field_changes(
        binding in arb_valid_binding(),
        flip_byte in any::<u8>(),
        extra_scope_byte in any::<u8>(),
    ) {
        let base_digest = binding.digest();

        let mut mod_qd = binding.clone();
        mod_qd.query_digest[0] ^= flip_byte | 1;
        prop_assert_ne!(base_digest, mod_qd.digest());

        let mut mod_scope = binding.clone();
        mod_scope.scope.push(extra_scope_byte);
        prop_assert_ne!(base_digest, mod_scope.digest());

        let mut mod_issued = binding.clone();
        mod_issued.issued_at = mod_issued.issued_at.wrapping_add(1);
        prop_assert_ne!(base_digest, mod_issued.digest());

        let mut mod_expires = binding.clone();
        mod_expires.expires_at = mod_expires.expires_at.wrapping_add(1);
        prop_assert_ne!(base_digest, mod_expires.digest());

        let mut mod_hops = binding;
        mod_hops.initial_max_hops = mod_hops.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(base_digest, mod_hops.digest());
    }

    #[test]
    fn request_identity_derivation_is_deterministic_and_tamper_evident(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_valid_binding(),
    ) {
        let id_a = RequestId::derive(&origin, &nonce, &binding);
        let id_b = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id_a, id_b);

        let mut ident = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(ident.binding_is_valid());
        prop_assert_eq!(ident.id, id_a);

        // Tampering with id invalidates binding_is_valid.
        ident.id.0[0] ^= 0xFF;
        prop_assert!(!ident.binding_is_valid());
    }

    #[test]
    fn dedup_ledger_new_in_flight_complete_and_outcome_conflict(
        ident in arb_identity(),
        outcome_a in arb_bytes32(),
        outcome_b in arb_bytes32(),
        grace in 0u64..3600u64,
    ) {
        let mut ledger = DedupLedger::new(16, grace);
        let now = ident.binding.issued_at;

        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.capacity(), 16);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        // First observation registers the request as New.
        prop_assert_eq!(ledger.observe(&ident, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);

        // Second observation while in-flight yields DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateInFlight);

        // Completing caches the outcome and transitions to DuplicateCompleted.
        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&ident, now), Classification::DuplicateCompleted);

        // Re-completing with the exact same outcome is idempotent.
        prop_assert_eq!(ledger.complete(&ident, outcome_a), Ok(()));

        // Re-completing with a different outcome fails with OutcomeConflict.
        if outcome_a != outcome_b {
            prop_assert_eq!(
                ledger.complete(&ident, outcome_b),
                Err(DedupError::OutcomeConflict)
            );
            prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome_a));
        }
    }

    #[test]
    fn dedup_ledger_detects_replay_on_same_origin_and_nonce_with_new_binding(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding_a in arb_valid_binding(),
        extra_scope_byte in any::<u8>(),
    ) {
        let mut binding_b = binding_a.clone();
        binding_b.scope.push(extra_scope_byte);

        let ident_a = RequestIdentity::new(origin, nonce, binding_a);
        let ident_b = RequestIdentity::new(origin, nonce, binding_b);
        prop_assert_ne!(ident_a.id, ident_b.id);

        let now = ident_a.binding.issued_at;
        let mut ledger = DedupLedger::new(8, 60);
        prop_assert_eq!(ledger.observe(&ident_a, now), Classification::New);
        prop_assert_eq!(ledger.observe(&ident_b, now), Classification::Replay);
    }

    #[test]
    fn dedup_ledger_rejects_expired_and_tampered_identities(
        ident in arb_identity(),
        extra_time in 0u64..10_000u64,
        outcome in arb_bytes32(),
    ) {
        let mut ledger = DedupLedger::new(8, 60);
        let at_or_after_expiry = ident.binding.expires_at.saturating_add(extra_time);
        prop_assert_eq!(
            ledger.observe(&ident, at_or_after_expiry),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());

        // Completing an unknown request returns UnknownRequest.
        prop_assert_eq!(
            ledger.complete(&ident, outcome),
            Err(DedupError::UnknownRequest)
        );

        // Tampered identity returns InvalidIdentity on complete.
        let mut tampered = ident;
        tampered.id.0[0] ^= 0x01;
        prop_assert_eq!(
            ledger.complete(&tampered, outcome),
            Err(DedupError::InvalidIdentity)
        );
    }

    #[test]
    fn dedup_ledger_observe_with_path_detects_cycle_for_local_peer(
        ident in arb_identity(),
        local_peer in arb_bytes32(),
        other_peers in prop::collection::vec(arb_bytes32(), 0..8),
    ) {
        let mut ledger = DedupLedger::new(8, 60);
        let now = ident.binding.issued_at;

        // Path containing local_peer triggers Cycle without inserting into ledger.
        let mut cyclic_path: Vec<PeerKey> = other_peers.clone();
        cyclic_path.push(local_peer);
        prop_assert_eq!(
            ledger.observe_with_path(&ident, &cyclic_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Path without local_peer succeeds with New.
        let acyclic_path: Vec<PeerKey> = other_peers
            .into_iter()
            .filter(|peer| peer != &local_peer)
            .collect();
        prop_assert_eq!(
            ledger.observe_with_path(&ident, &acyclic_path, &local_peer, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn dedup_ledger_capacity_snapshot_and_pruning_conservation(
        entries in prop::collection::vec((arb_identity(), any::<bool>(), arb_bytes32()), 1..12),
        cap in 1usize..6usize,
        grace in 0u64..1000u64,
        query_now in 0u64..2_000_000_000u64,
    ) {
        let mut ledger = DedupLedger::new(cap, grace);
        for (ident, should_complete, outcome) in &entries {
            let now = ident.binding.issued_at;
            let class = ledger.observe(ident, now);
            if class == Classification::New && *should_complete {
                let _ = ledger.complete(ident, *outcome);
            }
            prop_assert!(ledger.len() <= cap);
        }

        let snap = ledger.snapshot_at(query_now);
        prop_assert_eq!(snap.capacity, cap);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.remaining_capacity, cap.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(query_now));

        let before = ledger.len();
        let expected_prunable = ledger.prunable_count(query_now);
        let pruned = ledger.prune(query_now);
        prop_assert_eq!(pruned, expected_prunable);
        prop_assert_eq!(ledger.len(), before.saturating_sub(pruned));
        prop_assert_eq!(ledger.prunable_count(query_now), 0);
    }

    #[test]
    fn dedup_ledger_handles_u64_max_grace_and_timestamps_without_overflow(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        query_digest in arb_bytes32(),
        scope in arb_scope(),
    ) {
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at: u64::MAX - 10,
            expires_at: u64::MAX - 1,
            initial_max_hops: 4,
        };
        let ident = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(4, u64::MAX);

        prop_assert_eq!(ledger.observe(&ident, u64::MAX - 5), Classification::New);
        let snap = ledger.snapshot_at(u64::MAX);
        prop_assert_eq!(snap.total_entries, 1);
        let _ = ledger.prune(u64::MAX);
    }
}

#[test]
fn dedup_ledger_zero_capacity_reports_ledger_full() {
    let origin: OriginKey = [1u8; 32];
    let nonce: OriginNonce = [2u8; 32];
    let outcome: OutcomeId = [3u8; 32];
    let binding = QueryBinding {
        query_digest: [4u8; 32],
        scope: b"scope".to_vec(),
        issued_at: 100,
        expires_at: 200,
        initial_max_hops: 3,
    };
    let ident = RequestIdentity::new(origin, nonce, binding);
    let mut ledger = DedupLedger::new(0, 10);

    assert_eq!(ledger.observe(&ident, 150), Classification::LedgerFull);
    assert_eq!(
        ledger.complete(&ident, outcome),
        Err(DedupError::UnknownRequest)
    );
    let snap = ledger.snapshot_at(150);
    assert_eq!(snap.capacity, 0);
    assert_eq!(snap.total_entries, 0);
    assert_eq!(snap.remaining_capacity, 0);
    assert_eq!(snap.utilization_bps, 0);
}
