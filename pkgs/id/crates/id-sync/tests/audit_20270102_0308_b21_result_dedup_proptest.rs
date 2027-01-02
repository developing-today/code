//! Property-based tests for federation slice `b21_result_dedup`.

use id_sync::federation::slices::b21_result_dedup::{
    Registration, ResultSet, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_register_merges_matching_body_and_rejects_conflict(
        result_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        proof_a in proptest::collection::vec(any::<u8>(), 0..32),
        proof_b in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_a != peer_b);

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.register(result_id, body_a, peer_a, proof_a), Registration::New);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);

        prop_assert_eq!(set.register(result_id, body_a, peer_b, proof_b.clone()), Registration::Merged);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);

        prop_assert_eq!(set.register(result_id, body_b, peer_b, proof_b), Registration::ConflictingBody);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);

        if let Some(entry) = set.get(&result_id) {
            prop_assert!(entry.has_responder(&peer_a));
            prop_assert!(entry.has_responder(&peer_b));
            prop_assert_eq!(entry.provenance_count(), 2);
        }
    }

    #[test]
    fn result_set_digest_is_insertion_order_invariant(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        let mut s1 = ResultSet::new();
        s1.register(id_a, body_a, peer, vec![1]);
        s1.register(id_b, body_b, peer, vec![2]);

        let mut s2 = ResultSet::new();
        s2.register(id_b, body_b, peer, vec![2]);
        s2.register(id_a, body_a, peer, vec![1]);

        prop_assert_eq!(s1.digest(), s2.digest());
        prop_assert!(reauthorize(&s1, |_| true));
        prop_assert!(!reauthorize(&s1, |_| false));
    }
}
