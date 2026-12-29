//! Cross-module property-based tests for `b20_request_identity` and `b21_result_dedup`
//! (`id-sync` audit batch `20261223-200548`).

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, OriginKey, OriginNonce, PeerKey, QueryBinding, RequestIdentity,
};
use id_sync::federation::slices::b21_result_dedup::{
    Registration, RequestCoordinator, ReservationId, ResultId, ResultSet, ShortCircuit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `b20::DedupLedger` and `b21::RequestCoordinator` transition in lockstep from
    /// `New`/`NewWork` to `DuplicateInFlight`/`Attached` to `DuplicateCompleted`/`Cached`
    /// using the derived `RequestId` and `ResultSet::digest()`.
    #[test]
    fn request_identity_derivation_dedup_ledger_and_coordinator_lifecycle(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        query_digest in any::<[u8; 32]>(),
        reservation in any::<ReservationId>(),
        result_id in any::<ResultId>(),
        body_digest in any::<[u8; 32]>(),
        responder in any::<PeerKey>(),
        scope in proptest::collection::vec(any::<u8>(), 1..24),
        issued_at in 100u64..10_000u64,
        ttl in 10u64..2_000u64,
    ) {
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at,
            initial_max_hops: 3,
        };
        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());

        let mut ledger = DedupLedger::new(16, 60);
        let mut coord = RequestCoordinator::new(16);

        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(
            coord.observe(identity.id.0, reservation, expires_at, now),
            ShortCircuit::NewWork { reservation }
        );

        // Duplicate while in flight attaches to the same reservation.
        prop_assert_eq!(
            ledger.observe(&identity, now + 1),
            Classification::DuplicateInFlight
        );
        prop_assert_eq!(
            coord.observe(identity.id.0, [0xEE; 32], expires_at, now + 1),
            ShortCircuit::Attached {
                reservation,
                attachments: 1,
            }
        );

        // Complete both with the coherent ResultSet and its digest.
        let mut results = ResultSet::new();
        prop_assert_eq!(
            results.register(result_id, body_digest, responder, b"proof-1".to_vec()),
            Registration::New
        );
        let outcome = results.digest();
        ledger
            .complete(&identity, outcome)
            .map_err(|e| TestCaseError::fail(format!("ledger complete failed: {e:?}")))?;
        coord
            .complete(identity.id.0, reservation, results.clone())
            .map_err(|e| TestCaseError::fail(format!("coord complete failed: {e:?}")))?;

        prop_assert_eq!(
            ledger.observe(&identity, now + 2),
            Classification::DuplicateCompleted
        );
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
        prop_assert_eq!(
            coord.observe(identity.id.0, [0xDD; 32], expires_at, now + 2),
            ShortCircuit::Cached { results }
        );
    }

    /// `ResultSet::register` merges provenance order-invariantly across distinct responders,
    /// refuses conflicting body digests, and honors `ShortCircuit::reauthorized`.
    #[test]
    fn result_set_provenance_merge_order_invariance_and_conflict_detection(
        result_id in any::<ResultId>(),
        body_digest in any::<[u8; 32]>(),
        bad_digest in any::<[u8; 32]>(),
        peer_a in any::<PeerKey>(),
        peer_b in any::<PeerKey>(),
        proof_a in proptest::collection::vec(any::<u8>(), 1..16),
        proof_b in proptest::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(peer_a != peer_b);
        prop_assume!(body_digest != bad_digest);

        let mut set_ab = ResultSet::new();
        prop_assert_eq!(
            set_ab.register(result_id, body_digest, peer_a, proof_a.clone()),
            Registration::New
        );
        prop_assert_eq!(
            set_ab.register(result_id, body_digest, peer_b, proof_b.clone()),
            Registration::Merged
        );

        let mut set_ba = ResultSet::new();
        prop_assert_eq!(
            set_ba.register(result_id, body_digest, peer_b, proof_b),
            Registration::New
        );
        prop_assert_eq!(
            set_ba.register(result_id, body_digest, peer_a, proof_a),
            Registration::Merged
        );

        prop_assert_eq!(set_ab.len(), 1);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(
            set_ab.register(result_id, bad_digest, peer_a, b"bad".to_vec()),
            Registration::ConflictingBody
        );

        let cached = ShortCircuit::Cached { results: set_ab };
        prop_assert_eq!(
            cached.clone().reauthorized(|_| false),
            ShortCircuit::ReauthorizationDenied
        );
        prop_assert!(matches!(
            cached.reauthorized(|_| true),
            ShortCircuit::Cached { .. }
        ), "expected Cached");
    }

    /// Nonce replay with a different binding yields `Replay`, path self-visit yields `Cycle`,
    /// `evict_results` yields `ResultEvicted`, and `now == expires_at` yields `Expired` in both.
    #[test]
    fn nonce_replay_cycle_eviction_and_expiry_alignment(
        origin in any::<OriginKey>(),
        nonce in any::<OriginNonce>(),
        local_peer in any::<PeerKey>(),
        query_digest in any::<[u8; 32]>(),
        alt_query_digest in any::<[u8; 32]>(),
        reservation in any::<ReservationId>(),
        issued_at in 100u64..10_000u64,
        ttl in 10u64..2_000u64,
    ) {
        prop_assume!(query_digest != alt_query_digest);
        let expires_at = issued_at + ttl;
        let now = issued_at + 1;

        let b1 = QueryBinding {
            query_digest,
            scope: b"scope-a".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 4,
        };
        let b2 = QueryBinding {
            query_digest: alt_query_digest,
            scope: b"scope-a".to_vec(),
            issued_at,
            expires_at,
            initial_max_hops: 4,
        };
        let id1 = RequestIdentity::new(origin, nonce, b1);
        let id2 = RequestIdentity::new(origin, nonce, b2);

        let mut ledger = DedupLedger::new(16, 60);
        prop_assert_eq!(ledger.observe(&id1, now), Classification::New);
        prop_assert_eq!(ledger.observe(&id2, now), Classification::Replay);
        prop_assert_eq!(
            ledger.observe_with_path(&id1, &[local_peer], &local_peer, now),
            Classification::Cycle
        );

        // Eviction in RequestCoordinator transitions Completed -> ResultEvicted.
        let mut coord = RequestCoordinator::new(16);
        prop_assert_eq!(
            coord.observe(id1.id.0, reservation, expires_at, now),
            ShortCircuit::NewWork { reservation }
        );
        coord
            .complete(id1.id.0, reservation, ResultSet::new())
            .map_err(|e| TestCaseError::fail(format!("complete failed: {e:?}")))?;
        prop_assert!(coord.evict_results(&id1.id.0, now + 1));
        prop_assert_eq!(
            coord.observe(id1.id.0, [0xCC; 32], expires_at, now + 1),
            ShortCircuit::ResultEvicted { reservation }
        );

        // At now == expires_at, both ledgers refuse with Expired.
        prop_assert_eq!(ledger.observe(&id1, expires_at), Classification::Expired);
        prop_assert_eq!(
            coord.observe(id1.id.0, reservation, expires_at, expires_at),
            ShortCircuit::Expired
        );
    }
}
