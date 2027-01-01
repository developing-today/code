//! Property-based tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers `RequestIdentity` stateless derivation and tamper detection,
//! `DedupLedger` classification/completion/replay/cycle/expiry/prune
//! invariants, and finite capacity enforcement.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, OriginKey, OriginNonce, OutcomeId, PeerKey,
    QueryBinding, RequestIdentity,
};
use proptest::prelude::*;

fn make_binding(digest_byte: u8, scope: Vec<u8>, issued_at: u64, expires_at: u64) -> QueryBinding {
    QueryBinding {
        query_digest: [digest_byte; 32],
        scope,
        issued_at,
        expires_at,
        initial_max_hops: 4,
    }
}

proptest! {
    #[test]
    fn request_identity_derivation_is_deterministic_and_tamper_evident(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        digest_byte in any::<u8>(),
        scope in prop::collection::vec(any::<u8>(), 1..=16),
        issued_at in 0u64..=100_000u64,
        ttl in 1u64..=100_000u64,
    ) {
        let binding = make_binding(digest_byte, scope, issued_at, issued_at + ttl);
        let id1 = RequestIdentity::new(origin, nonce, binding.clone());
        let id2 = RequestIdentity::new(origin, nonce, binding);
        prop_assert_eq!(&id1, &id2);
        prop_assert!(id1.binding_is_valid());

        let mut bad_id = id1.clone();
        bad_id.id.0[0] ^= 0xFF;
        prop_assert!(!bad_id.binding_is_valid());

        let mut bad_origin = id1.clone();
        bad_origin.origin[0] ^= 0xFF;
        prop_assert!(!bad_origin.binding_is_valid());

        let mut bad_nonce = id1.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert!(!bad_nonce.binding_is_valid());

        let mut bad_expiry = id1;
        bad_expiry.binding.expires_at = bad_expiry.binding.expires_at.wrapping_add(1);
        prop_assert!(!bad_expiry.binding_is_valid());
    }

    #[test]
    fn dedup_ledger_lifecycle_replay_cycle_and_outcome_conflict(
        origin_byte in 1u8..100u8,
        nonce_byte in 1u8..100u8,
        peer_byte in 101u8..200u8,
        scope in prop::collection::vec(any::<u8>(), 1..=12),
        issued_at in 0u64..=100_000u64,
        ttl in 10u64..=10_000u64,
        grace in 1u64..=5_000u64,
        outcome_a in 1u8..100u8,
        outcome_b in 101u8..200u8,
    ) {
        let origin: OriginKey = [origin_byte; 32];
        let nonce: OriginNonce = [nonce_byte; 32];
        let local_peer: PeerKey = [peer_byte; 32];
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;

        let identity = RequestIdentity::new(
            origin,
            nonce,
            make_binding(1, scope.clone(), issued_at, expires_at),
        );
        let mut ledger = DedupLedger::new(8, grace);
        prop_assert!(ledger.is_empty());

        // Cycle check fires before registering work when local_peer is in path.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &[local_peer], &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // First valid observation registers as New.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.cached_outcome(&identity.id), None);

        // Repeat while in-flight is DuplicateInFlight.
        prop_assert_eq!(
            ledger.observe(&identity, now + 1),
            Classification::DuplicateInFlight
        );

        // Reusing the same (origin, nonce) with a different binding is Replay.
        let replay = RequestIdentity::new(
            origin,
            nonce,
            make_binding(2, scope, issued_at, expires_at),
        );
        prop_assert_eq!(ledger.observe(&replay, now + 1), Classification::Replay);

        // Completing records deterministic outcome; same outcome is idempotent;
        // different outcome is OutcomeConflict and preserves first outcome.
        let out_a: OutcomeId = [outcome_a; 32];
        let out_b: OutcomeId = [outcome_b; 32];
        prop_assert_eq!(ledger.complete(&identity, out_a), Ok(()));
        prop_assert_eq!(ledger.complete(&identity, out_a), Ok(()));
        prop_assert_eq!(
            ledger.complete(&identity, out_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(out_a));

        // Repeat after completion is DuplicateCompleted.
        prop_assert_eq!(
            ledger.observe(&identity, now + 2),
            Classification::DuplicateCompleted
        );

        // At or after expiry, observe returns Expired; prune drops only after grace.
        prop_assert_eq!(ledger.observe(&identity, expires_at), Classification::Expired);
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn dedup_ledger_enforces_capacity_and_reclaims_after_grace(
        issued_at in 0u64..=100_000u64,
        ttl in 5u64..=5_000u64,
        grace in 1u64..=2_000u64,
    ) {
        let mut ledger = DedupLedger::new(1, grace);
        let expires_1 = issued_at + ttl;
        let id1 = RequestIdentity::new(
            [1u8; 32],
            [1u8; 32],
            make_binding(1, b"s1".to_vec(), issued_at, expires_1),
        );
        let id2 = RequestIdentity::new(
            [2u8; 32],
            [2u8; 32],
            make_binding(2, b"s2".to_vec(), issued_at, expires_1 + grace + 100),
        );

        prop_assert_eq!(ledger.observe(&id1, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&id2, issued_at), Classification::LedgerFull);

        // Once id1 is past expiry + grace, observing id2 automatically prunes id1.
        let after_grace = expires_1 + grace;
        prop_assert_eq!(ledger.observe(&id2, after_grace), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
    }
}
