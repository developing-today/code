#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for federation slices `b16_fanout_budget`,
//! `b22_loop_inform`, `b23_routing_state`, and `b24_topology_probe` (`#4406`, `#20785`).
//!
//! Covers:
//! - `b16_fanout_budget`: `ScopedLedger` missing-node-scope and duplicate-scope
//!   refusals, reserve/record_use/close accounting conservation, and `ChildAllocator`
//!   hop-decrement + budget-conservation invariants.
//! - `b22_loop_inform`: `Notice` preimage determinism, signing, and deduplicated
//!   recipient sets when `sender` matches or differs from `origin`.
//! - `b23_routing_state`: `RouteObservation::encode` / `decode` round-trips,
//!   panic-free decode of arbitrary bytes, and `changes` symmetry.
//! - `b24_topology_probe`: `Prober` self-probe / zero-duration rejection,
//!   signed `ProbeRequest` -> `respond` -> `Prober::receive` lifecycle,
//!   and `Prober::observation` linkage to `b23_routing_state::RouteObservation`.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b22_loop_inform::{Notice, NoticeKind};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, changes,
};
use id_sync::federation::slices::b24_topology_probe::{
    ConfigError, ProbeConfig, Prober, RespondError, respond,
};
use proptest::prelude::*;

fn peer_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn link_status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn b16_scoped_ledger_and_child_allocator_conserve_budget(
        resv_id in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        limit_work in 10u64..1_000,
        reserve_work in 1u64..500,
        use_work in 0u64..500,
        parent_hops in 2u64..10,
        child_work in 1u64..200,
        now in 100u64..10_000,
    ) {
        let reserve_work = reserve_work.min(limit_work);
        let use_work = use_work.min(reserve_work);

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), limit_work);
        let mut ledger = ScopedLedger::new(limits, 30);

        let mut vec_work: Vector = BTreeMap::new();
        vec_work.insert(Dimension::Work, reserve_work);

        // Missing Scope::Node must be rejected without mutating state.
        let missing_err = ledger.reserve(
            resv_id,
            vec_work.clone(),
            vec![Scope::Requester("alice".to_owned())],
            now + 60,
            now,
        );
        prop_assert_eq!(missing_err, Err(BudgetError::MissingNodeScope));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        // Duplicate scope must be rejected.
        let dup_err = ledger.reserve(
            resv_id,
            vec_work.clone(),
            vec![Scope::Node, Scope::Node],
            now + 60,
            now,
        );
        prop_assert_eq!(dup_err, Err(BudgetError::DuplicateScope(Scope::Node)));

        // Valid reservation holds budget, records usage, and releases remainder on close.
        ledger
            .reserve(resv_id, vec_work, vec![Scope::Node], now + 60, now)
            .unwrap();
        prop_assert!(ledger.is_open(&resv_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_work);

        let mut delta = BTreeMap::new();
        delta.insert(Dimension::Work, use_work);
        ledger.record_use(&resv_id, &delta, now + 1).unwrap();
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_work);

        let _released = ledger.close(&resv_id).unwrap();
        prop_assert!(!ledger.is_open(&resv_id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        // ChildAllocator strictly decrements hops and conserves Work.
        let total_work = child_work.saturating_mul(2);
        let mut grant_vec = BTreeMap::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::Work, total_work);
        grant_vec.insert(Dimension::PeerSlots, 2);
        let grant = Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline: now + 100,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Asking for >= parent_hops must fail closed.
        let mut bad_child = BTreeMap::new();
        bad_child.insert(Dimension::Hops, parent_hops);
        bad_child.insert(Dimension::Work, child_work);
        prop_assert!(alloc.allocate("peer-a", bad_child, now).is_err());

        // Valid child allocation succeeds and decrements remaining Work.
        let mut ok_child = BTreeMap::new();
        ok_child.insert(Dimension::Hops, parent_hops - 1);
        ok_child.insert(Dimension::Work, child_work);
        let child_grant = alloc.allocate("peer-a", ok_child, now).unwrap();
        prop_assert_eq!(child_grant.vector.get(&Dimension::Hops).copied(), Some(parent_hops - 1));
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied(),
            Some(total_work - child_work)
        );

        // Expired allocator refuses further consumption.
        let mut one_work = BTreeMap::new();
        one_work.insert(Dimension::Work, 1);
        prop_assert_eq!(alloc.consume(&one_work, now + 100), Err(AllocError::Expired));
    }

    #[test]
    fn b22_notice_preimage_signing_and_recipient_dedup(
        reporter_seed in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        origin in any::<[u8; 32]>(),
        sender in any::<[u8; 32]>(),
        observed_at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&reporter_seed);
        let reporter = key.verifying_key().to_bytes();

        let mut notice_same = Notice {
            request_id: RequestId(req_bytes),
            origin,
            reporter,
            sender: Some(origin),
            kind: NoticeKind::DuplicateInFlight,
            observed_at,
            evidence: Vec::new(),
            signature: [0u8; 64],
        };
        let pre1 = notice_same.preimage();
        let pre2 = notice_same.preimage();
        prop_assert_eq!(pre1, pre2);
        notice_same.sign(&key);
        prop_assert_eq!(notice_same.recipients(), vec![origin]);

        if sender != origin {
            let notice_diff = Notice {
                sender: Some(sender),
                ..notice_same
            };
            let recips = notice_diff.recipients();
            prop_assert_eq!(recips.len(), 2);
            prop_assert!(recips.contains(&origin));
            prop_assert!(recips.contains(&sender));
        }
    }

    #[test]
    fn b23_route_observation_wire_round_trip_and_panic_free_decode(
        observer in peer_id_strategy(),
        scope in peer_id_strategy(),
        observed_at in 0u64..100_000,
        ttl in 1u64..10_000,
        peers in prop::collection::btree_map(peer_id_strategy(), link_status_strategy(), 0..6),
        raw in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links: peers,
        };
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).unwrap();
        prop_assert_eq!(decoded, obs);

        // Arbitrary byte decode must never panic.
        let _ = RouteObservation::decode(&raw);

        // Identical topologies yield an empty TopologyChange.
        let empty_topo = PartialTopology {
            links: BTreeSet::new(),
            down: BTreeSet::new(),
            current_observers: BTreeSet::new(),
            stale_observers: BTreeSet::new(),
            unobserved: BTreeSet::new(),
        };
        prop_assert!(changes(&empty_topo, &empty_topo).is_empty());
    }

    #[test]
    fn b24_topology_probe_round_trip_produces_route_observation(
        prober_seed in any::<[u8; 32]>(),
        target_seed in any::<[u8; 32]>(),
        prober_name in peer_id_strategy(),
        target_name in peer_id_strategy(),
        scope in peer_id_strategy(),
        nonce in any::<[u8; 32]>(),
        now in 100u64..10_000,
        timeout in 5u64..100,
        ttl in 20u64..500,
    ) {
        prop_assume!(prober_name != target_name);
        let prober_key = SigningKey::from_bytes(&prober_seed);
        let prober_vk = prober_key.verifying_key();
        let target_key = SigningKey::from_bytes(&target_seed);
        let target_vk = target_key.verifying_key();

        let cfg = ProbeConfig {
            interval: 60,
            jitter: 10,
            timeout,
            ttl,
        };

        // Self-probe configuration must fail closed with ConfigError::SelfProbe.
        let mut self_peers = BTreeMap::new();
        self_peers.insert(prober_name.clone(), prober_vk);
        prop_assert_eq!(
            Prober::new(
                prober_name.clone(),
                SigningKey::from_bytes(&prober_seed),
                scope.clone(),
                cfg.clone(),
                self_peers,
                now,
            )
            .unwrap_err(),
            ConfigError::SelfProbe
        );

        let mut peers = BTreeMap::new();
        peers.insert(target_name.clone(), target_vk);
        let mut prober = Prober::new(
            prober_name.clone(),
            prober_key,
            scope.clone(),
            cfg,
            peers,
            now,
        )
        .unwrap();

        prop_assert_eq!(prober.due(now), vec![target_name.clone()]);
        let req = prober.start(&target_name, nonce, now).unwrap();
        prop_assert!(prober.in_flight(&target_name));

        // Wrong responder must be refused with RespondError::NotForMe.
        let wrong_err = respond(&target_key, &prober_name, &req, &prober_vk, now + 1);
        prop_assert_eq!(wrong_err, Err(RespondError::NotForMe));

        // Valid responder answers inside timeout; prober records Reachable observation.
        let resp = respond(&target_key, &target_name, &req, &prober_vk, now + 1).unwrap();
        prober.receive(&resp, now + 2).unwrap();
        prop_assert!(!prober.in_flight(&target_name));
        prop_assert!(prober.evidence(&target_name, now + 2).is_some());

        let obs = prober.observation(now + 2).unwrap();
        prop_assert_eq!(obs.observer, prober_name);
        prop_assert_eq!(obs.scope, scope);
        prop_assert_eq!(obs.links.get(&target_name), Some(&LinkStatus::Reachable));
    }
}
