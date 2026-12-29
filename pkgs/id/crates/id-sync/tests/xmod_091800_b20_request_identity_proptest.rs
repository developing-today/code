//! Property-based audit tests for `id_sync::federation::slices::b20_request_identity`
//! (slice B20, #10184, program #9106 part B).
//!
//! Verifies canonical binding encoding and domain-separated `RequestId`
//! derivation, stateless tamper detection across every binding field, full
//! `DedupLedger` classification verdict precedence (binding conflict, expiry,
//! in-flight/completed duplicates, replay, cycle, ledger capacity), deterministic
//! completion idempotence and `OutcomeConflict` immutability, tombstone
//! irreversibility across clock skew, `u64::MAX` grace saturation on pruning,
//! and `DedupLedgerSnapshot` accounting invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..=64),
        0_u64..=1_000_000_u64,
        1_u64..=100_000_u64,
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
    (any::<OriginKey>(), any::<OriginNonce>(), arb_binding())
        .prop_map(|(origin, nonce, binding)| RequestIdentity::new(origin, nonce, binding))
}

fn assert_snapshot_accounting(ledger: &DedupLedger, now: u64) -> Result<(), TestCaseError> {
    let snap = ledger.snapshot_at(now);
    prop_assert_eq!(snap.capacity, ledger.capacity());
    prop_assert_eq!(snap.total_entries, ledger.len());
    prop_assert_eq!(snap.nonce_entries, ledger.nonce_len());
    prop_assert_eq!(snap.nonce_entries, snap.total_entries);
    prop_assert_eq!(
        snap.in_flight + snap.completed + snap.tombstones,
        snap.total_entries
    );
    prop_assert_eq!(snap.prunable_at, ledger.prunable_count(now));
    prop_assert!(snap.prunable_at <= snap.total_entries);
    prop_assert_eq!(
        snap.remaining_capacity,
        snap.capacity.saturating_sub(snap.total_entries)
    );
    prop_assert!(snap.utilization_bps <= 10_000);
    if snap.capacity == 0 || snap.total_entries == 0 {
        prop_assert_eq!(snap.utilization_bps, 0);
    }
    Ok(())
}

