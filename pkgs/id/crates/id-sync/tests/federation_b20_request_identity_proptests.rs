//! Property-based tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers canonical query-binding serialization and digest sensitivity,
//! stateless request identity derivation and tamper detection, dedup ledger
//! lifecycle (`New` -> `DuplicateInFlight` -> `DuplicateCompleted`), replay
//! and cycle classification, expiry/grace-window pruning, capacity bounds,
//! and completion error paths.
//!
//! ABI drift audit boundary (Refs #20792, Refs #20785): pure-Rust property
//! test suite with zero FFI exports, host shims, or Roc platform bindings;
//! audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` with no ABI drift.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, PeerKey, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_binding() -> impl Strategy<Value = QueryBinding> {
    (
        arb_bytes32(),
        prop::collection::vec(any::<u8>(), 0..64),
        0u64..1_000_000u64,
        1u64..100_000u64,
        0u32..64u32,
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

    #[test]
    fn query_binding_canonical_bytes_and_digest_are_deterministic_and_sensitive(
        binding in arb_binding(),
    ) {
        let canonical = binding.canonical_bytes();
        prop_assert_eq!(canonical.len(), 32 + 4 + binding.scope.len() + 8 + 8 + 4);
        prop_assert_eq!(binding.canonical_bytes(), canonical);
        let d0 = binding.digest();
        prop_assert_eq!(binding.digest(), d0);

        let mut mut_digest = binding.clone();
        mut_digest.query_digest[0] ^= 0x01;
        prop_assert_ne!(mut_digest.digest(), d0);

        let mut mut_scope = binding.clone();
        mut_scope.scope.push(0xAA);
        prop_assert_ne!(mut_scope.digest(), d0);

        let mut mut_issued = binding.clone();
        mut_issued.issued_at = mut_issued.issued_at.wrapping_add(1);
        prop_assert_ne!(mut_issued.digest(), d0);

        let mut mut_expires = binding.clone();
        mut_expires.expires_at = mut_expires.expires_at.wrapping_add(1);
        prop_assert_ne!(mut_expires.digest(), d0);

        let mut mut_hops = binding;
        mut_hops.initial_max_hops = mut_hops.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(mut_hops.digest(), d0);
    }

    #[test]
    fn request_identity_new_is_valid_and_tampering_yields_binding_conflict(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        byte_idx in 0usize..32usize,
    ) {
        let id = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(id.binding_is_valid());
        prop_assert_eq!(id.id, RequestId::derive(&origin, &nonce, &binding));

        let mut bad_id = id.clone();
        bad_id.id.0[byte_idx] ^= 0x80;
        prop_assert!(!bad_id.binding_is_valid());

        let mut bad_binding = id;
        bad_binding.binding.initial_max_hops = bad_binding.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!bad_binding.binding_is_valid());

        let mut ledger = DedupLedger::new(8, 60);
        let now = bad_id.binding.issued_at;
        prop_assert_eq!(ledger.observe(&bad_id, now), Classification::BindingConflict);
        prop_assert_eq!(ledger.observe(&bad_binding, now), Classification::BindingConflict);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_lifecycle_tracks_in_flight_completion_and_outcome_conflict(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        outcome_a in arb_bytes32(),
        mut outcome_b in arb_bytes32(),
    ) {
        if outcome_a == outcome_b {
            outcome_b[0] ^= 0xFF;
        }
        let id = RequestIdentity::new(origin, nonce, binding);
        let now = id.binding.issued_at;
        let mut ledger = DedupLedger::new(4, 30);

        prop_assert_eq!(ledger.observe(&id, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&id.id), None);
        prop_assert_eq!(ledger.observe(&id, now), Classification::DuplicateInFlight);

        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));
        // Idempotent repeat completion with the same outcome succeeds.
        prop_assert_eq!(ledger.complete(&id, outcome_a), Ok(()));
        // Conflicting outcome is rejected and the first deterministic outcome stands.
        prop_assert_eq!(ledger.complete(&id, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id.id), Some(outcome_a));
        prop_assert_eq!(ledger.observe(&id, now), Classification::DuplicateCompleted);
    }

    #[test]
    fn dedup_ledger_detects_nonce_replay_and_grant_chain_cycles(
        origin in arb_bytes32(),
        nonce in arb_bytes32(),
        binding in arb_binding(),
        local_peer in arb_bytes32(),
        other_peer in arb_bytes32(),
    ) {
        let mut other_binding = binding.clone();
        other_binding.initial_max_hops = other_binding.initial_max_hops.wrapping_add(1);

        let id1 = RequestIdentity::new(origin, nonce, binding);
        let id2 = RequestIdentity::new(origin, nonce, other_binding);
        prop_assert_ne!(id1.id, id2.id);

        let now = id1.binding.issued_at;
        let mut ledger = DedupLedger::new(8, 30);

        // Cycle detection short-circuits without registering work when local_peer is in path.
        let loop_path: [PeerKey; 2] = [other_peer, local_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &loop_path, &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Without local_peer in path, observe_with_path registers the new request.
        let mut clean_peer = local_peer;
        clean_peer[0] ^= 0x01;
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[clean_peer], &local_peer, now),
            Classification::New
        );
        prop_assert_eq!(ledger.len(), 1);

        // Reusing the same (origin, nonce) for a different RequestId is classified as Replay.
        prop_assert_eq!(ledger.observe(&id2, now), Classification::Replay);
        prop_assert_eq!(ledger.len(), 1);
    }

    #[test]
    fn dedup_ledger_enforces_expiry_grace_pruning_and_capacity(
        origin in arb_bytes32(),
        nonce_a in arb_bytes32(),
        mut nonce_b in arb_bytes32(),
        binding in arb_binding(),
        grace in 1u64..1_000u64,
        outcome in arb_bytes32(),
    ) {
        if nonce_a == nonce_b {
            nonce_b[0] ^= 0x01;
        }
        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        let id_b = RequestIdentity::new(origin, nonce_b, binding.clone());

        let mut ledger = DedupLedger::new(1, grace);
        let live_now = binding.issued_at;
        prop_assert_eq!(ledger.observe(&id_a, live_now), Classification::New);
        prop_assert_eq!(ledger.observe(&id_b, live_now), Classification::LedgerFull);

        // At expiry, existing entry transitions to Tombstone and refuses reruns.
        let at_expiry = binding.expires_at;
        prop_assert_eq!(ledger.observe(&id_a, at_expiry), Classification::Expired);
        prop_assert_eq!(ledger.complete(&id_a, outcome), Err(DedupError::OutcomeConflict));

        // Before expires_at + grace, prune retains the tombstone.
        prop_assert_eq!(ledger.prune(at_expiry.saturating_add(grace - 1)), 0);
        prop_assert_eq!(ledger.len(), 1);

        // At expires_at + grace, prune reclaims the entry and frees capacity.
        let past_grace = at_expiry.saturating_add(grace);
        prop_assert_eq!(ledger.prune(past_grace), 1);
        prop_assert!(ledger.is_empty());

        // Completing an unknown or invalid identity reports the exact DedupError.
        prop_assert_eq!(ledger.complete(&id_b, outcome), Err(DedupError::UnknownRequest));
        let mut tampered = id_b;
        tampered.id.0[0] ^= 0x01;
        prop_assert_eq!(ledger.complete(&tampered, outcome), Err(DedupError::InvalidIdentity));
    }
}
