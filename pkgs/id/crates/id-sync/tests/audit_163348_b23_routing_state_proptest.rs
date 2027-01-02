//! Property-based audit tests for [`id_sync::federation::slices::b23_routing_state`].
//!
//! Verifies canonical `RouteObservation` encode/decode round-trips and malformed
//! input rejection, `RoutingState::ingest` policy and freshness refusal paths,
//! `Dynamic` vs `Static` topology and `validation_due` invariants, `prune`
//! idempotence, and `changes(before, after)` algebraic partitioning.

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

fn peer_id_strategy() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        String::from("peer-a"),
        String::from("peer-b"),
        String::from("peer-c"),
        String::from("peer-d"),
        String::from("peer-e"),
        String::from("peer-f"),
    ])
}

fn link_status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn observation_strategy() -> impl Strategy<Value = RouteObservation> {
    (
        peer_id_strategy(),
        prop::sample::select(vec![String::from("scope-1"), String::from("scope-2")]),
        0_u64..100_000,
        0_u64..100_000,
        prop::collection::btree_map(peer_id_strategy(), link_status_strategy(), 0..=5),
    )
        .prop_map(|(observer, scope, observed_at, expires_at, mut links)| {
            links.remove(&observer);
            RouteObservation {
                observer,
                scope,
                observed_at,
                expires_at,
                links,
            }
        })
}

fn partial_topology_strategy() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((peer_id_strategy(), peer_id_strategy()), 0..=6),
        prop::collection::btree_set((peer_id_strategy(), peer_id_strategy()), 0..=6),
        prop::collection::btree_set(peer_id_strategy(), 0..=5),
        prop::collection::btree_set(peer_id_strategy(), 0..=5),
        prop::collection::btree_set(peer_id_strategy(), 0..=5),
    )
        .prop_map(
            |(links, down, current_observers, stale_observers, unobserved)| PartialTopology {
                links,
                down,
                current_observers,
                stale_observers,
                unobserved,
            },
        )
}

