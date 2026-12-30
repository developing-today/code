//! Property-based tests for `id_sync::federation::slices::b23_routing_state` (#10251, #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, Refusal, RouteObservation, RoutingMode,
    RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_state(
    scope: &str,
    signers: Vec<SignerAuthorization>,
    configured_peers: BTreeSet<String>,
    static_links: BTreeSet<(String, String)>,
    max_ttl: u64,
    revalidate_after: u64,
) -> RoutingState {
    let gate = IngestGate::new(
        signers,
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 100,
        },
    );
    let policy = RoutingPolicy {
        mode: RoutingMode::Dynamic,
        max_ttl,
        revalidate_after,
        configured_peers,
        static_links,
    };
    RoutingState::new(scope.to_owned(), gate, policy)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_malformed_rejection(
        observer in "[a-z][a-z0-9-]{1,10}",
        peer_1 in "[a-z][a-z0-9-]{1,10}",
        peer_2 in "[a-z][a-z0-9-]{1,10}",
        scope in "[a-z0-9._-]{1,16}",
        observed_at in 0u64..1_000_000u64,
        ttl in 1u64..100_000u64,
        status_1 in prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)],
        status_2 in prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)],
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(observer != peer_1 && observer != peer_2 && peer_1 != peer_2);
        let mut links = BTreeMap::new();
        links.insert(peer_1, status_1);
        links.insert(peer_2, status_2);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope,
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links,
        };
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at));
        prop_assert!(obs.is_expired(obs.expires_at));
        prop_assert_eq!(
            obs.reachable_count().saturating_add(obs.unreachable_count()),
            obs.links.len()
        );

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert_eq!(RouteObservation::decode(truncated), None);

        // Self-link is rejected by decode.
        let mut self_obs = obs;
        self_obs.links.insert(observer, LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn routing_state_ingest_validation_staleness_pruning_and_static_rollback(
        seed_a in any::<[u8; 32]>(),
        event_1 in any::<[u8; 32]>(),
        event_2 in any::<[u8; 32]>(),
        event_3 in any::<[u8; 32]>(),
        event_4 in any::<[u8; 32]>(),
        base_time in 100u64..10_000u64,
        ttl in 20u64..200u64,
        revalidate_after in 5u64..19u64,
    ) {
        prop_assume!(
            event_1 != event_2
                && event_1 != event_3
                && event_1 != event_4
                && event_2 != event_3
                && event_2 != event_4
                && event_3 != event_4
        );
        let key_a = SigningKey::from_bytes(&seed_a);
        let mut scopes = BTreeSet::new();
        scopes.insert(String::from("scope.route"));
        let auth_a = SignerAuthorization {
            identity: String::from("peer-a"),
            verifying_key: key_a.verifying_key().to_bytes(),
            scopes,
        };
        let mut configured = BTreeSet::new();
        configured.insert(String::from("peer-a"));
        configured.insert(String::from("peer-b"));
        let mut static_links = BTreeSet::new();
        static_links.insert((String::from("peer-a"), String::from("peer-static")));

        let mut state = make_state(
            "scope.route",
            vec![auth_a],
            configured,
            static_links.clone(),
            ttl.saturating_add(50),
            revalidate_after,
        );
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.scope(), "scope.route");

        // Exceeding max_ttl is refused with TtlTooLong.
        let too_long = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from("scope.route"),
            observed_at: base_time,
            expires_at: base_time.saturating_add(ttl).saturating_add(51),
            links: BTreeMap::new(),
        };
        let env_long = sign_envelope(&key_a, "peer-a", "scope.route", &too_long.encode(), event_1, base_time);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_long, base_time), Err(Refusal::TtlTooLong));

        // Valid observation is admitted.
        let mut links = BTreeMap::new();
        links.insert(String::from("peer-b"), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from("scope.route"),
            observed_at: base_time,
            expires_at: base_time.saturating_add(ttl),
            links,
        };
        let env_ok = sign_envelope(&key_a, "peer-a", "scope.route", &obs.encode(), event_2, base_time);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_ok, base_time), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation("peer-a"), Some(&obs));

        // Conflicting observation at the same observed_at is refused with Conflict.
        let mut alt_links = BTreeMap::new();
        alt_links.insert(String::from("peer-b"), LinkStatus::Unreachable);
        let obs_conflict = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from("scope.route"),
            observed_at: base_time,
            expires_at: base_time.saturating_add(ttl),
            links: alt_links,
        };
        let env_conflict = sign_envelope(&key_a, "peer-a", "scope.route", &obs_conflict.encode(), event_3, base_time);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_conflict, base_time), Err(Refusal::Conflict));

        // Older observation is refused with Superseded.
        let obs_old = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from("scope.route"),
            observed_at: base_time.saturating_sub(1),
            expires_at: base_time.saturating_add(ttl),
            links: BTreeMap::new(),
        };
        let env_old = sign_envelope(&key_a, "peer-a", "scope.route", &obs_old.encode(), event_4, base_time.saturating_sub(1));
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_old, base_time), Err(Refusal::Superseded));

        // Validation due before vs at revalidate_after.
        let due_early = state.validation_due(base_time);
        prop_assert!(!due_early.contains("peer-a"));
        prop_assert!(due_early.contains("peer-b"));
        let due_reval = state.validation_due(base_time.saturating_add(revalidate_after));
        prop_assert!(due_reval.contains("peer-a"));

        // Static mode switches topology to static_links and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert!(state.validation_due(base_time.saturating_add(ttl)).is_empty());
        prop_assert_eq!(state.topology(base_time).links, static_links);

        // Switching back to Dynamic after expiry reports stale observer and prunes cleanly.
        state.set_mode(RoutingMode::Dynamic);
        let expired_time = base_time.saturating_add(ttl);
        prop_assert_eq!(state.stale_observation_count(expired_time), 1);
        let stale_topo = state.topology(expired_time);
        prop_assert!(stale_topo.has_gaps());
        prop_assert!(stale_topo.stale_observers.contains("peer-a"));
        prop_assert_eq!(state.prune(expired_time), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn topology_changes_classifies_appeared_vanished_and_lost_sight(
        obs in "[a-z][a-z0-9]{1,6}",
        p_vanish in "[a-z][a-z0-9]{1,6}",
        p_lost in "[a-z][a-z0-9]{1,6}",
        p_appear in "[a-z][a-z0-9]{1,6}",
    ) {
        prop_assume!(
            obs != p_vanish
                && obs != p_lost
                && obs != p_appear
                && p_vanish != p_lost
                && p_vanish != p_appear
                && p_lost != p_appear
        );

        let mut before = PartialTopology::default();
        before.current_observers.insert(obs.clone());
        before.links.insert((obs.clone(), p_vanish.clone()));
        before.links.insert((obs.clone(), p_lost.clone()));

        // Comparing identical topologies yields an empty diff.
        prop_assert!(changes(&before, &before).is_empty());

        let mut after = PartialTopology::default();
        after.current_observers.insert(obs.clone());
        after.links.insert((obs.clone(), p_appear.clone()));
        after.down.insert((obs, p_vanish.clone()));

        let diff = changes(&before, &after);
        prop_assert!(!diff.is_empty());
        prop_assert!(diff.appeared.contains(&p_appear));
        prop_assert!(diff.vanished.contains(&p_vanish));
        prop_assert!(diff.lost_sight.contains(&p_lost));
        prop_assert!(!diff.vanished.contains(&p_lost));
        prop_assert!(!diff.lost_sight.contains(&p_vanish));
    }
}
