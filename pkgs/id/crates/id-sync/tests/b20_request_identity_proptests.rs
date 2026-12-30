//! Property-based tests for `id_sync::federation::slices::b20_request_identity` (#10184, #4406).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    expires_at: u64,
    initial_max_hops: u8,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at,
        initial_max_hops: u32::from(initial_max_hops),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn request_id_derivation_is_deterministic_and_input_sensitive(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in "[a-z0-9._/-]{1,24}".prop_map(|s: String| s.into_bytes()),
        issued_at in 0u64..1_000_000u64,
        ttl in 1u64..100_000u64,
        max_hops in any::<u8>(),
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let binding = make_binding(query_digest, scope, issued_at, expires_at, max_hops);
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(identity.id, id1);
        prop_assert!(identity.binding_is_valid());

        let mut flipped_origin = origin;
        flipped_origin[0] ^= 0x01;
        prop_assert_ne!(RequestId::derive(&flipped_origin, &nonce, &binding), id1);

        let mut flipped_nonce = nonce;
        flipped_nonce[0] ^= 0x01;
        prop_assert_ne!(RequestId::derive(&origin, &flipped_nonce, &binding), id1);

        let mut altered_binding = binding.clone();
        altered_binding.initial_max_hops = altered_binding.initial_max_hops.wrapping_add(1);
        prop_assert_ne!(RequestId::derive(&origin, &nonce, &altered_binding), id1);
        prop_assert_ne!(altered_binding.digest(), binding.digest());

        let mut forged = identity;
        forged.id.0[0] ^= 0x01;
        prop_assert!(!forged.binding_is_valid());
    }

    #[test]
    fn ledger_observe_lifecycle_in_flight_completed_and_expired(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 0u64..500_000u64,
        ttl in 2u64..50_000u64,
        scope in "[a-z0-9._-]{1,16}".prop_map(|s: String| s.into_bytes()),
    ) {
        let expires_at = issued_at.saturating_add(ttl);
        let req = RequestIdentity::new(
            origin,
            nonce,
            make_binding(query_digest, scope, issued_at, expires_at, 4),
        );
        let mut ledger = DedupLedger::new(8, 60);
        prop_assert!(ledger.is_empty());

        prop_assert_eq!(ledger.observe(&req, issued_at), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&req.id), None);

        // Repeat before completion attaches to in-flight entry.
        prop_assert_eq!(ledger.observe(&req, issued_at.saturating_add(1)), Classification::DuplicateInFlight);

        // Completion transitions to completed and exposes cached outcome.
        prop_assert_eq!(ledger.complete(&req, outcome), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&req.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&req, issued_at.saturating_add(1)), Classification::DuplicateCompleted);

        // At or past expiry, request is always classified Expired.
        prop_assert_eq!(ledger.observe(&req, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.observe(&req, expires_at.saturating_add(10)), Classification::Expired);
    }

    #[test]
    fn ledger_replay_binding_conflict_and_cycle_detection(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        local_peer in any::<[u8; 32]>(),
        other_peer in any::<[u8; 32]>(),
    ) {
        prop_assume!(digest_a != digest_b);
        prop_assume!(local_peer != other_peer);

        let req_a = RequestIdentity::new(
            origin,
            nonce,
            make_binding(digest_a, b"scope.a".to_vec(), 100, 500, 3),
        );
        let req_b = RequestIdentity::new(
            origin,
            nonce,
            make_binding(digest_b, b"scope.b".to_vec(), 100, 500, 3),
        );

        let mut ledger = DedupLedger::new(8, 30);

        // Cycle is detected when local_peer is already in the grant-chain path.
        let cycle_path = [&other_peer, &local_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&req_a, &cycle_path, local_peer, 150),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // Valid path without local_peer registers req_a.
        let clean_path = [&other_peer];
        prop_assert_eq!(
            ledger.observe_with_path(&req_a, &clean_path, local_peer, 150),
            Classification::New
        );

        // Reusing (origin, nonce) for a different binding/id is Replay.
        prop_assert_eq!(ledger.observe(&req_b, 160), Classification::Replay);

        // Presenting req_a's id with an altered binding is BindingConflict.
        let mut conflicting = req_a.clone();
        conflicting.binding.query_digest = digest_b;
        prop_assert_eq!(ledger.observe(&conflicting, 170), Classification::BindingConflict);
    }

    #[test]
    fn ledger_complete_error_paths_and_idempotency(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome_a in any::<[u8; 32]>(),
        outcome_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(outcome_a != outcome_b);

        let req = RequestIdentity::new(
            origin,
            nonce,
            make_binding(query_digest, b"scope.err".to_vec(), 10, 200, 2),
        );
        let mut ledger = DedupLedger::new(4, 10);

        // Unknown request cannot be completed.
        prop_assert_eq!(ledger.complete(&req, outcome_a), Err(DedupError::UnknownRequest));

        prop_assert_eq!(ledger.observe(&req, 20), Classification::New);

        // Forged identity fails with InvalidIdentity and leaves entry untouched.
        let mut forged = req.clone();
        forged.id.0[0] ^= 0xff;
        prop_assert_eq!(ledger.complete(&forged, outcome_a), Err(DedupError::InvalidIdentity));
        prop_assert_eq!(ledger.cached_outcome(&req.id), None);

        // Mismatched binding under the same id fails with InvalidIdentity or BindingMismatch.
        let mut mismatched = req.clone();
        mismatched.binding.initial_max_hops = mismatched.binding.initial_max_hops.wrapping_add(1);
        let mismatch_res = ledger.complete(&mismatched, outcome_a);
        prop_assert!(matches!(
            mismatch_res,
            Err(DedupError::InvalidIdentity | DedupError::BindingMismatch)
        ));

        // First completion succeeds, same outcome is idempotent, conflicting outcome fails.
        prop_assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
        prop_assert_eq!(ledger.complete(&req, outcome_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&req.id), Some(outcome_a));
    }

    #[test]
    fn ledger_capacity_and_prune_respect_cleanup_grace(
        origin in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 16]>(),
        nonce_b in any::<[u8; 16]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        grace in 1u64..1_000u64,
    ) {
        prop_assume!(nonce_a != nonce_b);

        let req_a = RequestIdentity::new(
            origin,
            nonce_a,
            make_binding(digest_a, b"scope.cap".to_vec(), 100, 200, 2),
        );
        let req_b = RequestIdentity::new(
            origin,
            nonce_b,
            make_binding(digest_b, b"scope.cap".to_vec(), 100, 300, 2),
        );

        let mut ledger = DedupLedger::new(1, grace);
        prop_assert_eq!(ledger.observe(&req_a, 150), Classification::New);
        prop_assert_eq!(ledger.observe(&req_b, 150), Classification::LedgerFull);

        // Before expires_at + grace, prune retains req_a.
        let before_grace_end = 200u64.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(before_grace_end), 0);
        prop_assert_eq!(ledger.len(), 1);

        // At expires_at + grace, prune removes req_a.
        let at_grace_end = 200u64.saturating_add(grace);
        prop_assert_eq!(ledger.prune(at_grace_end), 1);
        prop_assert!(ledger.is_empty());
    }
}
