//! Property-based tests for `id_sync::federation::slices::b20_request_identity`
//! (request identity derivation, duplicate/replay/cycle classification, finite
//! dedup ledger bounds, expiry tombstones, and observability snapshots).
//!
//! Producer batch: Run 152 (`id-sync-audit-123916-b20-request-identity-v1`,
//! seed `0259b10b3393b408`).
//! Refs #10184.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        prop::collection::vec(any::<u8>(), 0..=48),
        0u64..=10_000u64,
        1u64..=10_000u64,
        any::<u32>(),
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
    (arb_bytes32(), arb_bytes32(), arb_binding())
        .prop_map(|(origin, nonce, binding)| RequestIdentity::new(origin, nonce, binding))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn canonical_bytes_layout_and_tamper_detection(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        flip_byte_idx in 0usize..32usize,
        flip_bit in 0u8..8u8,
        now in 0u64..=20_000u64,
    ) {
        let raw = binding.canonical_bytes();
        prop_assert_eq!(raw.len(), 32 + 4 + binding.scope.len() + 8 + 8 + 4);
        prop_assert_eq!(&raw[0..32], &binding.query_digest[..]);
        let scope_len_u32 = u32::try_from(binding.scope.len()).unwrap();
        prop_assert_eq!(&raw[32..36], &scope_len_u32.to_be_bytes()[..]);
        let scope_end = 36 + binding.scope.len();
        prop_assert_eq!(&raw[36..scope_end], &binding.scope[..]);
        prop_assert_eq!(&raw[scope_end..scope_end + 8], &binding.issued_at.to_be_bytes()[..]);
        prop_assert_eq!(
            &raw[scope_end + 8..scope_end + 16],
            &binding.expires_at.to_be_bytes()[..],
        );
        prop_assert_eq!(
            &raw[scope_end + 16..scope_end + 20],
            &binding.initial_max_hops.to_be_bytes()[..],
        );

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, RequestId::derive(&origin, &nonce, &binding));

        // Flipping any bit in the claimed ID invalidates the identity.
        let mut tampered_id = identity.clone();
        tampered_id.id.0[flip_byte_idx] ^= 1u8 << flip_bit;
        prop_assert!(!tampered_id.binding_is_valid());

        // Altering a binding field while keeping the old ID is a binding conflict.
        let mut tampered_hops = identity.clone();
        tampered_hops.binding.initial_max_hops =
            tampered_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered_hops.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 10);
        prop_assert_eq!(ledger.observe(&tampered_id, now), Classification::BindingConflict);
        prop_assert_eq!(ledger.observe(&tampered_hops, now), Classification::BindingConflict);
        prop_assert_eq!(
            ledger.complete(&tampered_id, [7u8; 32]),
            Err(DedupError::InvalidIdentity),
        );
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn duplicate_lifecycle_outcome_immutability_and_tombstone_expiry(
        identity in arb_identity(),
        outcome1 in arb_bytes32(),
        outcome2 in arb_bytes32(),
        grace in 1u64..=1_000u64,
    ) {
        let now_live = identity.binding.issued_at;
        let now_expired = identity.binding.expires_at;

        let mut ledger = DedupLedger::new(8, grace);
        prop_assert_eq!(ledger.complete(&identity, outcome1), Err(DedupError::UnknownRequest));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        prop_assert_eq!(ledger.observe(&identity, now_live), Classification::New);
        prop_assert_eq!(ledger.observe(&identity, now_live), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        prop_assert_eq!(ledger.complete(&identity, outcome1), Ok(()));
        // Idempotent re-completion with identical outcome succeeds.
        prop_assert_eq!(ledger.complete(&identity, outcome1), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome1));
        prop_assert_eq!(ledger.observe(&identity, now_live), Classification::DuplicateCompleted);

        if outcome1 != outcome2 {
            prop_assert_eq!(
                ledger.complete(&identity, outcome2),
                Err(DedupError::OutcomeConflict),
            );
            prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome1));
        }

        // At expiry, observing transitions to tombstone and clears cached outcome.
        prop_assert_eq!(ledger.observe(&identity, now_expired), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);
        prop_assert_eq!(
            ledger.complete(&identity, outcome1),
            Err(DedupError::OutcomeConflict),
        );
        // Re-observing even at an earlier clock value stays tombstoned (Expired).
        prop_assert_eq!(ledger.observe(&identity, now_live), Classification::Expired);
    }

    #[test]
    fn replay_detection_is_scoped_to_origin_and_nonce(
        origin1 in arb_bytes32(),
        origin2 in arb_bytes32(),
        nonce in arb_bytes32(),
        binding1 in arb_binding(),
        extra_scope_byte in any::<u8>(),
    ) {
        let mut binding2 = binding1.clone();
        binding2.scope.push(extra_scope_byte);

        let id1 = RequestIdentity::new(origin1, nonce, binding1.clone());
        let id2 = RequestIdentity::new(origin1, nonce, binding2.clone());
        prop_assert_ne!(id1.id, id2.id);

        let now = binding1.issued_at;
        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(ledger.observe(&id1, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);

        // Same (origin1, nonce) with different binding is Replay without mutating ledger.
        prop_assert_eq!(ledger.observe(&id2, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);

        // Distinct origin with the same nonce is independent (not a replay).
        if origin1 != origin2 {
            let id_other_origin = RequestIdentity::new(origin2, nonce, binding2);
            prop_assert_eq!(ledger.observe(&id_other_origin, now), Classification::New);
            prop_assert_eq!(ledger.len(), 2);
            prop_assert_eq!(ledger.nonce_len(), 2);
        }
    }

    #[test]
    fn observe_with_path_detects_cycles_without_registering_and_respects_expiry(
        identity in arb_identity(),
        mut path in prop::collection::vec(arb_bytes32(), 0..=8),
        local_peer in arb_bytes32(),
        insert_pos_raw in any::<usize>(),
    ) {
        let now_live = identity.binding.issued_at;
        let now_expired = identity.binding.expires_at;

        // First ensure local_peer is in path.
        let pos = insert_pos_raw % (path.len() + 1);
        path.insert(pos, local_peer);

        let mut ledger = DedupLedger::new(8, 30);
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path, &local_peer, now_live),
            Classification::Cycle,
        );
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        // Expired takes precedence over cycle in observe_with_path.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &path, &local_peer, now_expired),
            Classification::Expired,
        );
        prop_assert!(ledger.is_empty());

        // Removing local_peer allows normal registration.
        let clean_path: Vec<PeerKey> = path.into_iter().filter(|p| *p != local_peer).collect();
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &clean_path, &local_peer, now_live),
            Classification::New,
        );
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn capacity_bounds_live_non_eviction_and_saturating_grace_pruning(
        capacity in 0usize..=6usize,
        grace in prop_oneof![0u64..=500u64, Just(u64::MAX)],
        count in 1usize..=10usize,
        base_expires in prop_oneof![10u64..=1_000u64, Just(u64::MAX)],
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let origin: OriginKey = [0xAA; 32];
        let now = 5u64;

        let mut accepted = 0usize;
        for i in 0..count {
            let mut nonce: OriginNonce = [0u8; 32];
            nonce[0] = u8::try_from(i).unwrap();
            let id = RequestIdentity::new(
                origin,
                nonce,
                QueryBinding {
                    query_digest: [0xBB; 32],
                    scope: vec![u8::try_from(i).unwrap()],
                    issued_at: 1,
                    expires_at: base_expires,
                    initial_max_hops: 4,
                },
            );
            let cls = ledger.observe(&id, now);
            if accepted < capacity {
                prop_assert_eq!(cls, Classification::New);
                accepted += 1;
            } else {
                prop_assert_eq!(cls, Classification::LedgerFull);
            }
        }
        prop_assert_eq!(ledger.len(), accepted);
        prop_assert!(ledger.len() <= capacity);

        // Before expires_at.saturating_add(grace), pruning removes nothing.
        let prune_at = base_expires.saturating_add(grace);
        if prune_at > 0 {
            prop_assert_eq!(ledger.prunable_count(prune_at - 1), 0);
            prop_assert_eq!(ledger.prune(prune_at - 1), 0);
            prop_assert_eq!(ledger.len(), accepted);
        }

        // At prune_at, all entries become prunable and are removed with their nonces.
        prop_assert_eq!(ledger.prunable_count(prune_at), accepted);
        prop_assert_eq!(ledger.prune(prune_at), accepted);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
    }

    #[test]
    fn snapshot_invariants_hold_across_mixed_state_transitions(
        capacity in 0usize..=8usize,
        grace in 0u64..=50u64,
        ops in prop::collection::vec((0u8..5u8, 0u8..8u8, 0u64..=120u64), 1..=32),
    ) {
        let mut ledger = DedupLedger::new(capacity, grace);
        let origin: OriginKey = [0x11; 32];
        let outcome: OutcomeId = [0x22; 32];
        let local_peer: PeerKey = [0x33; 32];

        let ids: Vec<RequestIdentity> = (0u8..8u8)
            .map(|i| {
                let mut nonce = [0u8; 32];
                nonce[0] = i;
                RequestIdentity::new(
                    origin,
                    nonce,
                    QueryBinding {
                        query_digest: [i; 32],
                        scope: vec![i],
                        issued_at: 10,
                        expires_at: 30 + u64::from(i) * 10,
                        initial_max_hops: 3,
                    },
                )
            })
            .collect();

        for (op_kind, idx_raw, now) in ops {
            let id = &ids[usize::from(idx_raw)];
            match op_kind {
                0 => {
                    let _ = ledger.observe(id, now);
                }
                1 => {
                    let _ = ledger.complete(id, outcome);
                }
                2 => {
                    let _ = ledger.prune(now);
                }
                3 => {
                    let _ = ledger.observe_with_path(id, &[local_peer], &local_peer, now);
                }
                _ => {
                    let _ = ledger.observe_with_path(id, &[], &local_peer, now);
                }
            }

            let snap = ledger.snapshot_at(now);
            prop_assert_eq!(snap.capacity, ledger.capacity());
            prop_assert_eq!(snap.total_entries, ledger.len());
            prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
            prop_assert_eq!(
                snap.in_flight + snap.completed + snap.tombstones,
                snap.total_entries,
            );
            prop_assert_eq!(snap.prunable_at, ledger.prunable_count(now));
            prop_assert_eq!(
                snap.remaining_capacity,
                snap.capacity.saturating_sub(snap.total_entries),
            );
            prop_assert!(snap.utilization_bps <= 10_000);
            if snap.capacity == 0 {
                prop_assert_eq!(snap.utilization_bps, 0);
            }
        }
    }
}
