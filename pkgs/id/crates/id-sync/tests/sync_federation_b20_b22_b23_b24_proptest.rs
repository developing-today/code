//! Cross-module property-based tests for federation slices B20, B22, B23, and B24
//! (`b20_request_identity`, `b22_loop_inform`, `b23_routing_state`, `b24_topology_probe`).
//!
//! Covers:
//! - B20 request identity derivation uniqueness, binding conflict detection, expiry
//!   monotonicity, and grace-window pruning.
//! - B22 duplicate and loop notice verification, outcome caching, and duplicate-notice
//!   rollback toggle.
//! - B23 `RouteObservation` canonical encode/decode round-trips, tamper rejection,
//!   and `RoutingState` + `changes` vanished-vs-lost-sight partitioning.
//! - B24 nonce-bound `Prober` + `respond` round-trip, tamper rejection, timeout expiry,
//!   and B23 `RouteObservation` bridge compatibility.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, verify_notice,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_binding(
    query_digest: [u8; 32],
    scope: Vec<u8>,
    issued_at: u64,
    ttl: u64,
    initial_max_hops: u32,
) -> QueryBinding {
    QueryBinding {
        query_digest,
        scope,
        issued_at,
        expires_at: issued_at.saturating_add(ttl),
        initial_max_hops,
    }
}

