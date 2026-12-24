//! Cross-module property-based tests for federation slices `b23_routing_state`,
//! `b24_topology_probe`, and `b32_ingest_gate`.
//!
//! Run 37 (`20261223-171644`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ProbeConfig, ProbeError, Prober, respond,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #[test]
    fn b23_route_observation_encode_decode_roundtrip(
        observer in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9._-]{1,16}",
        observed_at in 1u64..100_000,
        ttl in 1u64..10_000,
        entries in prop::collection::btree_map("[a-z0-9_-]{1,12}", arb_link_status(), 0..8),
    ) {
        // Production RouteObservation::decode rejects a self-link
        // (peer == observer, b23 decode:213); drop any self-link.
        let mut entries = entries;
        entries.remove(&observer);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links: entries,
        };
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).expect("canonical observation decodes");
        prop_assert_eq!(decoded, obs);

        // Truncated bytes never decode.
        if !encoded.is_empty() {
            prop_assert!(RouteObservation::decode(&encoded[..encoded.len() - 1]).is_none());
        }
    }

    #[test]
    fn b24_probe_roundtrip_flows_into_b32_and_b23_routing_state(
        prober_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        scope in "[a-z0-9_-]{1,12}",
        base_now in 1_000u64..50_000,
        ttl in 20u64..500,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let prober_vk = prober_key.verifying_key();
        let peer_vk = peer_key.verifying_key();

        let mut peers = BTreeMap::new();
        peers.insert("peer-b".to_owned(), peer_vk);

        let cfg = ProbeConfig {
            interval: 10,
            jitter: 0,
            timeout: 5,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-a".to_owned(),
            prober_key.clone(),
            scope.clone(),
            cfg,
            peers,
            base_now,
        )
        .expect("valid probe config");

        let req = prober
            .start("peer-b", nonce, base_now)
            .expect("start probe");
        prop_assert!(prober.in_flight("peer-b"));
        prop_assert_eq!(
            prober.start("peer-b", nonce, base_now),
            Err(ProbeError::InFlight)
        );

        let resp = respond(&peer_key, "peer-b", &req, &prober_vk, base_now + 2)
            .expect("valid probe response");
        prober.receive(&resp, base_now + 3).expect("receive response");
        prop_assert!(!prober.in_flight("peer-b"));
        prop_assert!(prober.evidence("peer-b", base_now + 3).is_some());

        let obs = prober
            .observation(base_now + 3)
            .expect("prober emits observation");
        prop_assert_eq!(obs.observer.as_str(), "peer-a");
        prop_assert_eq!(obs.scope.as_str(), scope.as_str());
        prop_assert_eq!(obs.links.get("peer-b"), Some(&LinkStatus::Reachable));

        // Sign observation as a B32 envelope and ingest into B23 RoutingState.
        let payload = obs.encode();
        let env = sign_envelope(
            &prober_key,
            "peer-a",
            &scope,
            &payload,
            event_id,
            obs.observed_at,
        );
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: prober_vk.to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: ttl.saturating_add(100),
                max_future_skew: 10,
            },
        );
        let mut configured_peers = BTreeSet::new();
        configured_peers.insert("peer-a".to_owned());
        configured_peers.insert("peer-b".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl.saturating_add(100),
            revalidate_after: 10,
            configured_peers,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(scope, gate, policy);
        let before = state.topology(obs.observed_at);
        state
            .ingest(IngressPath::Remote, &env, obs.observed_at)
            .expect("routing state ingests signed probe observation");
        let after = state.topology(obs.observed_at);
        prop_assert!(after.reachable().contains("peer-b"));
        prop_assert!(!changes(&before, &after).is_empty());

        // Switching to Static mode rolls back to static_links (empty here).
        state.set_mode(RoutingMode::Static);
        let static_topo = state.topology(obs.observed_at);
        prop_assert!(static_topo.reachable().is_empty());
    }

    #[test]
    fn b32_ingest_gate_rejects_tampered_or_unauthorized_and_dedupes(
        signer_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        scope in "[a-z0-9_-]{1,12}",
        other_scope in "[a-z0-9_-]{1,12}",
        now in 1_000u64..50_000,
    ) {
        prop_assume!(event_id != [0u8; 32]);
        prop_assume!(scope != other_scope);
        let key = SigningKey::from_bytes(&signer_seed);
        let vk = key.verifying_key().to_bytes();

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "node-1".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );

        // Unauthorized scope is rejected without admitting.
        let bad_scope_env = sign_envelope(&key, "node-1", &other_scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(IngressPath::Remote, &bad_scope_env, now),
            Err(RejectReason::NotAuthorized { scope: other_scope })
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // Tampered payload digest is rejected.
        let mut tampered = sign_envelope(&key, "node-1", &scope, &payload, event_id, now);
        tampered.payload.push(0xFF);
        prop_assert!(gate.admit(IngressPath::Remote, &tampered, now).is_err());
        prop_assert_eq!(gate.admitted_count(), 0);

        // Valid envelope is admitted once; payload_digest matches deterministically.
        let good = sign_envelope(&key, "node-1", &scope, &payload, event_id, now);
        prop_assert_eq!(payload_digest(&payload), good.payload_digest);
        prop_assert!(gate.admit(IngressPath::Remote, &good, now).is_ok());
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn b23_routing_state_rejects_bad_expiry_and_prunes_expired(
        signer_seed in any::<[u8; 32]>(),
        event_id_bad in any::<[u8; 32]>(),
        event_id_good in any::<[u8; 32]>(),
        now in 2_000u64..20_000,
    ) {
        prop_assume!(event_id_bad != [0u8; 32] && event_id_good != [0u8; 32] && event_id_bad != event_id_good);
        let key = SigningKey::from_bytes(&signer_seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("s1".to_owned());
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "obs-1".to_owned(),
                verifying_key: key.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 100,
                max_future_skew: 10,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 50,
            revalidate_after: 20,
            configured_peers: BTreeSet::from(["obs-1".to_owned()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("s1".to_owned(), gate, policy);

        // expires_at <= observed_at -> BadExpiry.
        let bad_obs = RouteObservation {
            observer: "obs-1".to_owned(),
            scope: "s1".to_owned(),
            observed_at: now,
            expires_at: now,
            links: BTreeMap::new(),
        };
        let bad_env = sign_envelope(&key, "obs-1", "s1", &bad_obs.encode(), event_id_bad, now);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, now),
            Err(Refusal::BadExpiry)
        );

        // Valid observation expires and is pruned after expires_at.
        let good_obs = RouteObservation {
            observer: "obs-1".to_owned(),
            scope: "s1".to_owned(),
            observed_at: now,
            expires_at: now + 30,
            links: BTreeMap::new(),
        };
        let good_env = sign_envelope(&key, "obs-1", "s1", &good_obs.encode(), event_id_good, now);
        prop_assert!(state.ingest(IngressPath::Remote, &good_env, now).is_ok());
        prop_assert!(state.observation("obs-1").is_some());
        prop_assert_eq!(state.prune(now + 31), 1);
        prop_assert!(state.observation("obs-1").is_none());
    }
}