proptest! {
    /// Canonical bytes have exact length `56 + scope.len()`, `digest()` is
    /// domain-separated from `RequestId::derive()`, and mutating any single
    /// field invalidates `binding_is_valid()`.
    #[test]
    fn canonical_encoding_and_single_field_tamper_detection(
        id in arb_identity(),
        field_choice in 0_u8..7_u8,
        xor_mask in 1_u8..=u8::MAX,
    ) {
        let canonical = id.binding.canonical_bytes();
        prop_assert_eq!(canonical.len(), 56 + id.binding.scope.len());
        prop_assert!(id.binding_is_valid());
        prop_assert_ne!(id.binding.digest(), id.id.0);

        let mut tampered = id.clone();
        match field_choice {
            0 => tampered.origin[0] ^= xor_mask,
            1 => tampered.nonce[0] ^= xor_mask,
            2 => tampered.binding.query_digest[0] ^= xor_mask,
            3 => tampered.binding.scope.push(xor_mask),
            4 => tampered.binding.issued_at ^= u64::from(xor_mask),
            5 => tampered.binding.expires_at ^= u64::from(xor_mask),
            _ => tampered.binding.initial_max_hops ^= u32::from(xor_mask),
        }
        prop_assert!(!tampered.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 30);
        let now = id.binding.issued_at;
        prop_assert_eq!(ledger.observe(&tampered, now), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
        prop_assert_eq!(
            ledger.complete(&tampered, [0xAA; 32]),
            Err(DedupError::InvalidIdentity)
        );
    }

    /// Full lifecycle for a valid request: `New` -> `DuplicateInFlight` ->
    /// `complete(o1)` idempotence -> `OutcomeConflict` on `o2 != o1` ->
    /// `DuplicateCompleted` -> `Expired` (tombstone) -> stays `Expired` even
    /// if `now` moves backward -> `prune` only removes at `expires_at + grace`.
    #[test]
    fn request_lifecycle_completion_and_tombstone_irreversibility(
        id in arb_identity(),
        o1 in any::<OutcomeId>(),
        o2 in any::<OutcomeId>(),
        grace in 1_u64..=1_000_u64,
    ) {
        let mut ledger = DedupLedger::new(4, grace);
        let t_live = id.binding.issued_at;
        let t_exp = id.binding.expires_at;

        // First sight registers as InFlight
        prop_assert_eq!(ledger.observe(&id, t_live), Classification::New);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.observe(&id, t_live), Classification::DuplicateInFlight);
        assert_snapshot_accounting(&ledger, t_live)?;

        // Complete once, then idempotent repeat, then conflict on distinct outcome
        prop_assert_eq!(ledger.complete(&id, o1), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(o1));
        prop_assert_eq!(ledger.complete(&id, o1), Ok(()));
        if o2 != o1 {
            prop_assert_eq!(ledger.complete(&id, o2), Err(DedupError::OutcomeConflict));
            prop_assert_eq!(ledger.cached_outcome(&id.id), Some(o1));
        }
        prop_assert_eq!(ledger.observe(&id, t_live), Classification::DuplicateCompleted);
        assert_snapshot_accounting(&ledger, t_live)?;

        // At expiry: transitions to Tombstone and clears cached outcome
        prop_assert_eq!(ledger.observe(&id, t_exp), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.complete(&id, o1), Err(DedupError::OutcomeConflict));
        assert_snapshot_accounting(&ledger, t_exp)?;

        // Clock skew backward must NOT revive a tombstoned entry
        prop_assert_eq!(ledger.observe(&id, t_live), Classification::Expired);

        // Before expires_at + grace: prune removes 0
        let t_before_prune = t_exp.saturating_add(grace - 1);
        prop_assert_eq!(ledger.prunable_count(t_before_prune), 0);
        prop_assert_eq!(ledger.prune(t_before_prune), 0);
        prop_assert_eq!(ledger.len(), 1);

        // At expires_at + grace: prune removes entry and its nonce
        let t_prune = t_exp.saturating_add(grace);
        prop_assert_eq!(ledger.prunable_count(t_prune), 1);
        prop_assert_eq!(ledger.prune(t_prune), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);
        assert_snapshot_accounting(&ledger, t_prune)?;
    }

    /// Reusing `(origin, nonce)` with a different `QueryBinding` is classified
    /// as `Classification::Replay` without inserting a second entry.
    #[test]
    fn origin_nonce_reuse_with_distinct_binding_is_replay(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        b1 in arb_binding(),
        mut b2 in arb_binding(),
    ) {
        if b1 == b2 {
            b2.initial_max_hops = b2.initial_max_hops.wrapping_add(1);
        }
        let id1 = RequestIdentity::new(origin, nonce, b1);
        let id2 = RequestIdentity::new(origin, nonce, b2);
        prop_assert_ne!(id1.id, id2.id);

        let mut ledger = DedupLedger::new(8, 60);
        let t1 = id1.binding.issued_at;
        let t2 = id2.binding.issued_at;

        prop_assert_eq!(ledger.observe(&id1, t1), Classification::New);
        prop_assert_eq!(ledger.observe(&id2, t2), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
        prop_assert_eq!(
            ledger.complete(&id2, [0x55; 32]),
            Err(DedupError::UnknownRequest)
        );
        assert_snapshot_accounting(&ledger, t2)?;
    }

    /// `observe_with_path` classifies a valid unexpired identity whose path
    /// contains `local_peer` as `Cycle` without registering work, gives
    /// `BindingConflict` precedence over `Cycle`, and gives `Expired`
    /// precedence over `Cycle` when `now >= expires_at`.
    #[test]
    fn observe_with_path_cycle_and_precedence(
        id in arb_identity(),
        local_peer in any::<PeerKey>(),
        mut other_peers in prop::collection::vec(any::<PeerKey>(), 0..=4),
        insert_pos in 0_usize..=4_usize,
    ) {
        other_peers.retain(|p| p != &local_peer);
        let mut cycle_path = other_peers.clone();
        let pos = insert_pos.min(cycle_path.len());
        cycle_path.insert(pos, local_peer);

        let mut ledger = DedupLedger::new(4, 30);

        // 1. Invalid binding beats Cycle
        let mut forged = id.clone();
        forged.id = RequestId([forged.id.0[0] ^ 0xFF; 32]);
        prop_assert_eq!(
            ledger.observe_with_path(&forged, &cycle_path, &local_peer, id.binding.issued_at),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());

        // 2. Expired beats Cycle
        prop_assert_eq!(
            ledger.observe_with_path(&id, &cycle_path, &local_peer, id.binding.expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());

        // 3. Valid unexpired with local_peer in path -> Cycle without registering
        prop_assert_eq!(
            ledger.observe_with_path(&id, &cycle_path, &local_peer, id.binding.issued_at),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // 4. Valid unexpired without local_peer in path -> registers as New
        prop_assert_eq!(
            ledger.observe_with_path(&id, &other_peers, &local_peer, id.binding.issued_at),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);
        assert_snapshot_accounting(&ledger, id.binding.issued_at)?;
    }

    /// Finite capacity never evicts live entries: filling `cap` unexpired slots
    /// causes the next distinct unexpired request to return `LedgerFull`, and
    /// once earlier entries pass `expires_at + grace`, `observe` auto-prunes
    /// and admits the new request.
    #[test]
    fn finite_capacity_auto_prune_and_snapshot_bounds(
        cap in 1_usize..=6_usize,
        grace in 0_u64..=50_u64,
        origin in any::<OriginKey>(),
        query_digest in any::<[u8; 32]>(),
    ) {
        let mut ledger = DedupLedger::new(cap, grace);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        for i in 0..cap {
            let mut nonce = [0_u8; 32];
            nonce[0] = u8::try_from(i).map_err(|err| TestCaseError::fail(err.to_string()))?;
            let id = RequestIdentity::new(
                origin,
                nonce,
                QueryBinding {
                    query_digest,
                    scope: vec![nonce[0]],
                    issued_at: 100,
                    expires_at: 200,
                    initial_max_hops: 3,
                },
            );
            prop_assert_eq!(ledger.observe(&id, 100), Classification::New);
        }
        prop_assert_eq!(ledger.len(), cap);
        assert_snapshot_accounting(&ledger, 100)?;
        prop_assert_eq!(ledger.snapshot_at(100).utilization_bps, 10_000);

        // Next distinct unexpired entry must see LedgerFull while earlier entries are live
        let extra = RequestIdentity::new(
            origin,
            [0xFE; 32],
            QueryBinding {
                query_digest,
                scope: vec![0xFE],
                issued_at: 150,
                expires_at: 1_000,
                initial_max_hops: 3,
            },
        );
        prop_assert_eq!(ledger.observe(&extra, 150), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), cap);

        // At 200 + grace, earlier entries are prunable so observe auto-prunes and admits `extra`
        let t_after_grace = 200_u64.saturating_add(grace);
        prop_assert_eq!(ledger.observe(&extra, t_after_grace), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
        assert_snapshot_accounting(&ledger, t_after_grace)?;
    }
}

#[test]
fn zero_capacity_and_u64_max_expiry_saturation() {
    let binding = QueryBinding {
        query_digest: [0x11; 32],
        scope: b"scope:max".to_vec(),
        issued_at: 0,
        expires_at: u64::MAX,
        initial_max_hops: 1,
    };
    let id = RequestIdentity::new([0x22; 32], [0x33; 32], binding);

    // Zero capacity refuses all new requests and reports 0 utilization_bps
    let mut zero = DedupLedger::new(0, 10);
    assert_eq!(zero.observe(&id, 0), Classification::LedgerFull);
    assert_eq!(zero.snapshot_at(0).utilization_bps, 0);

    // expires_at = u64::MAX with non-zero grace saturates without overflow
    let mut ledger = DedupLedger::new(2, 120);
    assert_eq!(ledger.observe(&id, u64::MAX - 1), Classification::New);
    assert_eq!(ledger.prunable_count(u64::MAX - 1), 0);
    assert_eq!(ledger.prune(u64::MAX - 1), 0);
    assert_eq!(ledger.prunable_count(u64::MAX), 1);
    assert_eq!(ledger.prune(u64::MAX), 1);
    assert!(ledger.is_empty());
}
