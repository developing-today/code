//! Property-based audit suite for `id_sync::federation::slices::b20_request_identity`
//! (Run 225, `gemini-id-sync-audit-r225`, Refs #10184).
//!
//! Covers:
//! - `QueryBinding::canonical_bytes` wire layout, length, determinism, and single-field
//!   sensitivity for `QueryBinding::digest` and `RequestId::derive`.
//! - `RequestIdentity::binding_is_valid` tamper rejection across every input field.
//! - `DedupLedger` full lifecycle (`New` -> `DuplicateInFlight` -> `complete` ->
//!   `DuplicateCompleted`), idempotent completion, and `DedupError` precedence
//!   (`InvalidIdentity`, `UnknownRequest`, `BindingMismatch`, `OutcomeConflict`).
//! - `DedupLedger::observe` and `observe_with_path` verdict precedence
//!   (`BindingConflict` > `Cycle` > `Expired` > `Replay` > `LedgerFull` > `New`),
//!   non-mutating cycle detection, and irreversible expiry tombstoning.
//! - `DedupLedger::prune` grace-window boundaries, `u64::MAX` saturating arithmetic,
//!   nonce release on prune, and `DedupLedgerSnapshot` accounting conservation.

#![forbid(unsafe_code)]

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestId, RequestIdentity,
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
        0_u64..=1_000_000_u64,
        1_u64..=100_000_u64,
        0_u32..=64_u32,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `QueryBinding::canonical_bytes` matches the exact documented big-endian layout,
    /// and mutating any single field changes `digest()`, `RequestId::derive`, and
    /// causes `RequestIdentity::binding_is_valid` to fail.
    #[test]
    fn canonical_binding_and_request_id_tamper_sensitivity(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        byte_delta in 1_u8..=255_u8,
    ) {
        let canonical = binding.canonical_bytes();
        let expected_len = 32 + 4 + binding.scope.len() + 8 + 8 + 4;
        prop_assert_eq!(canonical.len(), expected_len);
        prop_assert_eq!(&canonical[0..32], &binding.query_digest[..]);
        prop_assert_eq!(&canonical[32..36], &(binding.scope.len() as u32).to_be_bytes());
        let scope_end = 36 + binding.scope.len();
        prop_assert_eq!(&canonical[36..scope_end], binding.scope.as_slice());
        prop_assert_eq!(&canonical[scope_end..scope_end + 8], &binding.issued_at.to_be_bytes());
        prop_assert_eq!(&canonical[scope_end + 8..scope_end + 16], &binding.expires_at.to_be_bytes());
        prop_assert_eq!(
            &canonical[scope_end + 16..scope_end + 20],
            &binding.initial_max_hops.to_be_bytes()
        );

        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(id1.id, id2.id);
        prop_assert!(id1.binding_is_valid());

        // Mutating origin invalidates binding.
        let mut bad_origin = id1.clone();
        bad_origin.origin[0] ^= byte_delta;
        prop_assert!(!bad_origin.binding_is_valid());
        prop_assert_ne!(
            RequestId::derive(&bad_origin.origin, &nonce, &binding),
            id1.id
        );

        // Mutating nonce yields a distinct request ID for the same query/scope/time.
        let mut bad_nonce = id1.clone();
        bad_nonce.nonce[31] ^= byte_delta;
        prop_assert!(!bad_nonce.binding_is_valid());
        prop_assert_ne!(
            RequestId::derive(&origin, &bad_nonce.nonce, &binding),
            id1.id
        );

        // Mutating query_digest invalidates both binding digest and identity.
        let mut bad_qdigest = id1.clone();
        bad_qdigest.binding.query_digest[15] ^= byte_delta;
        prop_assert_ne!(bad_qdigest.binding.digest(), binding.digest());
        prop_assert!(!bad_qdigest.binding_is_valid());

        // Mutating scope invalidates both binding digest and identity.
        let mut bad_scope = id1.clone();
        bad_scope.binding.scope.push(byte_delta);
        prop_assert_ne!(bad_scope.binding.digest(), binding.digest());
        prop_assert!(!bad_scope.binding_is_valid());

        // Mutating issued_at, expires_at, or initial_max_hops invalidates identity.
        let mut bad_issued = id1.clone();
        bad_issued.binding.issued_at = bad_issued.binding.issued_at.wrapping_add(1);
        prop_assert!(!bad_issued.binding_is_valid());

        let mut bad_expires = id1.clone();
        bad_expires.binding.expires_at = bad_expires.binding.expires_at.wrapping_add(1);
        prop_assert!(!bad_expires.binding_is_valid());

        let mut bad_hops = id1.clone();
        bad_hops.binding.initial_max_hops = bad_hops.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_hops.binding_is_valid());

        // Tampering with claimed ID directly invalidates identity.
        let mut bad_id = id1;
        bad_id.id.0[0] ^= byte_delta;
        prop_assert!(!bad_id.binding_is_valid());
    }

    /// `DedupLedger` transitions cleanly through `New` -> `DuplicateInFlight` ->
    /// `complete` -> `DuplicateCompleted`, enforces idempotent completion and
    /// `OutcomeConflict` immutability, and rejects invalid/unknown completions.
    #[test]
    fn ledger_lifecycle_completion_idempotence_and_error_precedence(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        outcome_a in arb_bytes32(),
        outcome_delta in 1_u8..=255_u8,
        grace in 0_u64..=1_000_u64,
    ) {
        let now = binding.issued_at;
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        let mut outcome_b: OutcomeId = outcome_a;
        outcome_b[0] ^= outcome_delta;

        let mut ledger = DedupLedger::new(4, grace);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);

        // Unknown request cannot be completed.
        prop_assert_eq!(ledger.complete(&id, outcome_a), Err(DedupError::UnknownRequest));

        // Invalid identity fails before lookup.
        let mut invalid = id.clone();
        invalid.id.0[0] ^= outcome_delta;
        prop_assert_eq!(ledger.complete(&invalid, outcome_a), Err(DedupError::InvalidIdentity));

        // First observe registers as New (in-flight).
        prop_assert_eq!(ledger.observe(&id, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.nonce_len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);

        // Second observe while in-flight is DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&id, now), Classification::DuplicateInFlight);

        // First completion succeeds and caches the deterministic outcome.
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&id, now), Classification::DuplicateCompleted);

        // Completing again with the same outcome is idempotent; different outcome conflicts.
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&id, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));

        // At expiry, observe tombstones the entry and clears cached_outcome permanently,
        // even if a subsequent call presents an earlier clock value.
        let at_expiry = binding.expires_at;
        prop_assert_eq!(ledger.observe(&id, at_expiry), Classification::Expired);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.observe(&id, now), Classification::Expired);
        prop_assert_eq!(ledger.complete(&id, outcome_a), Err(DedupError::OutcomeConflict));
    }

    /// Verdict precedence for `observe_with_path` and `observe`:
    /// `BindingConflict` > `Cycle` (non-mutating, unexpired only) > `Expired` > `Replay` > `LedgerFull`.
    #[test]
    fn observe_verdict_precedence_cycle_replay_and_capacity(
        origin in arb_bytes32(),
        nonce_a in arb_bytes32(),
        nonce_delta in 1_u8..=255_u8,
        binding in arb_binding(),
        local_peer in arb_bytes32(),
        other_peer in arb_bytes32(),
        tamper_delta in 1_u8..=255_u8,
    ) {
        let now = binding.issued_at;
        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        let mut ledger = DedupLedger::new(1, 60);

        // BindingConflict wins even when local_peer is on the path.
        let mut tampered = id_a.clone();
        tampered.binding.initial_max_hops = tampered.binding.initial_max_hops.wrapping_add(1);
        let cycle_path: Vec<PeerKey> = vec![other_peer, local_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&tampered, &cycle_path, &local_peer, now),
            Classification::BindingConflict
        );
        prop_assert!(ledger.is_empty());

        // Cycle wins before registration and never mutates the ledger.
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &cycle_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // When expired, observe_with_path falls through to Expired rather than Cycle.
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &cycle_path, &local_peer, binding.expires_at),
            Classification::Expired
        );
        prop_assert!(ledger.is_empty());

        // Register id_a on an acyclic path.
        let acyclic_path: Vec<PeerKey> = if other_peer == local_peer {
            Vec::new()
        } else {
            vec![other_peer]
        };
        prop_assert_eq!(
            ledger.observe_with_path(&id_a, &acyclic_path, &local_peer, now),
            Classification::New
        );

        // Reusing (origin, nonce_a) with a different binding yields Replay (even at capacity=1).
        let mut diff_binding = binding.clone();
        diff_binding.query_digest[0] ^= tamper_delta;
        let replay_id = RequestIdentity::new(origin, nonce_a, diff_binding);
        prop_assert_ne!(replay_id.id, id_a.id);
        prop_assert_eq!(ledger.observe(&replay_id, now), Classification::Replay);

        // Fresh nonce while capacity=1 is full of live entries yields LedgerFull without evicting id_a.
        let mut nonce_b: OriginNonce = nonce_a;
        nonce_b[0] ^= nonce_delta;
        let id_b = RequestIdentity::new(origin, nonce_b, binding);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::LedgerFull);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.observe(&id_a, now), Classification::DuplicateInFlight);

        // Zero-capacity ledger always fails closed with LedgerFull for valid live requests.
        let mut zero_cap = DedupLedger::new(0, 10);
        prop_assert_eq!(zero_cap.observe(&id_a, now), Classification::LedgerFull);
        let snap0 = zero_cap.snapshot_at(now);
        prop_assert_eq!(snap0.capacity, 0);
        prop_assert_eq!(snap0.utilization_bps, 0);
        prop_assert_eq!(snap0.total_entries, 0);
    }

    /// `prune` retains entries and nonce mappings throughout `[expires_at, expires_at + grace)`,
    /// removes them at `expires_at + grace`, handles `u64::MAX` grace saturation safely, and
    /// `snapshot_at` conserves all accounting invariants.
    #[test]
    fn prune_grace_window_saturation_and_snapshot_conservation(
        origin in arb_bytes32(),
        nonce_a in arb_bytes32(),
        nonce_b_delta in 1_u8..=255_u8,
        binding in arb_binding(),
        outcome in arb_bytes32(),
        grace in 1_u64..=10_000_u64,
    ) {
        let now = binding.issued_at;
        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        let mut nonce_b = nonce_a;
        nonce_b[0] ^= nonce_b_delta;
        let id_b = RequestIdentity::new(origin, nonce_b, binding.clone());

        let mut ledger = DedupLedger::new(4, grace);
        prop_assert_eq!(ledger.capacity(), 4);
        prop_assert_eq!(ledger.cleanup_grace_secs(), grace);

        prop_assert_eq!(ledger.observe(&id_a, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, now), Classification::New);
        prop_assert_eq!(ledger.complete(&id_a, outcome), Ok(()));
        // Tombstone id_b at expiry.
        prop_assert_eq!(ledger.observe(&id_b, binding.expires_at), Classification::Expired);

        let before_prune = binding.expires_at.saturating_add(grace).saturating_sub(1);
        let snap_before = ledger.snapshot_at(before_prune);
        prop_assert_eq!(snap_before.capacity, 4);
        prop_assert_eq!(snap_before.total_entries, 2);
        prop_assert_eq!(snap_before.nonce_entries, 2);
        prop_assert_eq!(
            snap_before.in_flight + snap_before.completed + snap_before.tombstones,
            snap_before.total_entries
        );
        prop_assert_eq!(snap_before.completed, 1);
        prop_assert_eq!(snap_before.tombstones, 1);
        prop_assert_eq!(snap_before.in_flight, 0);
        prop_assert_eq!(snap_before.remaining_capacity, 2);
        prop_assert_eq!(snap_before.utilization_bps, 5_000);
        prop_assert_eq!(snap_before.prunable_at, 0);
        prop_assert_eq!(ledger.prunable_count(before_prune), 0);
        prop_assert_eq!(ledger.prune(before_prune), 0);

        let at_prune = binding.expires_at.saturating_add(grace);
        let snap_ready = ledger.snapshot_at(at_prune);
        prop_assert_eq!(snap_ready.prunable_at, 2);
        prop_assert_eq!(ledger.prunable_count(at_prune), 2);
        prop_assert_eq!(ledger.prune(at_prune), 2);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.nonce_len(), 0);

        // Saturating grace window (`u64::MAX`) never panics and stays unprunable before `u64::MAX`.
        let mut sat_ledger = DedupLedger::new(2, u64::MAX);
        prop_assert_eq!(sat_ledger.observe(&id_a, now), Classification::New);
        prop_assert_eq!(sat_ledger.prune(u64::MAX - 1), 0);
        prop_assert_eq!(sat_ledger.len(), 1);
        prop_assert_eq!(sat_ledger.prune(u64::MAX), 1);
        prop_assert!(sat_ledger.is_empty());
    }
}
