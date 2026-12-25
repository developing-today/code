#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering federation slices
//! `b03_replay_guard`, `b06_rejection_events`, and `b23_routing_state`
//! (Run 20261224-071518).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b03_replay_guard::{
    FreshnessWindow as B03Window, PresentedEvent, ReplayError, ReplayGuard,
};
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, ObservedGate, REASON_CLASSES, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, Refusal, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow as B32Window, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_nonzero_id() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>().prop_filter("event_id must be non-zero", |id| *id != [0u8; 32])
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_peer_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}".prop_map(String::from)
}

proptest! {
    #[test]
    fn b03_replay_guard_enforces_at_most_once_freshness_and_monotonic_clock(
        event_id in arb_nonzero_id(),
        payload_a in any::<[u8; 32]>(),
        payload_b in any::<[u8; 32]>(),
        issued_at in 1_000u64..100_000,
        max_age in 10u64..500,
        max_future_skew in 0u64..100,
    ) {
        let window = B03Window { max_age, max_future_skew };
        let mut guard = ReplayGuard::new(window, 4);
        prop_assert_eq!(guard.window(), window);
        prop_assert_eq!(window.fresh_until(issued_at), issued_at.saturating_add(max_age));

        // Null event ID is always malformed.
        let malformed = PresentedEvent {
            event_id: [0u8; 32],
            payload_digest: payload_a,
            issued_at,
        };
        prop_assert_eq!(
            guard.admit(malformed, issued_at),
            Err(ReplayError::MalformedEnvelope { event_id: [0u8; 32] })
        );

        // Too far in the future is NotYetValid.
        let early_now = issued_at.saturating_sub(max_future_skew.saturating_add(1));
        if issued_at > early_now.saturating_add(max_future_skew) {
            let ev = PresentedEvent {
                event_id,
                payload_digest: payload_a,
                issued_at,
            };
            prop_assert!(matches!(
                guard.admit(ev, early_now),
                Err(ReplayError::NotYetValid { .. })
            ), "expected Err");
        }

        // First fresh admission succeeds.
        let ev = PresentedEvent {
            event_id,
            payload_digest: payload_a,
            issued_at,
        };
        let acc = guard.admit(ev, issued_at).unwrap();
        prop_assert_eq!(acc.event_id, event_id);
        prop_assert_eq!(acc.fresh_until, window.fresh_until(issued_at));
        prop_assert_eq!(guard.ledger_len(), 1);

        // Regressed clock fails closed before replay check.
        if issued_at > 0 {
            prop_assert_eq!(
                guard.admit(ev, issued_at - 1),
                Err(ReplayError::ClockRegressed {
                    highest_now: issued_at,
                    now: issued_at - 1,
                })
            );
        }

        // Exact re-presentation is Replay.
        prop_assert_eq!(
            guard.admit(ev, issued_at),
            Err(ReplayError::Replay {
                event_id,
                first_seen_at: issued_at,
            })
        );

        // Same event_id with altered payload digest is BindingConflict.
        if payload_b != payload_a {
            let changed = PresentedEvent {
                event_id,
                payload_digest: payload_b,
                issued_at,
            };
            prop_assert_eq!(
                guard.admit(changed, issued_at),
                Err(ReplayError::BindingConflict {
                    event_id,
                    first_seen_at: issued_at,
                })
            );
        }

        // After expiry, late re-presentation is Expired (freshness beats replay).
        let late_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert!(matches!(
            guard.admit(ev, late_now),
            Err(ReplayError::Expired { .. })
        ), "expected Err");
    }

    #[test]
    fn b03_replay_guard_saturates_fail_closed(
        cap in 1usize..6,
        now in 1_000u64..10_000,
    ) {
        let window = B03Window { max_age: 60, max_future_skew: 5 };
        let mut guard = ReplayGuard::new(window, cap);
        for i in 1..=cap {
            let mut id = [0u8; 32];
            id[0] = i as u8;
            let ev = PresentedEvent {
                event_id: id,
                payload_digest: [i as u8; 32],
                issued_at: now,
            };
            prop_assert!(guard.admit(ev, now).is_ok());
        }
        let mut extra_id = [0u8; 32];
        extra_id[0] = (cap + 1) as u8;
        let extra = PresentedEvent {
            event_id: extra_id,
            payload_digest: [0xFF; 32],
            issued_at: now,
        };
        prop_assert_eq!(
            guard.admit(extra, now),
            Err(ReplayError::LedgerSaturated { capacity: cap })
        );
        prop_assert_eq!(guard.ledger_len(), cap);
    }

    #[test]
    fn b06_observed_gate_chain_and_policy_digest_invariants(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        now in 1_000u64..50_000,
        reject_count in 1usize..8,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let auth_a = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: key_a.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["scope-main".to_owned()]),
        };
        let auth_b = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: key_b.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["scope-other".to_owned()]),
        };
        let freshness = B32Window { max_age: 120, max_future_skew: 10 };

        // Policy digest is independent of signer slice ordering.
        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness);
        let d2 = policy_digest(&[auth_b, auth_a.clone()], freshness);
        prop_assert_eq!(d1, d2);

        let mut observed = ObservedGate::new(vec![auth_a], freshness);
        prop_assert!(!observed.export_enabled());
        prop_assert!(observed.log().is_empty());

        for i in 0..reject_count {
            let mut eid = [0u8; 32];
            eid[0] = (i as u8).wrapping_add(1);
            // Wrong scope triggers NotAuthorized, recorded as LocalOnly.
            let env = sign_envelope(&key_a, "alice", "scope-denied", b"payload", eid, now);
            let res = observed.admit(IngressPath::Remote, &env, now);
            prop_assert!(res.is_err());
        }

        prop_assert_eq!(observed.log().len(), reject_count);
        prop_assert_eq!(observed.log().verify_chain(), Ok(()));
        for ev in observed.log().events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
        }

        let counts = observed.log().counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let sum: u64 = counts.values().sum();
        prop_assert_eq!(sum, reject_count as u64);

        // Tampering with sequence or prev breaks verify_chain.
        let mut tampered = observed.log().events().to_vec();
        tampered[0].sequence = 99;
        prop_assert_eq!(verify_chain(&tampered), Err(ChainError::Sequence(0)));

        let mut tampered_link = observed.log().events().to_vec();
        tampered_link[0].prev[0] ^= 0xFF;
        prop_assert_eq!(verify_chain(&tampered_link), Err(ChainError::Link(0)));
    }

    #[test]
    fn b23_route_observation_codec_and_routing_state_invariants(
        seed in any::<[u8; 32]>(),
        observer in arb_peer_name(),
        peers in prop::collection::btree_map(arb_peer_name(), arb_link_status(), 0..6),
        observed_at in 1_000u64..50_000,
        ttl in 1u64..120,
    ) {
        let mut links = peers;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: "scope-rt".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: links.clone(),
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Trailing byte is rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Self-link is rejected on decode.
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let bad_self = RouteObservation {
            observer: observer.clone(),
            scope: "scope-rt".to_owned(),
            observed_at,
            expires_at: observed_at + ttl,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&bad_self.encode()), None);

        // Ingest through RoutingState and check topology/prune/changes invariants.
        let key = SigningKey::from_bytes(&seed);
        let auth = SignerAuthorization {
            identity: observer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["scope-rt".to_owned()]),
        };
        let gate = IngestGate::new(vec![auth], B32Window { max_age: 300, max_future_skew: 10 });
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 120,
            revalidate_after: 60,
            configured_peers: BTreeSet::from([observer.clone()]),
            static_links: BTreeSet::new(),
        };
        let mut state = RoutingState::new("scope-rt".to_owned(), gate, policy);

        let env = sign_envelope(&key, &observer, "scope-rt", &encoded, [0x42; 32], observed_at);
        prop_assert_eq!(state.ingest(IngressPath::Remote, &env, observed_at), Ok(()));
        prop_assert_eq!(state.observation(&observer), Some(&obs));

        let topo_now = state.topology(observed_at);
        prop_assert!(topo_now.current_observers.contains(&observer));
        prop_assert!(changes(&topo_now, &topo_now).is_empty());

        // Switching to Static mode clears validation_due.
        state.set_mode(RoutingMode::Static);
        prop_assert!(state.validation_due(observed_at + ttl).is_empty());
        state.set_mode(RoutingMode::Dynamic);

        // Pruning at expiry drops the expired observation.
        prop_assert_eq!(state.prune(observed_at + ttl), 1);
        prop_assert_eq!(state.observation(&observer), None);

        // BadExpiry (expires_at == observed_at) is refused.
        let bad_exp = RouteObservation {
            observer: observer.clone(),
            scope: "scope-rt".to_owned(),
            observed_at,
            expires_at: observed_at,
            links: BTreeMap::new(),
        };
        let bad_env = sign_envelope(&key, &observer, "scope-rt", &bad_exp.encode(), [0x43; 32], observed_at);
        prop_assert_eq!(
            state.ingest(IngressPath::Remote, &bad_env, observed_at),
            Err(Refusal::BadExpiry)
        );
    }
}
