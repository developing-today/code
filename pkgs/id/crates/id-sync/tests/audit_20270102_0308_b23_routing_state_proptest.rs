//! Property-based tests for federation slice `b23_routing_state`.

use std::collections::BTreeMap;

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, RouteObservation,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn route_observation_encode_decode_roundtrips_and_rejects_corruption(
        observer in "[a-z0-9_-]{1,20}",
        scope in "[a-z0-9/_-]{1,20}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        peers in proptest::collection::btree_map("[a-z0-9_-]{1,16}", any::<bool>(), 0..8),
        extra_byte in any::<u8>(),
    ) {
        let links: BTreeMap<String, LinkStatus> = peers
            .into_iter()
            .filter(|(p, _)| p != &observer)
            .map(|(p, ok)| (p, if ok { LinkStatus::Reachable } else { LinkStatus::Unreachable }))
            .collect();
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs));

        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        if let Some(truncated) = encoded.get(..encoded.len().saturating_sub(1)) {
            prop_assert_eq!(RouteObservation::decode(truncated), None);
        }
    }

    #[test]
    fn route_observation_expiry_boundary_is_at_or_after_expires_at(
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let obs = RouteObservation {
            observer: "obs-1".to_owned(),
            scope: "scope-1".to_owned(),
            observed_at,
            expires_at,
            links: BTreeMap::new(),
        };
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
    }
}

#[test]
fn observation_domain_matches_v1_prefix() {
    assert_eq!(OBSERVATION_DOMAIN, b"id-sync/b23-route-observation/v1");
}
