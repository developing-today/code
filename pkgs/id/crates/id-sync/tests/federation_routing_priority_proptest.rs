#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering peer priority search planning
//! (B15), dynamic/static routing state & observation expiry (B23), and
//! peer-class policy filtering (B31) with universal ingest gating (B32).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, StopReason, plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, Refusal as RoutingRefusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: "scope-route".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn peer_priority_plan_orders_up_peers_before_down_peers_and_respects_priority(
        priorities in prop::collection::vec(0u32..50, 1..10),
        down_flags in prop::collection::vec(any::<bool>(), 1..10),
        req_id in any::<[u8; 32]>(),
    ) {
        let count = priorities.len().min(down_flags.len());
        let mut remotes = Vec::with_capacity(count);
        let mut policies = BTreeMap::new();
        let mut advice = RoutingAdvice::default();

        for i in 0..count {
            let peer = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: peer.clone(),
                priority: priorities[i],
            });
            policies.insert(peer.clone(), make_policy(&peer, PeerClass::AcceptSignedFrom, None, None));
            if down_flags[i] {
                advice.down.insert(peer);
            }
        }

        let disabled = BTreeSet::new();
        let planned = plan(RequestId(req_id), &remotes, &policies, &disabled, Some(&advice), 100);
        prop_assert_eq!(planned.order.len(), count);
        prop_assert!(planned.skipped.is_empty());

        // Verify monotonicity of (is_down, priority) along planned.order.
        let prio_map: BTreeMap<String, u32> = remotes
            .iter()
            .map(|r| (r.peer_id.clone(), r.priority))
            .collect();
        for pair in planned.order.windows(2) {
            let k0 = (advice.down.contains(&pair[0]), prio_map[&pair[0]]);
            let k1 = (advice.down.contains(&pair[1]), prio_map[&pair[1]]);
            prop_assert!(k0 <= k1);
        }
    }

    #[test]
    fn peer_priority_search_stops_at_limit_or_exhaustion(
        num_peers in 1usize..6,
        limit in 1usize..4,
        req_id in any::<[u8; 32]>(),
    ) {
        let mut remotes = Vec::with_capacity(num_peers);
        let mut policies = BTreeMap::new();
        for i in 0..num_peers {
            let peer = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: peer.clone(),
                priority: i as u32,
            });
            policies.insert(peer.clone(), make_policy(&peer, PeerClass::FullyTrusted, None, None));
        }

        let planned = plan(RequestId(req_id), &remotes, &policies, &BTreeSet::new(), None, 100);
        let mut search = Search::new(planned, limit, true, 1_000);
        search.record_local(Answer::NotFound).unwrap();

        let mut asked = 0usize;
        loop {
            match search.next(200).unwrap() {
                Next::Ask(peer) => {
                    asked += 1;
                    let mut found = BTreeSet::new();
                    found.insert([asked as u8; 32]);
                    search.record_remote(&peer, Answer::Found(found)).unwrap();
                }
                Next::Stop(reason) => {
                    if num_peers >= limit {
                        prop_assert_eq!(reason, StopReason::LimitReached);
                        prop_assert_eq!(asked, limit);
                    } else {
                        prop_assert_eq!(reason, StopReason::Exhausted);
                        prop_assert_eq!(asked, num_peers);
                    }
                    break;
                }
            }
        }
    }

    #[test]
    fn route_observation_encode_decode_round_trips_and_enforces_ttl_and_expiry(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        observed_at in 100u64..10_000,
        ttl in 1u64..500,
        reachable in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-route".to_owned());
        let auth = SignerAuthorization {
            identity: "peer-obs".to_owned(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        };
        let gate = IngestGate::new(
            vec![auth],
            FreshnessWindow {
                max_age: 1_000,
                max_future_skew: 60,
            },
        );
        let mut configured = BTreeSet::new();
        configured.insert("peer-obs".to_owned());
        configured.insert("peer-target".to_owned());
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 500,
            revalidate_after: 250,
            configured_peers: configured,
            static_links: BTreeSet::new(),
        };

        let mut links = BTreeMap::new();
        links.insert(
            "peer-target".to_owned(),
            if reachable { LinkStatus::Reachable } else { LinkStatus::Unreachable },
        );
        let obs = RouteObservation {
            observer: "peer-obs".to_owned(),
            scope: "scope-route".to_owned(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links,
        };
        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut state = RoutingState::new("scope-route".to_owned(), gate, policy);
        let before = state.topology(observed_at);
        let env = sign_envelope(&key, "peer-obs", "scope-route", &encoded, event_id, observed_at);
        state.ingest(IngressPath::Remote, &env, observed_at).unwrap();

        let active = state.topology(observed_at);
        if reachable {
            prop_assert!(active.reachable().contains("peer-target"));
            prop_assert!(!changes(&before, &active).is_empty());
        } else {
            prop_assert!(!active.reachable().contains("peer-target"));
        }

        // At expires_at, observation becomes stale and prune removes it.
        let after_exp = state.topology(obs.expires_at);
        prop_assert!(after_exp.stale_observers.contains("peer-obs"));
        prop_assert_eq!(state.prune(obs.expires_at), 1);

        // Over-TTL observation is refused.
        let too_long = RouteObservation {
            expires_at: observed_at.saturating_add(501),
            ..obs
        };
        let bad_env = sign_envelope(
            &key,
            "peer-obs",
            "scope-route",
            &too_long.encode(),
            [event_id[0].wrapping_add(1); 32],
            observed_at,
        );
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, observed_at),
            Err(RoutingRefusal::TtlTooLong)
        );
    }
}
