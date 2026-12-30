//! ABI.md drift audit (20261227-072155, base b17567ca2286): verified zero ABI drift
//! against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`. Pure safe Rust cross-module proptest
//! for `id_sync::federation::slices` (`b22`, `b23`, `b24`, `b32`) with zero `unsafe`
//! blocks, zero FFI exports, and zero Roc host ABI bindings.
//! Refs #20792, Refs #20785.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::federation::slices::b22_loop_inform::{LoopInformer, NOTICE_DOMAIN};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
    changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeRequest, REQUEST_DOMAIN, RESPONSE_DOMAIN, respond,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn domain_separators_across_b22_b23_b24_are_pairwise_distinct(_dummy in 0u8..1) {
        let domains = [NOTICE_DOMAIN, OBSERVATION_DOMAIN, REQUEST_DOMAIN, RESPONSE_DOMAIN];
        for i in 0..domains.len() {
            for j in (i + 1)..domains.len() {
                prop_assert_ne!(domains[i], domains[j]);
            }
        }
    }

    #[test]
    fn route_observation_encode_decode_roundtrip_and_truncation_rejected(
        observer in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9._-]{1,20}",
        observed_at in 1_000u64..100_000,
        ttl in 1u64..5_000,
        peers in prop::collection::btree_map("[a-z0-9_-]{1,12}", any::<bool>(), 0..=8),
    ) {
        let mut links: BTreeMap<String, LinkStatus> = peers
            .into_iter()
            .map(|(p, ok)| (p, if ok { LinkStatus::Reachable } else { LinkStatus::Unreachable }))
            .collect();
        // Production RouteObservation::decode rejects a self-link
        // (peer == observer, b23 decode:213); drop any self-link.
        links.remove(&observer);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, obs);

        // Truncated wire bytes must not decode.
        if !encoded.is_empty() {
            prop_assert_eq!(RouteObservation::decode(&encoded[..encoded.len() - 1]), None);
        }
    }

    #[test]
    fn probe_request_respond_binds_digest_and_verifies_under_responder_key(
        prober_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        sent_at in 1_000u64..100_000,
        ttl in 10u64..1_000,
        delay in 0u64..10,
    ) {
        prop_assume!(prober_seed != responder_seed);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let responder_key = SigningKey::from_bytes(&responder_seed);
        let prober_vk = prober_key.verifying_key();

        let mut req = ProbeRequest {
            prober: "peer-a".to_owned(),
            target: "peer-b".to_owned(),
            scope: "world.mesh".to_owned(),
            nonce,
            sent_at,
            expires_at: sent_at + ttl,
            signature: [0u8; 64],
        };
        req.signature = prober_key.sign(&req.preimage()).to_bytes();

        let now = sent_at + delay;
        let resp = respond(&responder_key, "peer-b", &req, &prober_vk, now).unwrap();
        prop_assert_eq!(resp.nonce, nonce);
        prop_assert_eq!(resp.request_digest, req.digest());
        prop_assert_eq!(resp.responder, "peer-b");
        prop_assert_eq!(resp.prober, "peer-a");
        prop_assert_eq!(resp.responded_at, now);

        // Wrong target identity must be refused.
        prop_assert!(respond(&responder_key, "peer-c", &req, &prober_vk, now).is_err());
    }

    #[test]
    fn routing_state_ingest_updates_topology_and_changes_reports_delta(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        now in 1_000u64..50_000,
        ttl in 30u64..300,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let vk = sk.verifying_key().to_bytes();
        let informer = LoopInformer::new(sk.clone(), 16, 60);
        prop_assert_eq!(informer.peer(), vk);

        let mut scopes = BTreeSet::new();
        scopes.insert("world.route".to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 30,
            },
        );
        let mut configured = BTreeSet::new();
        configured.insert("peer-a".to_owned());
        configured.insert("peer-b".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 600,
            revalidate_after: 120,
            configured_peers: configured,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("world.route".to_owned(), gate, policy);
        let before = state.topology(now);
        prop_assert!(before.reachable().is_empty());

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "world.route".to_owned(),
            observed_at: now,
            expires_at: now + ttl,
            links,
        };
        let env = sign_envelope(&sk, "peer-a", "world.route", &obs.encode(), event_id, now);
        state.ingest(IngressPath::Remote, &env, now).unwrap();

        let after = state.topology(now);
        prop_assert!(after.reachable().contains("peer-b"));
        let diff = changes(&before, &after);
        prop_assert!(!diff.is_empty());

        // ProbeConfig fields stay well-typed alongside routing policy.
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout: 5,
            ttl,
        };
        prop_assert_eq!(cfg.ttl, ttl);
    }
}
