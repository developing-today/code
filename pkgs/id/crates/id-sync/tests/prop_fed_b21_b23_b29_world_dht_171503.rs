//! Property-based tests for `b21_result_dedup`, `b23_routing_state`, and `b29_receipt_contradiction`.
//!
//! Producer batch `20261224-171503` (Run 61, Rank #2).

use std::collections::BTreeMap;

use id_sync::federation::slices::b21_result_dedup::{Registration, ResultSet};
use id_sync::federation::slices::b23_routing_state::{LinkStatus, RouteObservation};
use id_sync::federation::slices::b29_receipt_contradiction::{
    COLLUSION_WINDOW, DEFAULT_COLLUSION_THRESHOLD, MAX_RECIPIENTS, RecipientSet,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_b21_result_set_dedup_merge_and_conflict(
        result_id in any::<[u8; 32]>(),
        digest_a in any::<[u8; 32]>(),
        digest_b in any::<[u8; 32]>(),
        peer1 in any::<[u8; 32]>(),
        peer2 in any::<[u8; 32]>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..=24),
        proof2 in prop::collection::vec(any::<u8>(), 0..=24),
    ) {
        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.register(result_id, digest_a, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);

        // Same body digest merges provenance without increasing entry count.
        prop_assert_eq!(set.register(result_id, digest_a, peer2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(set.len(), 1);
        let expected_prov = if peer1 == peer2 { 1 } else { 2 };
        prop_assert_eq!(set.total_provenance_count(), expected_prov);

        // Conflicting body digest is rejected without mutating the entry.
        if digest_a != digest_b {
            let before_digest = set.digest();
            prop_assert_eq!(
                set.register(result_id, digest_b, peer2, proof2),
                Registration::ConflictingBody
            );
            prop_assert_eq!(set.digest(), before_digest);
        }
    }

    #[test]
    fn prop_b21_result_set_digest_is_insertion_order_independent(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        d1 in any::<[u8; 32]>(),
        d2 in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..=16),
        proof2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        prop_assume!(id1 != id2);
        let mut s_ab = ResultSet::new();
        s_ab.register(id1, d1, p1, proof1.clone());
        s_ab.register(id2, d2, p2, proof2.clone());

        let mut s_ba = ResultSet::new();
        s_ba.register(id2, d2, p2, proof2);
        s_ba.register(id1, d1, p1, proof1);

        prop_assert_eq!(s_ab.digest(), s_ba.digest());
    }

    #[test]
    fn prop_b23_route_observation_encode_decode_and_ttl(
        observer in "[a-z0-9-]{1,16}",
        scope in "[a-z0-9:/_-]{1,24}",
        observed_at in 0u64..=100_000,
        delta in 0u64..=100_000,
        now in 0u64..=200_000,
        peers in prop::collection::vec(("[a-z0-9]{1,8}", any::<bool>()), 0..=10),
    ) {
        let expires_at = observed_at.saturating_add(delta);
        let mut links = BTreeMap::new();
        for (peer, reachable) in peers {
            links.insert(
                peer,
                if reachable {
                    LinkStatus::Reachable
                } else {
                    LinkStatus::Unreachable
                },
            );
        }
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).expect("encoded RouteObservation must decode");
        prop_assert_eq!(&decoded, &obs);
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
    }

    #[test]
    fn prop_b29_recipient_set_root_is_order_and_dup_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..=16),
        probe in any::<[u8; 32]>(),
    ) {
        let exact = RecipientSet::Exact(keys.clone());
        let mut reversed_duped = keys.clone();
        reversed_duped.reverse();
        reversed_duped.extend_from_slice(&keys);
        let other = RecipientSet::Exact(reversed_duped);

        prop_assert_eq!(exact.root(), other.root());
        prop_assert_eq!(exact.contains(&probe), keys.contains(&probe));
    }
}

#[test]
fn b29_constants_are_positive() {
    assert!(MAX_RECIPIENTS > 0);
    assert!(DEFAULT_COLLUSION_THRESHOLD > 0);
    assert!(COLLUSION_WINDOW > 0);
}