fn make_state(
    signing_key: &SigningKey,
    signer: &str,
    scope: &str,
    extra_scope: Option<&str>,
    policy: RoutingPolicy,
) -> RoutingState {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    if let Some(other) = extra_scope {
        scopes.insert(other.to_owned());
    }
    let gate = IngestGate::new(
        vec![SignerAuthorization {
            identity: signer.to_owned(),
            verifying_key: signing_key.verifying_key().to_bytes(),
            scopes,
        }],
        FreshnessWindow {
            max_age: 10_000,
            max_future_skew: 10_000,
        },
    );
    RoutingState::new(scope.to_owned(), gate, policy)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]

    /// Canonical `RouteObservation::encode` / `decode` round-trips identically
    /// and matches `ttl`, `is_expired`, and `reachable_count`/`unreachable_count`.
    #[test]
    fn route_observation_encode_decode_roundtrip_and_counters(
        obs in observation_strategy(),
        now in 0_u64..150_000,
    ) {
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));
        prop_assert_eq!(
            obs.reachable_count() + obs.unreachable_count(),
            obs.links.len(),
        );
        prop_assert_eq!(obs.ttl(), obs.expires_at.saturating_sub(obs.observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= obs.expires_at);
    }

    /// `RouteObservation::decode` rejects trailing bytes, truncations, domain
    /// corruption, self-links, and empty observer identifiers.
    #[test]
    fn route_observation_decode_rejects_malformed_inputs(
        obs in observation_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        trunc_seed in any::<usize>(),
        domain_idx_seed in any::<usize>(),
        self_status in link_status_strategy(),
    ) {
        let encoded = obs.encode();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        let cut = trunc_seed % encoded.len();
        if let Some(prefix) = encoded.get(..cut) {
            prop_assert_eq!(RouteObservation::decode(prefix), None);
        }

        let mut bad_domain = encoded;
        let dom_idx = domain_idx_seed % OBSERVATION_DOMAIN.len();
        if let Some(slot) = bad_domain.get_mut(dom_idx) {
            *slot ^= 0xFF;
        }
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        let mut self_linked = obs.clone();
        self_linked.links.insert(self_linked.observer.clone(), self_status);
        prop_assert_eq!(RouteObservation::decode(&self_linked.encode()), None);

        let mut empty_obs = obs;
        empty_obs.observer.clear();
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    /// `RoutingState::ingest` enforces `BadExpiry`, `TtlTooLong`, `TimeMismatch`,
    /// `ObserverMismatch`, `ScopeMismatch`, and accepts valid signed observations.
    #[test]
    fn ingest_enforces_validation_refusals_and_accepts_valid(
        key_seed in any::<[u8; 32]>(),
        observed_at in 100_u64..10_000,
        max_ttl in 10_u64..500,
        valid_ttl_offset in 1_u64..=10,
        extra_ttl in 1_u64..100,
        time_skew in 1_u64..50,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let scope = "scope-main";
        let other_scope = "scope-other";
        let mut state = make_state(
            &signing_key,
            "peer-a",
            scope,
            Some(other_scope),
            RoutingPolicy {
                mode: RoutingMode::Dynamic,
                max_ttl,
                revalidate_after: 60,
                configured_peers: BTreeSet::from([String::from("peer-a"), String::from("peer-b")]),
                static_links: BTreeSet::new(),
            },
        );
        prop_assert_eq!(state.scope(), scope);
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);

        let valid_ttl = valid_ttl_offset.min(max_ttl);
        let mut base_obs = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at,
            expires_at: observed_at.saturating_add(valid_ttl),
            links: BTreeMap::from([(String::from("peer-b"), LinkStatus::Reachable)]),
        };

        // 1. BadExpiry (expires_at == observed_at)
        let mut bad_expiry = base_obs.clone();
        bad_expiry.expires_at = observed_at;
        let env_bad_exp = sign_envelope(&signing_key, "peer-a", scope, &bad_expiry.encode(), [1_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_bad_exp, observed_at), Err(Refusal::BadExpiry));

        // 2. TtlTooLong
        let mut too_long = base_obs.clone();
        too_long.expires_at = observed_at.saturating_add(max_ttl).saturating_add(extra_ttl);
        let env_too_long = sign_envelope(&signing_key, "peer-a", scope, &too_long.encode(), [2_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_too_long, observed_at), Err(Refusal::TtlTooLong));

        // 3. TimeMismatch
        let mut time_mismatch = base_obs.clone();
        time_mismatch.observed_at = observed_at.saturating_sub(time_skew);
        let env_time = sign_envelope(&signing_key, "peer-a", scope, &time_mismatch.encode(), [3_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_time, observed_at), Err(Refusal::TimeMismatch));

        // 4. ObserverMismatch
        let mut wrong_obs = base_obs.clone();
        wrong_obs.observer = String::from("peer-c");
        let env_obs = sign_envelope(&signing_key, "peer-a", scope, &wrong_obs.encode(), [4_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_obs, observed_at), Err(Refusal::ObserverMismatch));

        // 5. ScopeMismatch (envelope authorized on other_scope, state owns scope)
        let mut wrong_scope = base_obs.clone();
        wrong_scope.scope = String::from(other_scope);
        let env_scope = sign_envelope(&signing_key, "peer-a", other_scope, &wrong_scope.encode(), [5_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_scope, observed_at), Err(Refusal::ScopeMismatch));

        // 6. Valid observation succeeds
        let env_ok = sign_envelope(&signing_key, "peer-a", scope, &base_obs.encode(), [6_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env_ok, observed_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.observation("peer-a"), Some(&base_obs));

        // Ensure mutating local copy did not affect held state
        base_obs.links.clear();
        prop_assert_eq!(state.observation("peer-a").map(|o| o.links.len()), Some(1));
    }

    /// Newer observations replace older ones; older or identical observations
    /// return `Superseded`, and different observations at the same timestamp
    /// return `Conflict`.
    #[test]
    fn ingest_ordering_supersedes_and_detects_same_time_conflict(
        key_seed in any::<[u8; 32]>(),
        t_mid in 500_u64..5_000,
        dt_back in 1_u64..100,
        dt_fwd in 1_u64..100,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let scope = "scope-order";
        let mut state = make_state(
            &signing_key,
            "peer-a",
            scope,
            None,
            RoutingPolicy {
                mode: RoutingMode::Dynamic,
                max_ttl: 1_000,
                revalidate_after: 60,
                configured_peers: BTreeSet::from([String::from("peer-a")]),
                static_links: BTreeSet::new(),
            },
        );

        let obs_mid = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at: t_mid,
            expires_at: t_mid + 200,
            links: BTreeMap::from([(String::from("peer-b"), LinkStatus::Reachable)]),
        };
        let env_mid = sign_envelope(&signing_key, "peer-a", scope, &obs_mid.encode(), [10_u8; 32], t_mid);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_mid, t_mid), Ok(()));

        // Older observation -> Superseded
        let t_old = t_mid - dt_back;
        let obs_old = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at: t_old,
            expires_at: t_old + 200,
            links: BTreeMap::new(),
        };
        let env_old = sign_envelope(&signing_key, "peer-a", scope, &obs_old.encode(), [11_u8; 32], t_old);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_old, t_mid), Err(Refusal::Superseded));

        // Exact duplicate payload at same time with new event_id -> Superseded
        let env_dup = sign_envelope(&signing_key, "peer-a", scope, &obs_mid.encode(), [12_u8; 32], t_mid);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_dup, t_mid), Err(Refusal::Superseded));

        // Different payload at same time -> Conflict
        let obs_conflict = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at: t_mid,
            expires_at: t_mid + 200,
            links: BTreeMap::from([(String::from("peer-b"), LinkStatus::Unreachable)]),
        };
        let env_conflict = sign_envelope(&signing_key, "peer-a", scope, &obs_conflict.encode(), [13_u8; 32], t_mid);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_conflict, t_mid), Err(Refusal::Conflict));

        // Strictly newer observation -> Ok and replaces held observation
        let t_new = t_mid + dt_fwd;
        let obs_new = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at: t_new,
            expires_at: t_new + 200,
            links: BTreeMap::from([(String::from("peer-c"), LinkStatus::Reachable)]),
        };
        let env_new = sign_envelope(&signing_key, "peer-a", scope, &obs_new.encode(), [14_u8; 32], t_new);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_new, t_new), Ok(()));
        prop_assert_eq!(state.observation("peer-a"), Some(&obs_new));
    }

    /// `RoutingMode::Static` uses static links and validates nothing; in `Dynamic`
    /// mode, expiry marks observers stale, triggers `validation_due`, and `prune`
    /// removes expired observations idempotently.
    #[test]
    fn topology_static_mode_validation_due_and_prune_invariants(
        key_seed in any::<[u8; 32]>(),
        observed_at in 100_u64..5_000,
        ttl in 20_u64..500,
        revalidate_after in 5_u64..300,
        probe_offset in 0_u64..600,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let scope = "scope-topo";
        let static_links = BTreeSet::from([(String::from("peer-a"), String::from("peer-s"))]);
        let configured = BTreeSet::from([String::from("peer-a"), String::from("peer-missing")]);

        let mut state = make_state(
            &signing_key,
            "peer-a",
            scope,
            None,
            RoutingPolicy {
                mode: RoutingMode::Dynamic,
                max_ttl: 1_000,
                revalidate_after,
                configured_peers: configured,
                static_links: static_links.clone(),
            },
        );

        let expires_at = observed_at + ttl;
        let obs = RouteObservation {
            observer: String::from("peer-a"),
            scope: String::from(scope),
            observed_at,
            expires_at,
            links: BTreeMap::from([(String::from("peer-b"), LinkStatus::Reachable)]),
        };
        let env = sign_envelope(&signing_key, "peer-a", scope, &obs.encode(), [20_u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Internal, &env, observed_at), Ok(()));

        let now = observed_at + probe_offset;
        let due = state.validation_due(now);
        prop_assert!(due.contains("peer-missing"));
        let expected_a_due = now >= expires_at || now >= observed_at.saturating_add(revalidate_after);
        prop_assert_eq!(due.contains("peer-a"), expected_a_due);

        let dyn_topo = state.topology(now);
        prop_assert!(dyn_topo.unobserved.contains("peer-missing"));
        prop_assert!(dyn_topo.has_gaps());
        if now < expires_at {
            prop_assert!(dyn_topo.current_observers.contains("peer-a"));
            prop_assert!(!dyn_topo.stale_observers.contains("peer-a"));
            prop_assert_eq!(state.stale_observation_count(now), 0);
        } else {
            prop_assert!(!dyn_topo.current_observers.contains("peer-a"));
            prop_assert!(dyn_topo.stale_observers.contains("peer-a"));
            prop_assert_eq!(state.stale_observation_count(now), 1);
        }

        // Static mode rollback ignores dynamic observations and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert_eq!(&static_topo.links, &static_links);
        prop_assert!(static_topo.current_observers.is_empty());
        prop_assert!(static_topo.stale_observers.is_empty());
        prop_assert!(state.validation_due(now).is_empty());

        // Prune at expiry removes the held observation once and is then idempotent.
        prop_assert_eq!(state.prune(expires_at.saturating_sub(1)), 0);
        prop_assert_eq!(state.prune(expires_at), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
        prop_assert_eq!(state.prune(expires_at), 0);
    }

    /// `changes(before, after)` is empty for identical topologies and partitions
    /// departed peers cleanly into `vanished` (reported down) vs `lost_sight`.
    #[test]
    fn changes_algebraic_invariants_and_departed_peer_partition(
        before in partial_topology_strategy(),
        after in partial_topology_strategy(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());
        prop_assert!(changes(&after, &after).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        // vanished and lost_sight are disjoint and partition (up_before \ up_after).
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let departed_union: BTreeSet<String> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        let expected_departed: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        prop_assert_eq!(&departed_union, &expected_departed);

        let reported_down: BTreeSet<&String> = after.down.iter().map(|(_, p)| p).collect();
        for peer in &diff.vanished {
            prop_assert!(reported_down.contains(peer));
        }
        for peer in &diff.lost_sight {
            prop_assert!(!reported_down.contains(peer));
        }

        // links_added and links_lost are disjoint symmetric difference halves.
        prop_assert!(diff.links_added.is_disjoint(&diff.links_lost));
        prop_assert_eq!(
            &diff.links_added,
            &after.links.difference(&before.links).cloned().collect::<BTreeSet<_>>(),
        );
        prop_assert_eq!(
            &diff.links_lost,
            &before.links.difference(&after.links).cloned().collect::<BTreeSet<_>>(),
        );
    }
}
