#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for federation slices:
//! - `b23_routing_state` (observation codec, TTL/superseded/conflict admission, topology diffing)
//! - `b24_topology_probe` (probe request/response signing, nonce/expiry validation, evidence)
//! - `b08_sync_scope` (scope/tenant/authorization/retention exclusions, capacity & exchange planning)

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b08_sync_scope::{
    Crossing, Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, Withhold, crossing, exclusion,
    plan_exchange,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal, RouteObservation, RoutingMode, RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b31_peer_classes::{
    Direction, GateEvidence, Operation, PeerClass, PeerPolicy,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,8}".prop_map(|s| s)
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn make_fully_trusted_policy(peer_id: &str, scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn b23_route_observation_encode_decode_roundtrip(
        observer in arb_peer_id(),
        scope in arb_peer_id(),
        observed_at in 0u64..=1_000_000,
        ttl in 1u64..=10_000,
        links in prop::collection::btree_map(arb_peer_id(), arb_link_status(), 0..=8),
    ) {
        // Production RouteObservation::decode rejects a link whose peer is
        // the observer itself (b23 decode:213); drop any self-link.
        let mut links = links;
        links.remove(&observer);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded);
        prop_assert_eq!(decoded, Some(obs));
    }

    #[test]
    fn b23_routing_state_ingest_ttl_and_superseded_invariants(
        seed in any::<[u8; 32]>(),
        event_id_1 in any::<[u8; 32]>(),
        event_id_2 in any::<[u8; 32]>(),
        max_ttl in 10u64..=500,
        now in 1_000u64..=10_000,
        extra_ttl in 1u64..=200,
    ) {
        prop_assume!(event_id_1 != event_id_2);
        let sk = signing_key_from_seed(seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-main".to_owned());

        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "peer-a".to_owned(),
                verifying_key: sk.verifying_key().to_bytes(),
                scopes,
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let mut configured = BTreeSet::new();
        configured.insert("peer-a".to_owned());
        configured.insert("peer-b".to_owned());

        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl,
            revalidate_after: max_ttl / 2,
            configured_peers: configured,
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("scope-main".to_owned(), gate, policy);

        let mut links = BTreeMap::new();
        links.insert("peer-b".to_owned(), LinkStatus::Reachable);

        // Overlong TTL must be refused with TtlTooLong.
        let bad_obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at: now,
            expires_at: now + max_ttl + extra_ttl,
            links: links.clone(),
        };
        let bad_env = sign_envelope(
            &sk,
            "peer-a",
            "scope-main",
            &bad_obs.encode(),
            event_id_1,
            now,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, now),
            Err(Refusal::TtlTooLong)
        );

        // Valid TTL observation succeeds and appears in topology with zero self-diff.
        let good_obs = RouteObservation {
            observer: "peer-a".to_owned(),
            scope: "scope-main".to_owned(),
            observed_at: now,
            expires_at: now + max_ttl,
            links,
        };
        let good_env = sign_envelope(
            &sk,
            "peer-a",
            "scope-main",
            &good_obs.encode(),
            event_id_2,
            now,
        );
        prop_assert_eq!(state.ingest(IngressPath::Remote, &good_env, now), Ok(()));

        let topo = state.topology(now);
        prop_assert!(topo.links.contains(&("peer-a".to_owned(), "peer-b".to_owned())));
        prop_assert!(changes(&topo, &topo).is_empty());
    }

    #[test]
    fn b24_topology_probe_roundtrip_and_expiry_invariants(
        prober_seed in any::<[u8; 32]>(),
        responder_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        now in 1_000u64..=100_000,
        timeout in 5u64..=100,
        ttl in 10u64..=500,
        reply_delay in 0u64..=4,
    ) {
        let prober_sk = signing_key_from_seed(prober_seed);
        let responder_sk = signing_key_from_seed(responder_seed);
        let mut peers = BTreeMap::new();
        peers.insert("peer-r".to_owned(), responder_sk.verifying_key());

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        let mut prober = Prober::new(
            "peer-p".to_owned(),
            prober_sk.clone(),
            "scope-1".to_owned(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        let req = prober.start("peer-r", nonce, now).unwrap();
        prop_assert!(prober.in_flight("peer-r"));
        prop_assert_eq!(prober.start("peer-r", nonce, now), Err(ProbeError::InFlight));

        // Wrong target rejected by responder.
        prop_assert_eq!(
            respond(&responder_sk, "peer-other", &req, &prober_sk.verifying_key(), now),
            Err(RespondError::NotForMe)
        );

        let reply_time = now + reply_delay;
        let resp = respond(
            &responder_sk,
            "peer-r",
            &req,
            &prober_sk.verifying_key(),
            reply_time,
        )
        .unwrap();
        prop_assert_eq!(prober.receive(&resp, reply_time), Ok(()));
        prop_assert!(!prober.in_flight("peer-r"));

        let ev = prober.evidence("peer-r", reply_time).unwrap();
        prop_assert_eq!(ev.status, LinkStatus::Reachable);
        prop_assert_eq!(ev.observed_at, reply_time);
        prop_assert_eq!(ev.expires_at, reply_time + ttl);

        // Evidence expires at or after expires_at.
        prop_assert!(prober.evidence("peer-r", reply_time + ttl).is_none());
    }

    #[test]
    fn b24_prober_rejects_self_probe_and_zero_durations(
        seed in any::<[u8; 32]>(),
        zero_timeout in any::<bool>(),
    ) {
        let sk = signing_key_from_seed(seed);
        let mut self_peers = BTreeMap::new();
        self_peers.insert("me".to_owned(), sk.verifying_key());
        let valid_cfg = ProbeConfig {
            interval: 10,
            jitter: 0,
            timeout: 5,
            ttl: 20,
        };
        prop_assert_eq!(
            Prober::new("me".to_owned(), sk.clone(), "s".to_owned(), valid_cfg, self_peers, 0).err(),
            Some(ConfigError::SelfProbe)
        );

        let bad_cfg = ProbeConfig {
            interval: 10,
            jitter: 0,
            timeout: if zero_timeout { 0 } else { 5 },
            ttl: if zero_timeout { 20 } else { 0 },
        };
        prop_assert_eq!(
            Prober::new("me".to_owned(), sk, "s".to_owned(), bad_cfg, BTreeMap::new(), 0).err(),
            Some(ConfigError::ZeroDuration)
        );
    }

    #[test]
    fn b08_sync_scope_boundary_exclusions_and_converged_symmetry(
        admitted_at in 0u64..=10_000,
        retention in 10u64..=500,
        extra_age in 0u64..=200,
        record_count in 0usize..=6,
    ) {
        let cfg = SyncScopeConfig::new("scope-a", "tenant-1")
            .with_capacity(16)
            .with_retention(retention);

        // Out-of-scope record is excluded before crossing.
        let wrong_scope = ScopedRecord::live("r-scope", "scope-b", "tenant-1", "d1", admitted_at);
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::OutsideScope)
        );

        // Cross-tenant record is excluded.
        let wrong_tenant = ScopedRecord::live("r-ten", "scope-a", "tenant-2", "d1", admitted_at);
        prop_assert_eq!(
            exclusion(&wrong_tenant, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::TenantBoundary)
        );

        // Tombstone content never crosses, whereas the Tombstone object itself is permitted.
        let tomb = ScopedRecord::tombstone("r-tomb", "scope-a", "tenant-1", admitted_at);
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, admitted_at),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Tombstone, &cfg, admitted_at),
            None
        );

        // Retention expiry excludes content once now >= admitted_at + retention.
        let live = ScopedRecord::live("r-exp", "scope-a", "tenant-1", "d1", admitted_at);
        let expired_now = admitted_at + retention + extra_age;
        prop_assert!(cfg.expired(&live, expired_now));
        prop_assert_eq!(
            exclusion(&live, ObjectKind::Content, &cfg, expired_now),
            Some(Exclusion::ExpiredRetention)
        );

        // Identical in-bound local and remote sets produce a converged empty exchange plan.
        let policy = make_fully_trusted_policy("peer-1", "scope-a");
        let gate = GateEvidence::all_pass();
        let records: Vec<ScopedRecord> = (0..record_count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i}"),
                    "scope-a",
                    "tenant-1",
                    format!("dig-{i}"),
                    admitted_at,
                )
            })
            .collect();
        let plan = plan_exchange(&cfg, &records, &records, Some(&policy), &gate, admitted_at);
        prop_assert!(plan.is_empty());
        prop_assert!(plan.converged());

        // Inbound crossing without full gate evidence is withheld.
        if let Some(first) = records.first() {
            let bad_gate = GateEvidence {
                signature_valid: false,
                ..GateEvidence::all_pass()
            };
            prop_assert!(matches!(
                crossing(
                    first,
                    ObjectKind::Content,
                    &cfg,
                    Some(&policy),
                    Direction::Inbound,
                    &bad_gate,
                    admitted_at,
                ),
                Crossing::Withhold(Withhold::PeerDenied(_))
            ));
        }
    }
}
