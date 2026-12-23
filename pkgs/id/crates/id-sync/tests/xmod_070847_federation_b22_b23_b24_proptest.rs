//! Property-based tests for federation slices B22 (`b22_loop_inform`),
//! B23 (`b23_routing_state`), and B24 (`b24_topology_probe`).
//!
//! Covers duplicate/loop notice invariants, canonical `RouteObservation`
//! serialization round-trips and malformed-input rejections, `RoutingState`
//! TTL/freshness/staleness transitions, and nonce-bound `Prober` round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, verify_notice,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal as RouteRefusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeError, Prober, respond,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn peer_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b22_duplicate_and_loop_notice_invariants(
        origin_seed in any::<[u8; 32]>(),
        peer_a_seed in any::<[u8; 32]>(),
        peer_b_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..16),
        issued_at in 1_000u64..100_000u64,
        ttl in 10u64..5_000u64,
        inform_duplicates in any::<bool>(),
    ) {
        prop_assume!(origin_seed != peer_a_seed && peer_a_seed != peer_b_seed && origin_seed != peer_b_seed);

        let origin_sk = signing_key(origin_seed);
        let peer_a_sk = signing_key(peer_a_seed);
        let peer_b_sk = signing_key(peer_b_seed);

        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        let now = issued_at + 1;

        let mut informer_a = LoopInformer::new(peer_a_sk.clone(), 16, 60);
        informer_a.set_inform_duplicates(inform_duplicates);

        // First direct arrival runs.
        prop_assert_eq!(informer_a.arrive(&query, &[], true, now), Arrival::Run);

        // Second direct arrival is an in-flight duplicate.
        match informer_a.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert!(completed.is_none());
                prop_assert_eq!(notice.is_some(), inform_duplicates);
                if let Some(mut n) = notice {
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert!(n.evidence.is_empty());
                    prop_assert!(verify_notice(&query, &n).is_ok());
                    n.signature[0] ^= 0xFF;
                    prop_assert_eq!(verify_notice(&query, &n), Err(NoticeError::BadSignature));
                }
            }
            other => prop_assert!(false, "expected DuplicateInFlight, got {other:?}"),
        }

        // Complete the request, then re-deliver: must report DuplicateCompleted with cached outcome.
        prop_assert!(informer_a.complete(&query, outcome).is_ok());
        match informer_a.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                prop_assert_eq!(notice.is_some(), inform_duplicates);
                if let Some(n) = notice {
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert!(verify_notice(&query, &n).is_ok());
                }
            }
            other => prop_assert!(false, "expected DuplicateCompleted, got {other:?}"),
        }

        // Loop back to peer A via peer B: origin -> A -> B -> A must always emit a verifiable Loop notice.
        let grant_a_to_b = RelayGrant::issue(
            &peer_a_sk,
            &query,
            None,
            peer_b_sk.verifying_key().to_bytes(),
            issued_at + ttl,
        );
        let grant_b_to_a = RelayGrant::issue(
            &peer_b_sk,
            &query,
            Some(&grant_a_to_b),
            peer_a_sk.verifying_key().to_bytes(),
            issued_at + ttl,
        );
        match informer_a.arrive(&query, &[grant_a_to_b, grant_b_to_a], false, now) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert!(verify_notice(&query, &notice).is_ok());
            }
            other => prop_assert!(false, "expected Loop, got {other:?}"),
        }
    }

    #[test]
    fn b23_route_observation_canonical_roundtrip_and_rejections(
        observer in peer_name_strategy(),
        scope in peer_name_strategy(),
        observed_at in 1u64..1_000_000u64,
        ttl in 1u64..10_000u64,
        raw_links in prop::collection::btree_map(
            peer_name_strategy(),
            prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)],
            0..8,
        ),
        trailing_byte in any::<u8>(),
    ) {
        let mut links = raw_links;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing bytes must fail closed.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix must fail closed.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0x01;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Self-link must fail closed on decode.
        let mut self_obs = obs;
        self_obs.links.insert(observer, LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn b23_routing_state_ttl_staleness_and_prune(
        obs_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000u64,
        ttl in 5u64..500u64,
    ) {
        let sk = signing_key(obs_seed);
        let scope = "scope-a".to_owned();
        let observer = "peer-obs".to_owned();
        let peer_target = "peer-target".to_owned();

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: observer.clone(),
                verifying_key: sk.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 10,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 500,
            revalidate_after: 100,
            configured_peers: BTreeSet::from([observer.clone(), peer_target.clone()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);

        // Observation exceeding max_ttl must be rejected.
        let mut too_long_id = event_id;
        too_long_id[0] ^= 0x55;
        let bad_obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at,
            expires_at: issued_at + 501,
            links: BTreeMap::from([(peer_target.clone(), LinkStatus::Reachable)]),
        };
        let bad_env = sign_envelope(&sk, &observer, &scope, &bad_obs.encode(), too_long_id, issued_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, issued_at),
            Err(RouteRefusal::TtlTooLong)
        );

        // Valid observation is admitted and contributes to live topology until expires_at.
        let good_obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at,
            expires_at: issued_at + ttl,
            links: BTreeMap::from([(peer_target.clone(), LinkStatus::Reachable)]),
        };
        let good_env = sign_envelope(&sk, &observer, &scope, &good_obs.encode(), event_id, issued_at);
        prop_assert!(state.ingest(IngressPath::Remote, &good_env, issued_at).is_ok());

        let before = state.topology(issued_at);
        prop_assert!(before.current_observers.contains(&observer));
        prop_assert!(before.reachable().contains(&peer_target));
        prop_assert!(before.stale_observers.is_empty());

        let after = state.topology(issued_at + ttl);
        prop_assert!(after.stale_observers.contains(&observer));
        let delta = changes(&before, &after);
        prop_assert!(delta.went_stale.contains(&observer));
        prop_assert!(!delta.is_empty());

        prop_assert_eq!(state.prune(issued_at + ttl), 1);
        prop_assert!(state.observation(&observer).is_none());
    }

    #[test]
    fn b24_prober_nonce_bound_roundtrip_and_disable(
        me_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..100_000u64,
        timeout in 5u64..500u64,
        ttl in 10u64..1_000u64,
    ) {
        prop_assume!(me_seed != peer_seed);
        let me_sk = signing_key(me_seed);
        let peer_sk = signing_key(peer_seed);
        let peers = BTreeMap::from([("peer-1".to_owned(), peer_sk.verifying_key())]);
        let config = ProbeConfig {
            interval: 30,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "node-me".to_owned(),
            me_sk.clone(),
            "scope-p".to_owned(),
            config,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("peer-1", nonce, now).unwrap();
        prop_assert!(prober.in_flight("peer-1"));

        let resp = respond(&peer_sk, "peer-1", &req, &me_sk.verifying_key(), now + 1).unwrap();

        // Tampered nonce fails closed without dropping in-flight state.
        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0xFF;
        prop_assert_eq!(prober.receive(&bad_nonce, now + 1), Err(ProbeError::WrongNonce));
        prop_assert!(prober.in_flight("peer-1"));

        // Honest response marks peer reachable and produces a valid B23 observation.
        prop_assert!(prober.receive(&resp, now + 1).is_ok());
        prop_assert!(!prober.in_flight("peer-1"));
        let obs = prober.observation(now + 1).unwrap();
        prop_assert_eq!(obs.links.get("peer-1"), Some(&LinkStatus::Reachable));
        prop_assert_eq!(RouteObservation::decode(&obs.encode()), Some(obs));

        // Disable clears evidence and in-flight state.
        prober.disable();
        prop_assert!(prober.observation(now + 1).is_none());
        prop_assert!(prober.due(now + 1_000).is_empty());
    }
}
