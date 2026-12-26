#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based integration tests for
//! [`id_sync::federation::slices::b20_request_identity`].
//!
//! Claim seed `41152033b8956aaf` (`id-sync-audit-184446-b20-request-identity-v1`),
//! finalized in Run 90 (`e6703acaf1d0a862`).
//! Refs #4406, Refs #20785, Refs #10184.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OutcomeId, PeerKey, QueryBinding, RequestId,
    RequestIdentity,
};
use proptest::prelude::*;

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn binding_strategy() -> impl Strategy<Value = QueryBinding> {
    (
        bytes32_strategy(),
        prop::collection::vec(any::<u8>(), 0..96),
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

fn identity_strategy() -> impl Strategy<Value = RequestIdentity> {
    (bytes32_strategy(), bytes32_strategy(), binding_strategy())
        .prop_map(|(origin, nonce, binding)| RequestIdentity::new(origin, nonce, binding))
}

proptest! {
    #[test]
    fn canonical_bytes_layout_and_derivation_are_deterministic(
        origin in bytes32_strategy(),
        nonce in bytes32_strategy(),
        binding in binding_strategy(),
    ) {
        let raw = binding.canonical_bytes();
        let expected_len = 32usize + 4 + binding.scope.len() + 8 + 8 + 4;
        prop_assert_eq!(raw.len(), expected_len);

        let scope_len_end = 36 + binding.scope.len();
        prop_assert_eq!(&raw[0..32], &binding.query_digest);
        prop_assert_eq!(&raw[32..36], &(binding.scope.len() as u32).to_be_bytes());
        prop_assert_eq!(&raw[36..scope_len_end], binding.scope.as_slice());
        prop_assert_eq!(&raw[scope_len_end..scope_len_end + 8], &binding.issued_at.to_be_bytes());
        prop_assert_eq!(
            &raw[scope_len_end + 8..scope_len_end + 16],
            &binding.expires_at.to_be_bytes(),
        );
        prop_assert_eq!(
            &raw[scope_len_end + 16..scope_len_end + 20],
            &binding.initial_max_hops.to_be_bytes(),
        );

        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);
        prop_assert_eq!(binding.digest(), binding.digest());

        let ident = RequestIdentity::new(origin, nonce, binding);
        prop_assert_eq!(ident.id, id1);
        prop_assert!(ident.binding_is_valid());
    }

    #[test]
    fn any_single_field_tamper_triggers_binding_conflict_without_mutating_ledger(
        ident in identity_strategy(),
        tamper_selector in 0u8..8u8,
        now in any::<u64>(),
        outcome in bytes32_strategy(),
    ) {
        let mut tampered = ident.clone();
        match tamper_selector {
            0 => tampered.origin[0] ^= 0x01,
            1 => tampered.nonce[0] ^= 0x01,
            2 => tampered.binding.query_digest[0] ^= 0x01,
            3 => tampered.binding.scope.push(0xAA),
            4 => tampered.binding.issued_at = tampered.binding.issued_at.wrapping_add(1),
            5 => tampered.binding.expires_at = tampered.binding.expires_at.wrapping_add(1),
            6 => tampered.binding.initial_max_hops = tampered.binding.initial_max_hops.wrapping_add(1),
            _ => tampered.id.0[0] ^= 0x01,
        }

        prop_assert!(!tampered.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&tampered, now), Classification::BindingConflict);
        prop_assert_eq!(
            ledger.observe_with_path(&tampered, &[[7u8; 32]], &[7u8; 32], now),
            Classification::BindingConflict,
        );
        prop_assert_eq!(ledger.complete(&tampered, outcome), Err(DedupError::InvalidIdentity));
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn lifecycle_duplicate_completion_expiry_and_pruning_invariants(
        origin in bytes32_strategy(),
        nonce in bytes32_strategy(),
        query_digest in bytes32_strategy(),
        scope in prop::collection::vec(any::<u8>(), 0..32),
        issued_at in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
        grace in 0u64..10_000u64,
        outcome1 in bytes32_strategy(),
        outcome2 in bytes32_strategy(),
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: 4,
        };
        let ident = RequestIdentity::new(origin, nonce, binding);
        let mut ledger = DedupLedger::new(4, grace);

        prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);

        prop_assert_eq!(ledger.complete(&ident, outcome1), Ok(()));
        prop_assert_eq!(ledger.complete(&ident, outcome1), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome1));
        prop_assert_eq!(ledger.observe(&ident, issued_at), Classification::DuplicateCompleted);

        if outcome2 != outcome1 {
            prop_assert_eq!(ledger.complete(&ident, outcome2), Err(DedupError::OutcomeConflict));
            prop_assert_eq!(ledger.cached_outcome(&ident.id), Some(outcome1));
        }

        prop_assert_eq!(ledger.observe(&ident, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&ident.id), None);
        prop_assert_eq!(ledger.complete(&ident, outcome1), Err(DedupError::OutcomeConflict));

        let snap_expired = ledger.snapshot_at(expires_at);
        prop_assert_eq!(snap_expired.total_entries, 1);
        prop_assert_eq!(snap_expired.tombstones, 1);
        prop_assert_eq!(snap_expired.in_flight, 0);
        prop_assert_eq!(snap_expired.completed, 0);

        if grace > 0 {
            let before_prune = expires_at.saturating_add(grace - 1);
            prop_assert_eq!(ledger.prunable_count(before_prune), 0);
            prop_assert_eq!(ledger.prune(before_prune), 0);
            prop_assert_eq!(ledger.len(), 1);
        }
        let at_prune = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(at_prune), 1);
        prop_assert_eq!(ledger.prune(at_prune), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn replay_detection_and_cycle_short_circuit_hold(
        origin in bytes32_strategy(),
        nonce in bytes32_strategy(),
        digest_a in bytes32_strategy(),
        digest_b in bytes32_strategy(),
        local_peer in bytes32_strategy(),
        other_peers in prop::collection::vec(bytes32_strategy(), 0..6),
        now in 0u64..1_000_000u64,
        ttl in 1u64..10_000u64,
    ) {
        prop_assume!(digest_a != digest_b);
        let expires_at = now.saturating_add(ttl);
        let id_a = RequestIdentity::new(
            origin,
            nonce,
            QueryBinding {
                query_digest: digest_a,
                scope: b"scope:a".to_vec(),
                issued_at: now,
                expires_at,
                initial_max_hops: 3,
            },
        );
        let id_b = RequestIdentity::new(
            origin,
            nonce,
            QueryBinding {
                query_digest: digest_b,
                scope: b"scope:b".to_vec(),
                issued_at: now,
                expires_at,
                initial_max_hops: 3,
            },
        );

        let mut path_with_local: Vec<PeerKey> = other_peers.clone();
        path_with_local.push(local_peer);
        let mut ledger = DedupLedger::new(4, 10);
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &path_with_local, &local_peer, now),
            Classification::Cycle,
        );
        prop_assert!(ledger.is_empty());

        let clean_path: Vec<PeerKey> = other_peers
            .into_iter()
            .filter(|p| p != &local_peer)
            .collect();
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &clean_path, &local_peer, now),
            Classification::New,
        );
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn capacity_bounds_and_snapshot_accounting_hold_across_mixed_sequences(
        capacity in 0usize..8usize,
        grace in 0u64..50u64,
        steps in prop::collection::vec((0u8..12u8, 0u64..100u64, 0u64..120u64, any::<bool>()), 0..40),
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let mut clock = 0u64;

        for (nonce_tag, ttl, dt, should_complete) in steps {
            clock = clock.saturating_add(dt % 15);
            let expires_at = clock.saturating_add(ttl);
            let ident = RequestIdentity::new(
                [1u8; 32],
                [nonce_tag; 32],
                QueryBinding {
                    query_digest: [nonce_tag; 32],
                    scope: vec![nonce_tag],
                    issued_at: clock,
                    expires_at,
                    initial_max_hops: 2,
                },
            );

            let verdict = ledger.observe(&ident, clock);
            if capacity == 0 && clock < expires_at {
                prop_assert_eq!(verdict, Classification::LedgerFull);
            }
            if should_complete && verdict == Classification::New {
                let outcome: OutcomeId = [nonce_tag.wrapping_add(1); 32];
                prop_assert_eq!(ledger.complete(&ident, outcome), Ok(()));
            }

            let snap = ledger.snapshot_at(clock);
            prop_assert!(ledger.len() <= capacity);
            prop_assert_eq!(snap.capacity, capacity);
            prop_assert_eq!(snap.total_entries, ledger.len());
            prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
            prop_assert_eq!(snap.total_entries, snap.nonce_entries);
            prop_assert_eq!(
                snap.in_flight + snap.completed + snap.tombstones,
                snap.total_entries,
            );
            prop_assert_eq!(snap.remaining_capacity, capacity.saturating_sub(snap.total_entries));
            prop_assert_eq!(snap.prunable_at, ledger.prunable_count(clock));
            prop_assert!(snap.utilization_bps <= 10_000);
            if capacity == 0 {
                prop_assert_eq!(snap.utilization_bps, 0);
            }
        }
    }
}
