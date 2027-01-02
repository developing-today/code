//! Property-based tests for federation slice `b20_request_identity`.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn request_id_derive_and_binding_validity_are_deterministic(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 0..32),
        issued_at in 0u64..10_000,
        delta in 1u64..10_000,
        hops in 1u32..8,
    ) {
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at.saturating_add(delta),
            initial_max_hops: hops,
        };
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding);
        prop_assert!(identity.binding_is_valid());
        prop_assert_eq!(identity.id, id1);
    }

    #[test]
    fn dedup_ledger_transitions_new_in_flight_completed_and_replay(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
    ) {
        prop_assume!(digest_a != digest_b);
        let mut ledger = DedupLedger::new(16, 60);
        prop_assert!(ledger.is_empty());

        let binding_a = QueryBinding {
            query_digest: digest_a,
            scope: b"scope-a".to_vec(),
            issued_at: 10,
            expires_at: 100,
            initial_max_hops: 3,
        };
        let id_a = RequestIdentity::new(origin, nonce, binding_a);

        prop_assert_eq!(ledger.observe(&id_a, 20), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(ledger.observe(&id_a, 21), Classification::DuplicateInFlight);
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), None);

        prop_assert!(ledger.complete(&id_a, outcome).is_ok());
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&id_a, 22), Classification::DuplicateCompleted);

        let binding_b = QueryBinding {
            query_digest: digest_b,
            scope: b"scope-a".to_vec(),
            issued_at: 10,
            expires_at: 100,
            initial_max_hops: 3,
        };
        let id_b = RequestIdentity::new(origin, nonce, binding_b);
        prop_assert_eq!(ledger.observe(&id_b, 23), Classification::Replay);
    }
}
