#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for federation slices B21 (`b21_result_dedup`),
//! B22 (`b22_loop_inform`), and B23 (`b23_routing_state`).
//!
//! Run 15 (`2026-12-22T21:03:14Z`), Refs #10210, #10230, #10251.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeError, NoticeKind, verify_notice,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_query(origin_seed: u8, nonce_seed: u8, issued_at: u64, ttl: u64) -> OriginQuery {
    let key = signing_key(origin_seed);
    let binding = QueryBinding {
        query_digest: [nonce_seed.wrapping_add(1); 32],
        scope: b"scope/alpha".to_vec(),
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops: 4,
    };
    OriginQuery::sign(&key, [nonce_seed; 32], binding)
}

proptest! {
    #[test]
    fn b21_result_set_is_permutation_invariant_and_refuses_body_conflicts(
        items in prop::collection::vec((any::<u8>(), any::<u8>(), any::<u8>(), prop::collection::vec(any::<u8>(), 0..16)), 1..12),
        conflict_byte in any::<u8>(),
    ) {
        // Group by result_id with a single canonical body_digest per result_id.
        let mut canonical_bodies: BTreeMap<[u8; 32], [u8; 32]> = BTreeMap::new();
        let mut records = Vec::new();
        for (id_b, body_b, resp_b, proof) in items {
            let rid = [id_b; 32];
            let body = *canonical_bodies.entry(rid).or_insert([body_b; 32]);
            let resp = [resp_b; 32];
            records.push((rid, body, resp, proof));
        }

        // Deduplicate per (rid, resp) keeping first proof to compare forward vs reversed order
        // when distinct responders attest the same result.
        let mut unique_pairs: BTreeMap<([u8; 32], [u8; 32]), ([u8; 32], Vec<u8>)> = BTreeMap::new();
        for (rid, body, resp, proof) in &records {
            unique_pairs.entry((*rid, *resp)).or_insert((*body, proof.clone()));
        }
        let ordered: Vec<_> = unique_pairs.into_iter().collect();

        let mut fwd = ResultSet::new();
        for ((rid, resp), (body, proof)) in &ordered {
            let reg = fwd.register(*rid, *body, *resp, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        let mut rev = ResultSet::new();
        for ((rid, resp), (body, proof)) in ordered.iter().rev() {
            let reg = rev.register(*rid, *body, *resp, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.digest(), rev.digest());
        prop_assert_eq!(fwd.is_empty(), false);

        // Offering a conflicting body digest under an existing result_id must be refused
        // without mutating the digest.
        let before_digest = fwd.digest();
        let ((first_rid, first_resp), (first_body, _)) = &ordered[0];
        let mut bad_body = *first_body;
        bad_body[0] = bad_body[0].wrapping_add(if conflict_byte == 0 { 1 } else { conflict_byte });
        let reg = fwd.register(*first_rid, bad_body, *first_resp, vec![9, 9]);
        prop_assert_eq!(reg, Registration::ConflictingBody);
        prop_assert_eq!(fwd.digest(), before_digest);
    }

    #[test]
    fn b21_coordinator_lifecycle_eviction_and_reauthorization(
        req_seed in any::<u8>(),
        res_seed in any::<u8>(),
        other_res_seed in any::<u8>(),
        resp_a in any::<u8>(),
        resp_b in any::<u8>(),
        base_now in 1_000u64..100_000u64,
        ttl in 10u64..1_000u64,
        dup_count in 1u32..6u32,
    ) {
        prop_assume!(res_seed != other_res_seed);
        prop_assume!(resp_a != resp_b);
        let req = [req_seed; 32];
        let res = [res_seed; 32];
        let other_res = [other_res_seed; 32];
        let expires_at = base_now + ttl;

        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(coord.observe(req, res, expires_at, base_now), ShortCircuit::NewWork { reservation: res });

        for i in 1..=dup_count {
            prop_assert_eq!(
                coord.observe(req, other_res, expires_at, base_now + 1),
                ShortCircuit::Attached {
                    reservation: res,
                    attachments: i,
                }
            );
        }

        let mut results = ResultSet::new();
        results.register([1; 32], [2; 32], [resp_a; 32], vec![1, 2]);
        results.register([1; 32], [2; 32], [resp_b; 32], vec![3, 4]);

        // Wrong reservation is refused.
        prop_assert_eq!(
            coord.complete(req, other_res, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        // Correct reservation completes idempotently.
        prop_assert_eq!(coord.complete(req, res, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, res, results.clone()), Ok(()));

        // Cached release respects reauthorization policy.
        let cached = coord.observe(req, other_res, expires_at, base_now + 2);
        prop_assert!(reauthorize(&results, |_| true));
        prop_assert!(!reauthorize(&results, |p| *p != [resp_b; 32]));
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results: results.clone() }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != [resp_b; 32]),
            ShortCircuit::ReauthorizationDenied
        );

        // Eviction reports ResultEvicted without rerunning, until expiry.
        prop_assert!(coord.evict_results(&req, base_now + 3));
        prop_assert_eq!(
            coord.observe(req, other_res, expires_at, base_now + 4),
            ShortCircuit::ResultEvicted { reservation: res }
        );
        prop_assert_eq!(
            coord.observe(req, other_res, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn b22_loop_informer_duplicates_rollback_and_signed_loop_evidence(
        origin_seed in 1u8..50u8,
        local_seed in 51u8..100u8,
        relay_seed in 101u8..150u8,
        nonce_seed in any::<u8>(),
        outcome_seed in any::<u8>(),
        issued_at in 1_000u64..50_000u64,
        ttl in 60u64..3_600u64,
    ) {
        let query = make_query(origin_seed, nonce_seed, issued_at, ttl);
        let local_key = signing_key(local_seed);
        let relay_key = signing_key(relay_seed);
        let now = issued_at + 10;

        let mut informer = LoopInformer::new(local_key.clone(), 8, 60);
        let local_peer = informer.peer();

        // First direct arrival runs.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        // In-flight duplicate produces a verifiable DuplicateInFlight notice.
        match informer.arrive(&query, &[], true, now + 1) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                let n = notice.expect("duplicate notices enabled by default");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(n.evidence.is_empty());
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected in-flight duplicate, got {:?}", other),
        }

        // Completing records outcome; subsequent duplicate names cached outcome.
        let outcome = [outcome_seed; 32];
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        match informer.arrive(&query, &[], true, now + 2) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                let n = notice.expect("duplicate notice expected");
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => prop_assert!(false, "expected completed duplicate, got {:?}", other),
        }

        // Rollback switch suppresses duplicate notices without rerunning.
        informer.set_inform_duplicates(false);
        match informer.arrive(&query, &[], true, now + 3) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                prop_assert!(notice.is_none());
            }
            other => prop_assert!(false, "expected silent duplicate, got {:?}", other),
        }

        // Loop chain: local -> relay -> local still emits a verifiable Loop notice
        // even while duplicate notices are off.
        let g1 = RelayGrant::issue(
            &local_key,
            &query,
            None,
            relay_key.verifying_key().to_bytes(),
            query.binding.expires_at,
        );
        let g2 = RelayGrant::issue(
            &relay_key,
            &query,
            Some(&g1),
            local_peer,
            query.binding.expires_at,
        );
        match informer.arrive(&query, &[g1, g2], false, now + 4) {
            Arrival::Loop { mut notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
                notice.observed_at = notice.observed_at.saturating_add(1);
                prop_assert_eq!(verify_notice(&query, &notice), Err(NoticeError::BadSignature));
            }
            other => prop_assert!(false, "expected Loop, got {:?}", other),
        }
    }

    #[test]
    fn b23_route_observation_encode_decode_roundtrip_and_rejection(
        obs_idx in 0u8..5u8,
        peer_flags in prop::collection::btree_map(5u8..12u8, any::<bool>(), 0..6),
        observed_at in 1_000u64..50_000u64,
        ttl in 1u64..1_000u64,
        trailing in any::<u8>(),
    ) {
        let observer = format!("peer-{obs_idx}");
        let mut links = BTreeMap::new();
        for (p, up) in peer_flags {
            links.insert(
                format!("peer-{p}"),
                if up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
            );
        }
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: "scope/main".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing byte must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Corrupted domain prefix must be rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xff;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Self-link must be rejected on decode.
        let mut self_linked = obs;
        self_linked.links.insert(observer, LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_linked.encode()), None);
    }

    #[test]
    fn b23_routing_state_freshness_expiry_changes_and_static_rollback(
        obs_seed in 1u8..60u8,
        issued_at in 1_000u64..20_000u64,
        ttl in 20u64..300u64,
        revalidate_after in 5u64..19u64,
    ) {
        let scope = "scope/mesh".to_owned();
        let key = signing_key(obs_seed);
        let observer = "peer-a".to_owned();
        let peer_b = "peer-b".to_owned();
        let peer_c = "peer-c".to_owned();

        let auth = SignerAuthorization {
            identity: observer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from([scope.clone()]),
        };
        let gate = IngestGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let static_links = BTreeSet::from([(observer.clone(), peer_c.clone())]);
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 500,
            revalidate_after,
            configured_peers: BTreeSet::from([observer.clone(), peer_b.clone()]),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at,
            expires_at: issued_at + ttl,
            links: BTreeMap::from([(peer_b.clone(), LinkStatus::Reachable)]),
        };
        let env = sign_envelope(&key, &observer, &scope, &obs.encode(), [obs_seed; 32], issued_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, issued_at), Ok(()));

        // Fresh at issued_at: observer is current and not yet due for revalidation.
        let topo_fresh = state.topology(issued_at);
        prop_assert!(topo_fresh.current_observers.contains(&observer));
        prop_assert!(topo_fresh.links.contains(&(observer.clone(), peer_b.clone())));
        prop_assert!(!state.validation_due(issued_at).contains(&observer));
        prop_assert!(state.validation_due(issued_at + revalidate_after).contains(&observer));

        // Expired at issued_at + ttl: observer becomes stale and changes() reports it.
        let topo_stale = state.topology(issued_at + ttl);
        prop_assert!(topo_stale.stale_observers.contains(&observer));
        prop_assert!(topo_stale.links.is_empty());
        let diff = changes(&topo_fresh, &topo_stale);
        prop_assert!(diff.went_stale.contains(&observer));
        prop_assert!(diff.links_lost.contains(&(observer.clone(), peer_b.clone())));
        prop_assert!(diff.lost_sight.contains(&peer_b));
        prop_assert!(diff.vanished.is_empty());

        // Excess TTL must be refused.
        let too_long = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: issued_at + 1,
            expires_at: issued_at + 1 + 600,
            links: BTreeMap::new(),
        };
        let env_bad = sign_envelope(
            &key,
            &observer,
            &scope,
            &too_long.encode(),
            [obs_seed.wrapping_add(1); 32],
            issued_at + 1,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &env_bad, issued_at + 1),
            Err(Refusal::TtlTooLong)
        );

        // Static rollback exposes static_links and requires no validation.
        state.set_mode(RoutingMode::Static);
        let topo_static = state.topology(issued_at + ttl);
        prop_assert_eq!(topo_static.links, static_links);
        prop_assert!(state.validation_due(issued_at + ttl).is_empty());
        prop_assert_eq!(state.prune(issued_at + ttl), 1);
    }
}
