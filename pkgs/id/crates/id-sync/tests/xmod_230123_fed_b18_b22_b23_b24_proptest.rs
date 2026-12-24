//! Cross-module property-based tests for `b18_query_privacy`, `b22_loop_inform`,
//! `b23_routing_state`, and `b24_topology_probe` (`id-sync` audit batch `20261223-230123`).
//!
//! Covers privacy policy release/gate enforcement, loop-informer direct-arrival
//! deduplication and notice signature verification, canonical `RouteObservation`
//! encode/decode round-trips and `RoutingState` admission/staleness/rollback
//! transitions, and nonce-bound `Prober` challenge-response lifecycles feeding
//! directly into `RoutingState`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b17_query_grants::OriginQuery;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{OutcomeId, PeerKey, QueryBinding};
use id_sync::federation::slices::b22_loop_inform::{
    Arrival, LoopInformer, NoticeKind, Refusal as LoopRefusal, verify_notice,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal as RouteRefusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, ProbeError, Prober, RespondError, respond,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn full_fields() -> BTreeSet<Field> {
    Field::ALL.into_iter().collect()
}

fn peer_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `PrivacyPolicy` rejects invalid disclosures, `release` partitions candidates
    /// into authorized sends vs typed withhold reasons, and `Gate` enforces exact
    /// disclosure equality and expiry pruning.
    #[test]
    fn b18_policy_release_and_gate_enforce_disclosure_boundaries(
        origin_seed in any::<[u8; 32]>(),
        auth_seed in any::<[u8; 32]>(),
        unauth_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        scope in proptest::collection::vec(any::<u8>(), 1..16),
        other_scope in proptest::collection::vec(any::<u8>(), 1..16),
        terms in proptest::collection::vec(any::<u8>(), 1..20),
        issued_at in 100u64..10_000u64,
        ttl in 10u64..2_000u64,
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        limit_val in 1u32..500u32,
        include_origin in any::<bool>(),
    ) {
        prop_assume!(scope != other_scope);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let auth_pk: PeerKey = SigningKey::from_bytes(&auth_seed).verifying_key().to_bytes();
        let unauth_pk: PeerKey = SigningKey::from_bytes(&unauth_seed).verifying_key().to_bytes();
        prop_assume!(auth_pk != unauth_pk);

        // Zero retention is rejected.
        let mut bad_scopes = BTreeMap::new();
        bad_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: full_fields(),
                retention_secs: 0,
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert!(matches!(
            PrivacyPolicy::new(bad_scopes),
            Err(PolicyError::ZeroRetention { .. })
        ), "expected Err(ZeroRetention)");

        // Retention above ceiling is rejected.
        let mut over_scopes = BTreeMap::new();
        over_scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: full_fields(),
                retention_secs: MAX_RETENTION_SECS.saturating_add(1),
                relay: false,
                decision: Decision::Accepted,
            }),
        );
        prop_assert!(matches!(
            PrivacyPolicy::new(over_scopes),
            Err(PolicyError::RetentionAboveCeiling { .. })
        ), "expected Err(RetentionAboveCeiling)");

        // Build valid policy with disclosing scope + LocalOnly scope.
        let mut fields = BTreeSet::from([Field::Terms, Field::Scope, Field::Limit, Field::Deadline]);
        let decision = if include_origin {
            fields.insert(Field::Origin);
            Decision::Accepted
        } else {
            Decision::Mitigated
        };
        let mut scopes = BTreeMap::new();
        scopes.insert(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([auth_pk]),
                fields: fields.clone(),
                retention_secs,
                relay: include_origin,
                decision,
            }),
        );
        scopes.insert(other_scope.clone(), ScopePolicy::LocalOnly);
        let policy = PrivacyPolicy::new(scopes).unwrap();

        let expires_at = issued_at + ttl;
        let now = issued_at + 1;
        let binding = QueryBinding {
            query_digest,
            scope: scope.clone(),
            issued_at,
            expires_at,
            initial_max_hops: 2,
        };
        let origin_query = OriginQuery::sign(&origin_sk, nonce, binding);
        let query = Query {
            request_id: origin_query.request_id,
            origin: origin_query.origin,
            scope: scope.clone(),
            terms: terms.clone(),
            limit: Some(limit_val),
            expires_at,
        };

        // Expired release fails.
        prop_assert_eq!(
            release(&policy, &query, &[auth_pk, unauth_pk], expires_at),
            Err(ReleaseError::Expired)
        );

        // Live release authorizes only `auth_pk`.
        let rel = release(&policy, &query, &[auth_pk, unauth_pk, auth_pk], now).unwrap();
        prop_assert_eq!(rel.decision, Some(decision));
        prop_assert_eq!(rel.recipients(), BTreeSet::from([auth_pk]));
        prop_assert_eq!(rel.withheld.get(&unauth_pk), Some(&Withheld::NotAuthorized));
        let disc = rel.sends.get(&auth_pk).unwrap();
        prop_assert_eq!(disc.fields(), fields);
        prop_assert!(disc.retain_until <= expires_at);

        // Gate admits and enforces exact disclosure + expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), 1);
        prop_assert_eq!(gate.send(unauth_pk, disc, now), Err(GateError::NotReleased));

        let mut tampered = disc.clone();
        tampered.relay = !tampered.relay;
        prop_assert_eq!(gate.send(auth_pk, &tampered, now), Err(GateError::Mismatch));
        prop_assert_eq!(gate.send(auth_pk, disc, expires_at), Err(GateError::Expired));
        prop_assert!(gate.send(auth_pk, disc, now).is_ok());
        prop_assert_eq!(gate.sent().len(), 1);

        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);

        // LocalOnly scope withholds every candidate.
        let local_query = Query {
            scope: other_scope,
            ..query
        };
        let local_rel = release(&policy, &local_query, &[auth_pk], now).unwrap();
        prop_assert!(local_rel.sends.is_empty());
        prop_assert_eq!(local_rel.withheld.get(&auth_pk), Some(&Withheld::LocalOnly));
    }

    /// `LoopInformer` transitions direct arrivals from `Run` -> `DuplicateInFlight` ->
    /// `DuplicateCompleted` with verifiable signed notices, and rejects unaddressed arrivals.
    #[test]
    fn b22_loop_informer_direct_arrival_and_notice_verification(
        origin_seed in any::<[u8; 32]>(),
        peer_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        query_digest in any::<[u8; 32]>(),
        outcome in any::<OutcomeId>(),
        scope in proptest::collection::vec(any::<u8>(), 1..16),
        issued_at in 1_000u64..50_000u64,
        ttl in 10u64..5_000u64,
        inform_duplicates in any::<bool>(),
    ) {
        prop_assume!(origin_seed != peer_seed);
        let origin_sk = SigningKey::from_bytes(&origin_seed);
        let peer_sk = SigningKey::from_bytes(&peer_seed);
        let binding = QueryBinding {
            query_digest,
            scope,
            issued_at,
            expires_at: issued_at + ttl,
            initial_max_hops: 3,
        };
        let query = OriginQuery::sign(&origin_sk, nonce, binding);
        let now = issued_at + 1;

        let mut informer = LoopInformer::new(peer_sk, 16, 60);
        informer.set_inform_duplicates(inform_duplicates);

        // Unaddressed direct arrival is refused.
        prop_assert_eq!(
            informer.arrive(&query, &[], false, now),
            Arrival::Refused(LoopRefusal::NotAddressed)
        );

        // First addressed arrival runs.
        prop_assert_eq!(informer.arrive(&query, &[], true, now), Arrival::Run);

        // Second arrival while in-flight produces DuplicateInFlight.
        match informer.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, None);
                if inform_duplicates {
                    let n = notice.unwrap();
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateInFlight);
                    prop_assert_eq!(n.recipients(), vec![query.origin]);
                    prop_assert!(verify_notice(&query, &n).is_ok());
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate in-flight, got {:?}", other),
        }

        // After completion, repeat arrival returns cached outcome.
        informer.complete(&query, outcome).unwrap();
        match informer.arrive(&query, &[], true, now) {
            Arrival::Duplicate { completed, notice } => {
                prop_assert_eq!(completed, Some(outcome));
                if inform_duplicates {
                    let n = notice.unwrap();
                    prop_assert_eq!(n.kind, NoticeKind::DuplicateCompleted { outcome });
                    prop_assert!(verify_notice(&query, &n).is_ok());
                } else {
                    prop_assert!(notice.is_none());
                }
            }
            other => prop_assert!(false, "expected Duplicate completed, got {:?}", other),
        }
    }

    /// `Prober` challenge-response produces a canonical `RouteObservation` whose
    /// `encode`/`decode` round-trips identically and ingests cleanly into `RoutingState`,
    /// reflecting reachability in `Dynamic` mode and static fallback in `Static` mode.
    #[test]
    fn b24_prober_to_b23_routing_state_roundtrip_and_mode_switch(
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        prober_name in peer_name_strategy(),
        target_name in peer_name_strategy(),
        scope in peer_name_strategy(),
        now in 1_000u64..100_000u64,
        timeout in 5u64..100u64,
        ttl in 20u64..500u64,
    ) {
        prop_assume!(prober_name != target_name);
        let prober_sk = SigningKey::from_bytes(&prober_seed);
        let target_sk = SigningKey::from_bytes(&target_seed);

        // Self-probe config is rejected.
        let self_peers = BTreeMap::from([(prober_name.clone(), prober_sk.verifying_key())]);
        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };
        prop_assert_eq!(
            Prober::new(
                prober_name.clone(),
                prober_sk.clone(),
                scope.clone(),
                cfg,
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        let peers = BTreeMap::from([(target_name.clone(), target_sk.verifying_key())]);
        let mut prober = Prober::new(
            prober_name.clone(),
            prober_sk.clone(),
            scope.clone(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        prop_assert_eq!(prober.due(now), vec![target_name.clone()]);
        let req = prober.start(&target_name, nonce, now).unwrap();
        prop_assert!(prober.in_flight(&target_name));
        prop_assert_eq!(
            prober.start(&target_name, nonce, now),
            Err(ProbeError::InFlight)
        );

        // Wrong responder is rejected.
        prop_assert_eq!(
            respond(&target_sk, &prober_name, &req, &prober_sk.verifying_key(), now),
            Err(RespondError::NotForMe)
        );

        // Valid response marks target reachable and builds a RouteObservation.
        let resp = respond(&target_sk, &target_name, &req, &prober_sk.verifying_key(), now + 1)
            .unwrap();
        prober.receive(&resp, now + 1).unwrap();
        prop_assert!(!prober.in_flight(&target_name));
        let obs = prober.observation(now + 1).unwrap();
        prop_assert_eq!(obs.links.get(&target_name), Some(&LinkStatus::Reachable));

        // Canonical RouteObservation encode/decode round-trip.
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, obs.clone());
        if !encoded.is_empty() {
            prop_assert!(RouteObservation::decode(&encoded[..encoded.len() - 1]).is_none());
        }

        // Ingest observation into B23 RoutingState.
        let gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: prober_name.clone(),
                verifying_key: prober_sk.verifying_key().to_bytes(),
                scopes: BTreeSet::from([scope.clone()]),
            }],
            FreshnessWindow {
                max_age: 600,
                max_future_skew: 60,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: ttl,
            revalidate_after: ttl / 2,
            configured_peers: BTreeSet::from([prober_name.clone(), target_name.clone()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);
        let before = state.topology(now + 1);
        let env = sign_envelope(
            &prober_sk,
            &prober_name,
            &scope,
            &encoded,
            event_id,
            obs.observed_at,
        );
        state.ingest(IngressPath::Internal, &env, now + 1).unwrap();
        // Duplicate ingest is refused (gate or superseded).
        let dup = state.ingest(IngressPath::Internal, &env, now + 1);
        prop_assert!(matches!(dup, Err(RouteRefusal::Gate(_) | RouteRefusal::Superseded)));

        let after = state.topology(now + 1);
        prop_assert!(after.links.contains(&(prober_name.clone(), target_name.clone())));
        let diff = changes(&before, &after);
        prop_assert!(!diff.is_empty());
        prop_assert!(diff.links_added.contains(&(prober_name.clone(), target_name.clone())));

        // Switching to Static mode drops dynamic links cleanly.
        state.set_mode(RoutingMode::Static);
        let static_topo = state.topology(now + 1);
        prop_assert!(static_topo.links.is_empty());
    }
}
