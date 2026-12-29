#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `federation::slices::b23_routing_state`
//! and `federation::slices::b21_result_dedup` (Run 54, Refs #4406).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn id32(seed: u64, tag: u8) -> [u8; 32] {
    let mut out = [tag; 32];
    out[..8].copy_from_slice(&seed.to_be_bytes());
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_b23_route_observation_encode_decode_roundtrip_and_tamper_rejection(
        observer in "[a-z]{2,8}",
        scope in "[a-z0-9-]{1,12}",
        observed_at in 0u64..1_000_000,
        ttl in 1u64..10_000,
        raw_links in prop::collection::btree_map("[a-z]{2,8}", arb_link_status(), 0..8),
        extra_byte in any::<u8>(),
    ) {
        let mut links = raw_links;
        links.remove(&observer);
        let expires_at = observed_at.saturating_add(ttl);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at));
        prop_assert!(obs.is_expired(expires_at));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Domain tamper must be rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);
    }

    #[test]
    fn prop_b23_routing_state_ingest_topology_validation_and_static_rollback(
        key_seed in 1u8..200,
        issued_at in 1_000u64..50_000,
        ttl in 10u64..100,
        max_ttl in 100u64..300,
        revalidate_after in 5u64..50,
        peer_b_up in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&[key_seed; 32]);
        let scope = "scope-main".to_owned();
        let observer = "peer-a".to_owned();

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: observer.clone(),
                verifying_key: sk.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 500,
                max_future_skew: 10,
            },
        );

        let mut configured = BTreeSet::new();
        configured.insert(observer.clone());
        configured.insert("peer-b".to_owned());
        configured.insert("peer-c".to_owned());

        let mut static_links = BTreeSet::new();
        static_links.insert(("peer-a".to_owned(), "peer-c".to_owned()));

        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after,
            configured_peers: configured,
            static_links: static_links.clone(),
        };

        let mut state = RoutingState::new(scope.clone(), gate, policy);
        let mut links = BTreeMap::new();
        links.insert(
            "peer-b".to_owned(),
            if peer_b_up {
                LinkStatus::Reachable
            } else {
                LinkStatus::Unreachable
            },
        );
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at,
            expires_at: issued_at + ttl,
            links,
        };
        let env = sign_envelope(
            &sk,
            &observer,
            &scope,
            &obs.encode(),
            id32(issued_at, 1),
            issued_at,
        );

        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, issued_at), Ok(()));
        prop_assert_eq!(state.held_observation_count(), 1);
        prop_assert_eq!(state.stale_observation_count(issued_at), 0);

        let topo_live = state.topology(issued_at);
        prop_assert!(topo_live.current_observers.contains(&observer));
        prop_assert!(topo_live.stale_observers.is_empty());
        prop_assert!(topo_live.unobserved.contains("peer-c"));
        prop_assert!(topo_live.has_gaps());
        prop_assert!(changes(&topo_live, &topo_live).is_empty());

        // TTL too long must be refused with Refusal::TtlTooLong.
        let bad_obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at + 1,
            expires_at: issued_at + 1 + max_ttl + 1,
            links: BTreeMap::new(),
        };
        let bad_env = sign_envelope(
            &sk,
            &observer,
            &scope,
            &bad_obs.encode(),
            id32(issued_at + 1, 2),
            issued_at + 1,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, issued_at + 1),
            Err(Refusal::TtlTooLong)
        );

        // At expiry, observer moves from current to stale.
        let topo_stale = state.topology(issued_at + ttl);
        prop_assert!(topo_stale.current_observers.is_empty());
        prop_assert!(topo_stale.stale_observers.contains(&observer));
        let delta = changes(&topo_live, &topo_stale);
        prop_assert!(delta.went_stale.contains(&observer));

        // Static rollback serves static_links and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        prop_assert_eq!(state.topology(issued_at).links, static_links);
        prop_assert!(state.validation_due(issued_at + ttl).is_empty());

        // Pruning at expiry drops the expired observation.
        prop_assert_eq!(state.prune(issued_at + ttl), 1);
        prop_assert_eq!(state.held_observation_count(), 0);
    }

    #[test]
    fn prop_b21_result_set_dedup_order_independence_and_conflict_rejection(
        r1 in any::<u64>(),
        r2 in any::<u64>(),
        body1 in any::<u64>(),
        body2 in any::<u64>(),
        p1 in 1u64..100,
        p2 in 101u64..200,
        proof1 in prop::collection::vec(any::<u8>(), 0..32),
        proof2 in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let rid1 = id32(r1, 0x10);
        let rid2 = id32(r2.wrapping_add(1), 0x20);
        let d1 = id32(body1, 0x30);
        let d1_conflict = id32(body1.wrapping_add(1), 0x31);
        let d2 = id32(body2, 0x40);
        let peer1 = id32(p1, 0x50);
        let peer2 = id32(p2, 0x60);

        let mut set_a = ResultSet::new();
        prop_assert_eq!(set_a.register(rid1, d1, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set_a.register(rid1, d1, peer2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(set_a.register(rid1, d1_conflict, peer2, proof2.clone()), Registration::ConflictingBody);
        prop_assert_eq!(set_a.register(rid2, d2, peer1, proof1.clone()), Registration::New);

        // Register in reverse order; digest must be identical.
        let mut set_b = ResultSet::new();
        prop_assert_eq!(set_b.register(rid2, d2, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set_b.register(rid1, d1, peer2, proof2.clone()), Registration::New);
        prop_assert_eq!(set_b.register(rid1, d1, peer1, proof1.clone()), Registration::Merged);

        prop_assert_eq!(set_a.digest(), set_b.digest());
        prop_assert_eq!(set_a.len(), 2);
        prop_assert_eq!(set_a.total_provenance_count(), 3);

        let entry1 = set_a.get(&rid1).unwrap();
        prop_assert_eq!(entry1.provenance_count(), 2);
        prop_assert!(entry1.has_responder(&peer1));
        prop_assert!(entry1.has_responder(&peer2));
        let expected_len = 32 + 32 + 4 + (32 + 4 + proof1.len()) + (32 + 4 + proof2.len());
        prop_assert_eq!(entry1.canonical_bytes().len(), expected_len);
    }

    #[test]
    fn prop_b21_request_coordinator_lifecycle_eviction_and_reauthorization(
        req_seed in any::<u64>(),
        res_seed in any::<u64>(),
        other_res_seed in any::<u64>(),
        now in 100u64..50_000,
        ttl in 10u64..1_000,
        peer_seed in 1u64..500,
        allow_peer in any::<bool>(),
    ) {
        let req = id32(req_seed, 0x01);
        let res = id32(res_seed, 0x02);
        let wrong_res = id32(other_res_seed.wrapping_add(1), 0x03);
        let expires_at = now + ttl;

        let mut coord = RequestCoordinator::new(1);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 1);

        // Unknown work cannot complete.
        prop_assert_eq!(coord.complete(req, res, ResultSet::new()), Err(DedupError::UnknownWork));

        let first = coord.observe(req, res, expires_at, now);
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(first, ShortCircuit::NewWork { reservation: res });
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Second request attaches and reuses original reservation.
        let dup = coord.observe(req, wrong_res, expires_at, now + 1);
        prop_assert!(!dup.requires_execution());
        prop_assert!(dup.is_short_circuited());
        prop_assert_eq!(dup, ShortCircuit::Attached { reservation: res, attachments: 1 });

        // Different live request hits LedgerFull at capacity 1.
        let req2 = id32(req_seed.wrapping_add(1), 0x09);
        prop_assert_eq!(coord.observe(req2, wrong_res, expires_at, now + 1), ShortCircuit::LedgerFull);

        // Wrong reservation on complete is rejected.
        prop_assert_eq!(
            coord.complete(req, wrong_res, ResultSet::new()),
            Err(DedupError::ReservationMismatch)
        );

        let peer = id32(peer_seed, 0x77);
        let mut results = ResultSet::new();
        results.register(id32(1, 0xaa), id32(2, 0xbb), peer, vec![1, 2, 3]);
        prop_assert_eq!(coord.complete(req, res, results.clone()), Ok(()));
        // Idempotent completion with identical set succeeds.
        prop_assert_eq!(coord.complete(req, res, results.clone()), Ok(()));
        // Conflicting outcome is rejected.
        prop_assert_eq!(
            coord.complete(req, res, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.completed_count(), 1);

        // Cached hit + reauthorization gate.
        let cached = coord.observe(req, wrong_res, expires_at, now + 2);
        prop_assert!(cached.is_short_circuited());
        prop_assert_eq!(reauthorize(&results, |p| allow_peer && *p == peer), allow_peer);
        let gated = cached.reauthorized(|p| allow_peer && *p == peer);
        if allow_peer {
            prop_assert_eq!(gated, ShortCircuit::Cached { results });
        } else {
            prop_assert_eq!(gated, ShortCircuit::ReauthorizationDenied);
        }

        // Eviction preserves reservation and never reruns.
        prop_assert!(coord.evict_results(&req, now + 3));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, wrong_res, expires_at, now + 4),
            ShortCircuit::ResultEvicted { reservation: res }
        );

        // Past expiry returns Expired and prune removes it.
        prop_assert_eq!(coord.observe(req, res, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