proptest! {
    #[test]
    fn b20_distinct_nonces_conflict_detection_and_expiry_prune(
        origin in any::<[u8; 32]>(),
        nonce_a in any::<[u8; 32]>(),
        nonce_b in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        scope in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in 100u64..100_000,
        ttl in 10u64..10_000,
        grace in 1u64..500,
        hops in 1u32..8,
    ) {
        prop_assume!(nonce_a != nonce_b);
        let binding = make_binding(query_digest, scope, issued_at, ttl, hops);
        let id_a = RequestIdentity::new(origin, nonce_a, binding.clone());
        let id_b = RequestIdentity::new(origin, nonce_b, binding.clone());

        prop_assert_ne!(id_a.id, id_b.id);
        prop_assert!(id_a.binding_is_valid());

        let mut tampered = id_a.clone();
        tampered.binding.initial_max_hops = hops.wrapping_add(1);
        prop_assert!(!tampered.binding_is_valid());

        let mut ledger = DedupLedger::new(8, grace);
        prop_assert_eq!(ledger.observe(&tampered, issued_at), Classification::BindingConflict);
        prop_assert_eq!(ledger.observe(&id_a, issued_at), Classification::New);
        prop_assert_eq!(ledger.observe(&id_a, issued_at), Classification::DuplicateInFlight);

        ledger.complete(&id_a, outcome).expect("complete succeeds");
        prop_assert_eq!(ledger.complete(&id_a, outcome), Ok(()));
        let mut alt_outcome = outcome;
        alt_outcome[0] ^= 0xFF;
        prop_assert_eq!(ledger.complete(&id_a, alt_outcome), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(ledger.cached_outcome(&id_a.id), Some(outcome));
        prop_assert_eq!(ledger.observe(&id_a, issued_at), Classification::DuplicateCompleted);

        let exp = binding.expires_at;
        prop_assert_eq!(ledger.observe(&id_a, exp), Classification::Expired);
        prop_assert_eq!(ledger.prune(exp), 0);
        prop_assert_eq!(ledger.prune(exp.saturating_add(grace)), 1);
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(RequestId::derive(&origin, &nonce_a, &binding), id_a.id);
    }

    #[test]
    fn b22_duplicate_and_loop_notices_verify_and_toggle(
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000,
    ) {
        let origin_key = SigningKey::from_bytes(&[0x11; 32]);
        let peer_a_key = SigningKey::from_bytes(&[0x22; 32]);
        let peer_b_key = SigningKey::from_bytes(&[0x33; 32]);
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();

        let binding = make_binding(query_digest, b"scope-alpha".to_vec(), issued_at, 600, 4);
        let query = OriginQuery::sign(&origin_key, nonce, binding);
        let now = issued_at + 10;

        let mut informer = LoopInformer::new(peer_a_key.clone(), 8, 60);
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        match informer.arrive(&query, &[], true, now + 1) {
            Arrival::Duplicate { completed, notice: Some(notice) } => {
                prop_assert_eq!(completed, None);
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateInFlight);
                prop_assert!(verify_notice(&query, &notice).is_ok());
            }
            other => prop_assert!(false, "expected in-flight duplicate notice, got {other:?}"),
        }

        informer.complete(&query, outcome).expect("complete succeeds");
        match informer.arrive(&query, &[], true, now + 2) {
            Arrival::Duplicate { completed, notice: Some(notice) } => {
                prop_assert_eq!(completed, Some(outcome));
                prop_assert_eq!(notice.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert!(verify_notice(&query, &notice).is_ok());
            }
            other => prop_assert!(false, "expected completed duplicate notice, got {other:?}"),
        }

        informer.set_inform_duplicates(false);
        match informer.arrive(&query, &[], true, now + 3) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                prop_assert!(notice.is_none());
            }
            other => prop_assert!(false, "expected suppressed duplicate notice, got {other:?}"),
        }

        let grant1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, issued_at + 500);
        let grant2 = RelayGrant::issue(&peer_b_key, &query, Some(&grant1), peer_a_id, issued_at + 500);
        match informer.arrive(&query, &[grant1, grant2], false, now + 4) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(notice.evidence.len(), 2);
                prop_assert!(verify_notice(&query, &notice).is_ok());
            }
            other => prop_assert!(false, "expected loop notice, got {other:?}"),
        }
    }

    #[test]
    fn b23_observation_codec_and_topology_change_detection(
        observed_at in 1_000u64..100_000,
        ttl in 10u64..300,
        peer_b_up in any::<bool>(),
        event_id in any::<[u8; 32]>(),
    ) {
        let mut links = BTreeMap::new();
        links.insert(
            "peer-b".to_owned(),
            if peer_b_up { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        links.insert("peer-c".to_owned(), LinkStatus::Reachable);

        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "mesh".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut trailing = encoded.clone();
        trailing.push(0x00);
        prop_assert_eq!(RouteObservation::decode(&trailing), None);

        let key_a = SigningKey::from_bytes(&[0x44; 32]);
        let mut scopes = BTreeSet::new();
        scopes.insert("mesh".to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: key_a.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 600,
            revalidate_after: 120,
            configured_peers: BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned(), "peer-c".to_owned()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("mesh".to_owned(), gate, policy);
        let env = sign_envelope(&key_a, "peer-a", "mesh", &encoded, event_id, observed_at);
        state.ingest(IngressPath::Remote, &env, observed_at).expect("ingest succeeds");

        let live_topo = state.topology(observed_at + 1);
        prop_assert!(live_topo.current_observers.contains("peer-a"));
        prop_assert!(live_topo.stale_observers.is_empty());

        let stale_topo = state.topology(observed_at + ttl);
        prop_assert!(stale_topo.stale_observers.contains("peer-a"));
        let diff = changes(&live_topo, &stale_topo);
        prop_assert!(diff.went_stale.contains("peer-a"));
        prop_assert!(diff.lost_sight.contains("peer-c"));
        prop_assert_eq!(state.prune(observed_at + ttl), 1);
    }

    #[test]
    fn b24_probe_roundtrip_tamper_rejection_and_b23_bridge(
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..100_000,
        timeout in 5u64..120,
        ttl in 10u64..600,
    ) {
        let prober_key = SigningKey::from_bytes(&[0x55; 32]);
        let target_key = SigningKey::from_bytes(&[0x66; 32]);
        let peers = BTreeMap::from([("peer-b".to_owned(), target_key.verifying_key())]);
        let config = ProbeConfig {
            interval: 30,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            "mesh".to_owned(),
            config,
            peers,
            now,
        )
        .expect("valid prober config");

        let req = prober.start("peer-b", nonce, now).expect("probe starts");
        prop_assert!(prober.in_flight("peer-b"));

        prop_assert_eq!(
            respond(&target_key, "peer-c", &req, &prober_key.verifying_key(), now),
            Err(RespondError::NotForMe)
        );
        prop_assert_eq!(
            respond(&target_key, "peer-b", &req, &prober_key.verifying_key(), now + timeout),
            Err(RespondError::Expired)
        );

        let resp = respond(&target_key, "peer-b", &req, &prober_key.verifying_key(), now + 1)
            .expect("valid response");

        let mut bad_nonce = resp.clone();
        bad_nonce.nonce[0] ^= 0x01;
        prop_assert_eq!(prober.receive(&bad_nonce, now + 1), Err(ProbeError::WrongNonce));

        let mut bad_time = resp.clone();
        bad_time.responded_at = now + 2;
        prop_assert_eq!(prober.receive(&bad_time, now + 1), Err(ProbeError::BadTime));

        prober.receive(&resp, now + 1).expect("response accepted");
        prop_assert!(!prober.in_flight("peer-b"));
        let ev = prober.evidence("peer-b", now + 1).expect("evidence present");
        prop_assert_eq!(ev.status, LinkStatus::Reachable);

        let obs = prober.observation(now + 1).expect("observation built");
        let bytes = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&bytes), Some(obs));
    }
}
