//! Property-based tests for `id_sync::federation::slices::b23_routing_state`
//! (`RouteObservation` canonical codec, `RoutingState` ingest/freshness/expiry/
//! static rollback, and `PartialTopology` / `changes` set-algebra invariants).
//!
//! Producer batch: Run 154 (`id-sync-audit-143453-b23-routing-state-v1`,
//! seed `32bba820bc6be4a6`).
//! Refs #10251.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    Link, LinkStatus, PartialTopology, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = String> {
    "[a-z]{1,6}-[0-9]{1,3}"
}

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_observation() -> impl Strategy<Value = RouteObservation> {
    (
        arb_peer_id(),
        "[a-z0-9\-]{1,12}",
        0u64..=10_000u64,
        1u64..=5_000u64,
        prop::collection::btree_map(arb_peer_id(), arb_status(), 0..=8),
    )
        .prop_map(|(observer, scope, observed_at, ttl, mut links)| {
            links.remove(&observer);
            RouteObservation {
                observer,
                scope,
                observed_at,
                expires_at: observed_at.saturating_add(ttl),
                links,
            }
        })
}

fn arb_topology() -> impl Strategy<Value = PartialTopology> {
    // Strategies are not Clone in this proptest version; build the pair twice.
    let link_strat = || (arb_peer_id(), arb_peer_id());
    (
        prop::collection::btree_set(link_strat(), 0..=8),
        prop::collection::btree_set(link_strat(), 0..=8),
        prop::collection::btree_set(arb_peer_id(), 0..=6),
        prop::collection::btree_set(arb_peer_id(), 0..=6),
        prop::collection::btree_set(arb_peer_id(), 0..=6),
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

fn build_state(
    scope: &str,
    signers: Vec<(&str, &SigningKey)>,
    max_ttl: u64,
    revalidate_after: u64,
    configured_peers: BTreeSet<String>,
    static_links: BTreeSet<Link>,
) -> RoutingState {
    let auths = signers
        .into_iter()
        .map(|(id, key)| SignerAuthorization {
            identity: id.to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from([scope.to_owned()]),
        })
        .collect();
    let gate = IngestGate::new(
        auths,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_observation_canonical_codec_roundtrip_and_rejects_malformed(
        obs in arb_observation(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
        prop_assert_eq!(obs.ttl(), obs.expires_at.saturating_sub(obs.observed_at));

        // Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix is rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Self-link is rejected by decode.
        let mut self_linked = obs.clone();
        self_linked
            .links
            .insert(self_linked.observer.clone(), LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_linked.encode()), None);

        // Empty observer is rejected by decode.
        let mut empty_obs = obs;
        empty_obs.observer.clear();
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    #[test]
    fn routing_state_ingest_enforces_binding_ttl_superseding_and_conflict(
        key_seed in prop::array::uniform32(any::<u8>()),
        max_ttl in 20u64..=500u64,
        observed_at in 100u64..=2_000u64,
        ttl in 1u64..=20u64,
        newer_delta in 1u64..=50u64,
    ) {
        let scope = "fleet-scope";
        let observer = "peer-a";
        let key = SigningKey::from_bytes(&key_seed);
        let mut state = build_state(
            scope,
            vec![(observer, &key)],
            max_ttl,
            10,
            BTreeSet::from([observer.to_owned(), "peer-b".to_owned()]),
            BTreeSet::new(),
        );

        let valid_obs = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: BTreeMap::from([("peer-b".to_owned(), LinkStatus::Reachable)]),
        };

        // BadExpiry: expires_at <= observed_at.
        let mut bad_exp = valid_obs.clone();
        bad_exp.expires_at = observed_at;
        let env_bad_exp = sign_envelope(&key, observer, scope, &bad_exp.encode(), [1u8; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_bad_exp, observed_at),
            Err(Refusal::BadExpiry),
        );

        // TtlTooLong: expires_at - observed_at > max_ttl.
        let mut long_ttl = valid_obs.clone();
        long_ttl.expires_at = observed_at + max_ttl + 1;
        let env_long = sign_envelope(&key, observer, scope, &long_ttl.encode(), [2u8; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_long, observed_at),
            Err(Refusal::TtlTooLong),
        );

        // ObserverMismatch: observation names a different observer than signer.
        let mut wrong_obs = valid_obs.clone();
        wrong_obs.observer = "peer-z".to_owned();
        let env_wrong = sign_envelope(&key, observer, scope, &wrong_obs.encode(), [3u8; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_wrong, observed_at),
            Err(Refusal::ObserverMismatch),
        );

        // TimeMismatch: observed_at != envelope.issued_at.
        let env_time = sign_envelope(&key, observer, scope, &valid_obs.encode(), [4u8; 32], observed_at + 1);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_time, observed_at + 1),
            Err(Refusal::TimeMismatch),
        );

        // Valid ingest succeeds.
        let env_ok = sign_envelope(&key, observer, scope, &valid_obs.encode(), [5u8; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_ok, observed_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);

        // Same observed_at with conflicting links -> Conflict.
        let mut conflict_obs = valid_obs.clone();
        conflict_obs
            .links
            .insert("peer-b".to_owned(), LinkStatus::Unreachable);
        let env_conflict =
            sign_envelope(&key, observer, scope, &conflict_obs.encode(), [6u8; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_conflict, observed_at),
            Err(Refusal::Conflict),
        );

        // Newer observation supersedes older.
        let newer_time = observed_at + newer_delta;
        let newer_obs = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at: newer_time,
            expires_at: newer_time + ttl,
            links: BTreeMap::from([("peer-b".to_owned(), LinkStatus::Unreachable)]),
        };
        let env_newer =
            sign_envelope(&key, observer, scope, &newer_obs.encode(), [7u8; 32], newer_time);
        prop_assert_eq!(state.ingest(IngressPath::Local, &env_newer, newer_time), Ok(()));

        // Older observation is rejected as Superseded.
        let env_older = sign_envelope(&key, observer, scope, &valid_obs.encode(), [8u8; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Local, &env_older, newer_time),
            Err(Refusal::Superseded),
        );
    }

    #[test]
    fn routing_state_expiry_validation_due_static_rollback_and_prune(
        key_seed in prop::array::uniform32(any::<u8>()),
        observed_at in 100u64..=1_000u64,
        ttl in 20u64..=200u64,
        revalidate_after in 1u64..=19u64,
    ) {
        let scope = "s1";
        let observer = "obs-1";
        let key = SigningKey::from_bytes(&key_seed);
        let static_link = ("static-a".to_owned(), "static-b".to_owned());
        let mut state = build_state(
            scope,
            vec![(observer, &key)],
            500,
            revalidate_after,
            BTreeSet::from([observer.to_owned(), "peer-missing".to_owned()]),
            BTreeSet::from([static_link.clone()]),
        );

        let obs = RouteObservation {
            observer: observer.to_owned(),
            scope: scope.to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: BTreeMap::from([("peer-x".to_owned(), LinkStatus::Reachable)]),
        };
        let env = sign_envelope(&key, observer, scope, &obs.encode(), [9u8; 32], observed_at);
        state.ingest(IngressPath::Remote, &env, observed_at).unwrap();

        // While fresh and before revalidate_after: observer is not due, missing peer is due.
        let due_early = state.validation_due(observed_at + revalidate_after - 1);
        prop_assert!(!due_early.contains(observer));
        prop_assert!(due_early.contains("peer-missing"));

        // At observed_at + revalidate_after: observer becomes due even before expiry.
        let due_reval = state.validation_due(observed_at + revalidate_after);
        prop_assert!(due_reval.contains(observer));

        // At expiry: observer moves to stale_observers in Dynamic topology.
        let expired_now = observed_at + ttl;
        let topo = state.topology(expired_now);
        prop_assert!(topo.stale_observers.contains(observer));
        prop_assert!(!topo.current_observers.contains(observer));
        prop_assert_eq!(state.stale_observation_count(expired_now), 1);

        // Static mode rollback exposes static_links and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(expired_now);
        prop_assert_eq!(static_topo.links, BTreeSet::from([static_link]));
        prop_assert!(state.validation_due(expired_now).is_empty());

        // Pruning drops expired observations even in Static mode.
        prop_assert_eq!(state.prune(expired_now), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn topology_changes_satisfy_exact_set_algebra_and_reflexivity(
        before in arb_topology(),
        after in arb_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();
        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        let expected_gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();

        prop_assert_eq!(&diff.appeared, &expected_appeared);
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let gone_union: BTreeSet<String> =
            diff.vanished.union(&diff.lost_sight).cloned().collect();
        prop_assert_eq!(gone_union, expected_gone);

        let expected_added: BTreeSet<Link> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<Link> = before.links.difference(&after.links).cloned().collect();
        prop_assert_eq!(diff.links_added, expected_added);
        prop_assert_eq!(diff.links_lost, expected_lost);

        let expected_stale: BTreeSet<String> = after
            .stale_observers
            .difference(&before.stale_observers)
            .cloned()
            .collect();
        prop_assert_eq!(diff.went_stale, expected_stale);
    }
}
