//! Cross-module property-based tests coupling:
//! - `id_sync::federation::slices::b22_loop_inform`
//! - `id_sync::federation::slices::b23_routing_state`
//! - `id_sync::federation::slices::b24_topology_probe`
//!
//! Verifies end-to-end probe observation generation (`b24::Prober` ->
//! `b24::respond` -> `b24::Prober::receive` -> `RouteObservation`) into
//! `b23::RoutingState` dynamic vs. static rollback, `b23::changes` / `prune`
//! lifecycle, and `b22::LoopInformer` duplicate/loop detection with signed
//! `verify_notice` proofs.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::{OriginQuery, RelayGrant};
use id_sync::federation::slices::b20_request_identity::QueryBinding;
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, verify_notice,
};
use id_sync::federation::slices::b23_routing_state::{
    RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{ProbeConfig, Prober, respond};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A verified `b24::Prober` probe exchange produces a `RouteObservation`
    /// that round-trips via `encode`/`decode`, ingests into `b23::RoutingState`,
    /// appears in `topology(now).reachable()`, and expires/prunes cleanly after
    /// its TTL.
    #[test]
    fn b24_probe_observation_drives_b23_routing_state_and_expiry(
        prober_seed in 1u8..=80,
        target_seed in 81u8..=160,
        nonce in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        t0 in 1_000u64..10_000,
        ttl in 30u64..300,
    ) {
        let prober_key = signing_key(prober_seed);
        let target_key = signing_key(target_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-target".to_owned(), target_key.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 20,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-prober".to_owned(),
            prober_key.clone(),
            "fed/routes".to_owned(),
            cfg,
            peers,
            t0,
        )
        .expect("valid Prober config");

        prop_assert_eq!(prober.due(t0), vec!["peer-target".to_owned()]);
        let req = prober
            .start("peer-target", nonce, t0)
            .expect("probe starts");
        prop_assert!(prober.in_flight("peer-target"));

        let resp = respond(
            &target_key,
            "peer-target",
            &req,
            &prober_key.verifying_key(),
            t0 + 2,
        )
        .expect("target responds cleanly");
        prop_assert_eq!(prober.receive(&resp, t0 + 3), Ok(()));
        prop_assert!(!prober.in_flight("peer-target"));

        let obs = prober
            .observation(t0 + 3)
            .expect("observation available after valid response");
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs));

        let mut scopes = BTreeSet::new();
        scopes.insert("fed/routes".to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-prober".to_owned(),
                verifying_key: prober_key.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let mut configured_peers = BTreeSet::new();
        configured_peers.insert("peer-prober".to_owned());
        configured_peers.insert("peer-target".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl + 10,
            revalidate_after: 15,
            configured_peers,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("fed/routes".to_owned(), gate, policy);
        let before = state.topology(t0 + 3);
        prop_assert!(before.reachable().is_empty());

        let env = sign_envelope(
            &prober_key,
            "peer-prober",
            "fed/routes",
            &encoded,
            event_id,
            t0 + 3,
        );
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, t0 + 3), Ok(()));

        let after = state.topology(t0 + 3);
        let diff = changes(&before, &after);
        prop_assert!(!diff.is_empty());
        prop_assert!(after.reachable().contains("peer-target"));

        // Switching to Static rollback hides dynamic observations; Dynamic restores them.
        state.set_mode(RoutingMode::Static);
        prop_assert!(state.topology(t0 + 3).reachable().is_empty());
        state.set_mode(RoutingMode::Dynamic);
        prop_assert!(state.topology(t0 + 3).reachable().contains("peer-target"));

        // After expiry, pruning removes the stale observation.
        let expired_at = t0 + 3 + ttl + 1;
        prop_assert!(state.topology(expired_at).reachable().is_empty());
        prop_assert_eq!(state.prune(expired_at), 1);
    }

    /// `b22::LoopInformer` distinguishes first arrival (`Run`), duplicate
    /// in-flight/completed arrivals (with toggleable signed notices), and
    /// signed grant-chain loops (`Arrival::Loop` verified by `verify_notice`).
    #[test]
    fn b22_loop_informer_duplicates_and_grant_chain_loops(
        origin_seed in 1u8..=60,
        peer_a_seed in 61u8..=120,
        peer_b_seed in 121u8..=180,
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        now in 1_000u64..10_000,
    ) {
        let origin_key = signing_key(origin_seed);
        let peer_a_key = signing_key(peer_a_seed);
        let peer_b_key = signing_key(peer_b_seed);

        let binding = QueryBinding {
            query_digest,
            scope: b"fed/search".to_vec(),
            issued_at: now,
            expires_at: now + 300,
            initial_max_hops: 4,
        };
        let query = OriginQuery::sign(&origin_key, nonce, binding);

        let mut informer = LoopInformer::new(peer_a_key.clone(), 16, 60);
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        // Repeat while in-flight -> Duplicate with verifiable DuplicateInFlight notice.
        match informer.arrive(&query, &[], true, now + 1) {
            Arrival::Duplicate {
                completed: None,
                notice: Some(n),
            } => {
                prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Duplicate in-flight with notice, got {other:?}"
                )));
            }
        }

        // Complete and check DuplicateCompleted notice, then suppress duplicate notices.
        prop_assert_eq!(informer.complete(&query, outcome), Ok(()));
        match informer.arrive(&query, &[], true, now + 2) {
            Arrival::Duplicate {
                completed: Some(out),
                notice: Some(n),
            } => {
                prop_assert_eq!(out, outcome);
                prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                prop_assert_eq!(verify_notice(&query, &n), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Duplicate completed with notice, got {other:?}"
                )));
            }
        }

        informer.set_inform_duplicates(false);
        match informer.arrive(&query, &[], true, now + 3) {
            Arrival::Duplicate {
                completed: Some(out),
                notice: None,
            } => prop_assert_eq!(out, outcome),
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected suppressed duplicate notice, got {other:?}"
                )));
            }
        }

        // 2-hop grant chain A -> B -> A triggers Arrival::Loop even when duplicate notices are off.
        let peer_a_id = peer_a_key.verifying_key().to_bytes();
        let peer_b_id = peer_b_key.verifying_key().to_bytes();
        let g1 = RelayGrant::issue(&peer_a_key, &query, None, peer_b_id, now + 200);
        let g2 = RelayGrant::issue(&peer_b_key, &query, Some(&g1), peer_a_id, now + 150);
        match informer.arrive(&query, &[g1, g2], false, now + 4) {
            Arrival::Loop { notice } => {
                prop_assert_eq!(notice.kind, NoticeKind::Loop);
                prop_assert_eq!(verify_notice(&query, &notice), Ok(()));
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Arrival::Loop, got {other:?}"
                )));
            }
        }
    }
}
