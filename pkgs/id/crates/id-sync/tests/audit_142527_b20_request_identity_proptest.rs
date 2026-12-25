//! Property-based tests for `federation::slices::b20_request_identity` (#10184).
//!
//! Covers canonical query-binding derivation and tamper sensitivity,
//! in-flight/completed duplicate classification, replay and cycle detection,
//! capacity/expiry/tombstone/prune boundaries, and observability snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_scope() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=48)
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        arb_scope(),
        0u64..10_000,
        10_001u64..20_000,
        1u32..=8,
    )
        .prop_map(|(query_digest, scope, issued_at, expires_at, initial_max_hops)| {
            QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at,
                initial_max_hops,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn request_id_and_binding_are_deterministic_and_tamper_sensitive(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
    ) {
        let expected_len = 32 + 4 + binding.scope.len() + 8 + 8 + 4;
        prop_assert_eq!(binding.canonical_bytes().len(), expected_len);

        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(&id1, &id2);
        prop_assert!(id1.binding_is_valid());
        prop_assert_eq!(id1.id, RequestId::derive(&origin, &nonce, &binding));

        let mut tampered_scope = id1.clone();
        tampered_scope.binding.scope.push(0x42);
        prop_assert!(!tampered_scope.binding_is_valid());

        let mut tampered_hops = id1.clone();
        tampered_hops.binding.initial_max_hops = tampered_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered_hops.binding_is_valid());

        let mut tampered_nonce = id1.clone();
        tampered_nonce.nonce[0] ^= 0x01;
        prop_assert!(!tampered_nonce.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(
            ledger.observe(&tampered_scope, 500),
            Classification::BindingConflict
        );
        prop_assert_eq!(
            ledger.complete(&tampered_hops, [9u8; 32]),
            Err(DedupError::InvalidIdentity)
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_lifecycle_duplicates_and_outcome_idempotency(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        outcome_a in arb_bytes32(),
        outcome_b in arb_bytes32(),
    ) {
        prop_assume!(outcome_a != outcome_b);
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let now = binding.issued_at;
        let mut ledger = DedupLedger::new(4, 60);

        prop_assert_eq!(
            ledger.complete(&identity, outcome_a),
            Err(DedupError::UnknownRequest)
        );
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateInFlight
        );
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&identity, outcome_a), Ok(()));
        prop_assert_eq!(
            ledger.complete(&identity, outcome_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome_a));
        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateCompleted
        );
    }

    #[test]
    fn dedup_ledger_detects_replay_when_nonce_reused_with_different_binding(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding_a in arb_binding(),
        binding_b in arb_binding(),
    ) {
        prop_assume!(binding_a != binding_b);
        let id_a = RequestIdentity::new(origin, nonce, binding_a.clone());
        let id_b = RequestIdentity::new(origin, nonce, binding_b.clone());
        prop_assume!(id_a.id != id_b.id);

        let now = binding_a.issued_at.min(binding_b.issued_at);
        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&id_a, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
    }

    #[test]
    fn observe_with_path_classifies_cycles_without_registering_work(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        local_peer in arb_bytes32(),
        prefix in prop::collection::vec(arb_bytes32(), 0..=3),
        suffix in prop::collection::vec(arb_bytes32(), 0..=3),
    ) {
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let mut path = prefix;
        path.push(local_peer);
        path.extend(suffix);

        let mut ledger = DedupLedger::new(4, 30);
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path, &local_peer, binding.issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path, &local_peer, binding.expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn capacity_expiry_tombstone_and_prune_respect_grace_window(
        origin in arb_bytes32(),
        capacity in 1usize..=6,
        grace in prop_oneof![0u64..=100, Just(u64::MAX)],
        expires_at in 500u64..=1_000,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let mut ids = Vec::with_capacity(capacity + 1);
        for i in 0..=capacity {
            let mut nonce = [0u8; 32];
            nonce[0] = i as u8;
            let binding = QueryBinding {
                query_digest: [i as u8; 32],
                scope: b"scope:cap".to_vec(),
                issued_at: 100,
                expires_at,
                initial_max_hops: 3,
            };
            ids.push(RequestIdentity::new(origin, nonce, binding));
        }

        for id in &ids[..capacity] {
            prop_assert_eq!(ledger.observe(id, 200), Classification::New);
        }
        prop_assert_eq!(ledger.observe(&ids[capacity], 200), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), capacity);

        // Transition first entry to Tombstone at expiry; completing it must fail.
        prop_assert_eq!(ledger.observe(&ids[0], expires_at), Classification::Expired);
        prop_assert_eq!(
            ledger.complete(&ids[0], [7u8; 32]),
            Err(DedupError::OutcomeConflict)
        );

        let prune_at = expires_at.saturating_add(grace);
        if grace > 0 && prune_at > expires_at {
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(ledger.len(), capacity);
        }
        let removed = ledger.prune(prune_at);
        prop_assert_eq!(removed, capacity);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn snapshot_invariants_hold_for_arbitrary_capacities_and_states(
        origin in arb_bytes32(),
        capacity in 0usize..=8,
        grace in 0u64..=50,
        count in 0usize..=10,
        now in 0u64..=1_200,
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        for i in 0..count {
            let mut nonce = [0u8; 32];
            nonce[0] = i as u8;
            let binding = QueryBinding {
                query_digest: [i as u8; 32],
                scope: b"scope:snap".to_vec(),
                issued_at: 10,
                expires_at: 200 + (i as u64) * 100,
                initial_max_hops: 2,
            };
            let id = RequestIdentity::new(origin, nonce, binding);
            let verdict = ledger.observe(&id, 50);
            if verdict == Classification::New {
                if i % 3 == 0 {
                    let _ = ledger.complete(&id, [i as u8; 32]);
                } else if i % 3 == 1 {
                    let _ = ledger.observe(&id, 200 + (i as u64) * 100);
                }
            }
        }

        let snap = ledger.snapshot_at(now);
        prop_assert_eq!(snap.capacity, capacity);
        prop_assert_eq!(snap.total_entries, ledger.len());
        prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
        prop_assert_eq!(snap.in_flight + snap.completed + snap.tombstones, snap.total_entries);
        prop_assert_eq!(snap.prunable_at, ledger.prunable_count(now));
        prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
        prop_assert!(snap.utilization_bps <= 10_000);
        if capacity == 0 {
            prop_assert_eq!(snap.utilization_bps, 0);
            prop_assert_eq!(snap.total_entries, 0);
        }
    }
}
