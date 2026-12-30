//! Property-based integration tests for the B15 + B16 + B20 + B21 + B31
//! federated fan-out priority, scoped budget, request identity, and coherent
//! result deduplication pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b21_result_dedup::{
    DedupError as ResultDedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
    reauthorize,
};
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn policy_for(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: matches!(class, PeerClass::FullyTrusted),
        scope: "world/default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn binding_for(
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
        expires_at: issued_at.saturating_add(ttl.max(1)),
        initial_max_hops,
    }
}

proptest! {
    #[test]
    fn b15_plan_orders_by_priority_demotes_down_peers_and_skips_ineligible(
        p_a in 0u32..50,
        p_b in 0u32..50,
        p_c in 0u32..50,
        down_b in any::<bool>(),
        now in 100u64..500,
    ) {
        let req = RequestIdentity::new(
            [1u8; 32],
            [2u8; 32],
            binding_for([3u8; 32], b"scope-a".to_vec(), now, 60, 3),
        );

        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p_a },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p_b },
            RemoteEntry { peer_id: "peer-c".to_owned(), priority: p_c },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-send-only".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-expired".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-missing".to_owned(), priority: 0 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert(
            "peer-a".to_owned(),
            policy_for("peer-a", PeerClass::FullyTrusted, Some(0), Some(1000)),
        );
        policies.insert(
            "peer-b".to_owned(),
            policy_for("peer-b", PeerClass::AcceptSignedFrom, Some(0), Some(1000)),
        );
        policies.insert(
            "peer-c".to_owned(),
            policy_for("peer-c", PeerClass::FullyTrusted, Some(0), Some(1000)),
        );
        policies.insert(
            "peer-send-only".to_owned(),
            policy_for("peer-send-only", PeerClass::SendOnly, Some(0), Some(1000)),
        );
        policies.insert(
            "peer-disabled".to_owned(),
            policy_for("peer-disabled", PeerClass::FullyTrusted, Some(0), Some(1000)),
        );
        policies.insert(
            "peer-expired".to_owned(),
            policy_for("peer-expired", PeerClass::FullyTrusted, Some(0), Some(50)),
        );

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let mut advice = RoutingAdvice::default();
        if down_b {
            advice.down.insert("peer-b".to_owned());
        }

        let planned = plan(req.id, &remotes, &policies, &disabled, Some(&advice), now);
        prop_assert_eq!(planned.eligible_count(), 3);
        prop_assert_eq!(planned.skipped_count(), 5);
        prop_assert!(!planned.is_empty());

        prop_assert_eq!(
            planned.skipped,
            vec![
                ("peer-a".to_owned(), SkipReason::DuplicateEntry),
                ("peer-send-only".to_owned(), SkipReason::ClassForbidsQuery),
                ("peer-disabled".to_owned(), SkipReason::Disabled),
                ("peer-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("peer-missing".to_owned(), SkipReason::NoPolicy),
            ]
        );

        if down_b {
            prop_assert_eq!(planned.order.last().map(String::as_str), Some("peer-b"));
        }

        let planned_no_advice = plan(req.id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(planned_no_advice.eligible_count(), 3);
        if p_a < p_b && p_b < p_c {
            prop_assert_eq!(
                planned_no_advice.order,
                vec!["peer-a".to_owned(), "peer-b".to_owned(), "peer-c".to_owned()]
            );
        }
    }

    #[test]
    fn b15_search_enforces_local_first_dedup_limit_and_per_peer_gaps(
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        deadline in 50u64..200,
    ) {
        prop_assume!(r1 != r2);
        let req = RequestIdentity::new(
            [4u8; 32],
            [5u8; 32],
            binding_for([6u8; 32], b"s".to_vec(), 10, deadline, 2),
        );
        let remotes = vec![
            RemoteEntry { peer_id: "r-one".to_owned(), priority: 1 },
            RemoteEntry { peer_id: "r-two".to_owned(), priority: 2 },
            RemoteEntry { peer_id: "r-three".to_owned(), priority: 3 },
        ];
        let mut policies = BTreeMap::new();
        for p in ["r-one", "r-two", "r-three"] {
            policies.insert(
                p.to_owned(),
                policy_for(p, PeerClass::FullyTrusted, Some(0), Some(1000)),
            );
        }
        let planned = plan(req.id, &remotes, &policies, &BTreeSet::new(), None, 10);
        let mut search = Search::new(planned, 2, true, deadline);

        prop_assert_eq!(search.next(10), Err(SearchError::LocalNotFirst));

        let mut local_ids = BTreeSet::new();
        local_ids.insert(r1);
        prop_assert_eq!(search.record_local(Answer::Found(local_ids)), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        prop_assert_eq!(search.next(11), Ok(Next::Ask("r-one".to_owned())));
        prop_assert_eq!(
            search.record_remote("r-two", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        // r-one returns duplicate r1: limit (2) is not yet met.
        let mut dup_ids = BTreeSet::new();
        dup_ids.insert(r1);
        prop_assert_eq!(search.record_remote("r-one", Answer::Found(dup_ids)), Ok(()));
        prop_assert_eq!(search.result_count(), 1);

        // r-two returns NotFound -> recorded in absent_at, not failed_at.
        prop_assert_eq!(search.next(12), Ok(Next::Ask("r-two".to_owned())));
        prop_assert_eq!(search.record_remote("r-two", Answer::NotFound), Ok(()));

        // r-three returns r2 -> deduplicated count reaches limit 2.
        prop_assert_eq!(search.next(13), Ok(Next::Ask("r-three".to_owned())));
        let mut second_ids = BTreeSet::new();
        second_ids.insert(r2);
        prop_assert_eq!(search.record_remote("r-three", Answer::Found(second_ids)), Ok(()));
        prop_assert_eq!(search.next(14), Ok(Next::Stop(StopReason::LimitReached)));

        let outcome = search.outcome();
        prop_assert!(outcome.is_stopped());
        prop_assert_eq!(outcome.result_count(), 2);
        prop_assert!(!outcome.local_not_found);
        prop_assert_eq!(&outcome.absent_at, &vec!["r-two".to_owned()]);
        prop_assert!(outcome.failed_at.is_empty());
        prop_assert!(!outcome.has_gaps());
        let r1_sources = outcome.results.get(&r1);
        prop_assert!(r1_sources.is_some_and(|s| s.contains(&Source::Local) && s.contains(&Source::Remote("r-one".to_owned()))));
    }

    #[test]
    fn b16_scoped_ledger_and_child_allocator_preserve_conservation_and_hop_bounds(
        res_id in any::<[u8; 32]>(),
        req_bytes in any::<[u8; 32]>(),
        work_reserve in 20u64..100,
        work_spend in 1u64..20,
        hops in 2u64..6,
        slots in 3u64..10,
        now in 10u64..100,
    ) {
        let req_id = RequestId(req_bytes);
        let q_scope = Scope::Query(req_id);
        let mut limits = BTreeMap::new();
        for scope in [q_scope.clone(), Scope::Node] {
            limits.insert((scope.clone(), Dimension::Work), 200);
            limits.insert((scope.clone(), Dimension::PeerSlots), 20);
            limits.insert((scope, Dimension::Hops), 10);
        }

        let mut ledger = ScopedLedger::new(limits, 30);
        let mut vec_res = Vector::new();
        vec_res.insert(Dimension::Work, work_reserve);
        vec_res.insert(Dimension::PeerSlots, slots);
        vec_res.insert(Dimension::Hops, hops);

        // Missing Scope::Node must be rejected without mutating state.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_res.clone(), vec![q_scope.clone()], now + 50, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.open_reservation_count(), 0);

        // Duplicate scope must be rejected.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec_res.clone(),
                vec![Scope::Node, Scope::Node],
                now + 50,
                now
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );

        let scopes = vec![q_scope.clone(), Scope::Node];
        let granted = ledger.reserve(res_id, vec_res.clone(), scopes.clone(), now + 50, now);
        prop_assert_eq!(granted, Ok(vec_res.clone()));

        // Idempotent retry returns the same vector without double-charging.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_res.clone(), scopes, now + 50, now + 1),
            Ok(vec_res.clone())
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work_reserve);

        // Record partial use and close: unused held is refunded, spent remains charged.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, work_spend);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now + 2), Ok(()));
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), work_spend);
        prop_assert_eq!(
            ledger.held(&Scope::Node, Dimension::Work),
            work_reserve - work_spend
        );

        let refund = ledger.close(&res_id);
        prop_assert!(refund.is_ok());
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), work_spend);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(now + 50 + 29), 0);
        prop_assert_eq!(ledger.prune(now + 50 + 30), 1);

        // ChildAllocator partitions PeerSlots (1 slot for forward + child slots) and decrements hops.
        let grant = Grant {
            request_id: req_id,
            vector: vec_res,
            deadline: now + 50,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert!(alloc.can_forward(now));

        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::PeerSlots, 1);
        prop_assert_eq!(alloc.allocate("child-a", too_deep, now), Err(AllocError::TooDeep));

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, 1);
        child_vec.insert(Dimension::Work, 10);
        let child_grant = alloc.allocate("child-a", child_vec.clone(), now);
        prop_assert!(child_grant.is_ok());
        // Retry with same allocation is idempotent; different allocation conflicts.
        prop_assert_eq!(alloc.allocate("child-a", child_vec, now), child_grant);
        let mut conflict_vec = Vector::new();
        conflict_vec.insert(Dimension::Hops, hops - 1);
        conflict_vec.insert(Dimension::PeerSlots, 0);
        prop_assert_eq!(
            alloc.allocate("child-a", conflict_vec, now),
            Err(AllocError::ChildConflict)
        );
        // 1 forward + 1 child slot = 2 slots committed.
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::PeerSlots).copied(),
            Some(slots - 2)
        );
    }

    #[test]
    fn b20_and_b21_dedup_replay_cycle_eviction_and_reauthorization_invariants(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        q_digest in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        other_body in any::<[u8; 32]>(),
        responder_a in any::<[u8; 32]>(),
        responder_b in any::<[u8; 32]>(),
        now in 100u64..500,
    ) {
        prop_assume!(body_digest != other_body);
        prop_assume!(responder_a != responder_b);

        let binding = binding_for(q_digest, b"world/alpha".to_vec(), now, 100, 3);
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert!(identity.binding_is_valid());

        // Mutating any binding field under the old ID triggers stateless BindingConflict.
        let mut tampered = identity.clone();
        tampered.binding.initial_max_hops = tampered.binding.initial_max_hops.wrapping_add(1);
        prop_assert!(!tampered.binding_is_valid());

        let mut dedup = DedupLedger::new(4, 20);
        prop_assert_eq!(dedup.observe(&tampered, now), Classification::BindingConflict);

        // Cycle check fires before registering work when local_peer is in path.
        prop_assert_eq!(
            dedup.observe_with_path(&identity, &[responder_a], &responder_a, now),
            Classification::Cycle
        );
        prop_assert!(dedup.is_empty());

        // First clean observation registers InFlight; repeat is DuplicateInFlight.
        prop_assert_eq!(dedup.observe(&identity, now), Classification::New);
        prop_assert_eq!(dedup.observe(&identity, now + 1), Classification::DuplicateInFlight);

        // Same (origin, nonce) with a different binding is Replay.
        let replay_binding = binding_for(q_digest, b"world/beta".to_vec(), now, 100, 3);
        let replay_id = RequestIdentity::new(origin, nonce, replay_binding);
        prop_assert_eq!(dedup.observe(&replay_id, now + 1), Classification::Replay);

        // Bridge into B21 RequestCoordinator + coherent ResultSet.
        let mut coord = RequestCoordinator::new(4);
        let req_bytes = identity.id.0;
        let reservation = [9u8; 32];
        let alt_reservation = [8u8; 32];

        let sc_new = coord.observe(req_bytes, reservation, binding.expires_at, now);
        prop_assert!(sc_new.requires_execution());
        prop_assert_eq!(sc_new, ShortCircuit::NewWork { reservation });

        let sc_attach = coord.observe(req_bytes, alt_reservation, binding.expires_at, now + 2);
        prop_assert!(sc_attach.is_short_circuited());
        prop_assert_eq!(
            sc_attach,
            ShortCircuit::Attached {
                reservation,
                attachments: 1,
            }
        );

        let mut set = ResultSet::new();
        prop_assert_eq!(
            set.register(res_id, body_digest, responder_a, b"proof-a".to_vec()),
            Registration::New
        );
        prop_assert_eq!(
            set.register(res_id, body_digest, responder_b, b"proof-b".to_vec()),
            Registration::Merged
        );
        prop_assert_eq!(
            set.register(res_id, other_body, responder_b, b"bad".to_vec()),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);

        let outcome_digest = set.digest();
        prop_assert_eq!(dedup.complete(&identity, outcome_digest), Ok(()));
        prop_assert_eq!(dedup.cached_outcome(&identity.id), Some(outcome_digest));
        prop_assert_eq!(
            dedup.complete(&identity, [0xAA; 32]),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(dedup.observe(&identity, now + 3), Classification::DuplicateCompleted);

        prop_assert_eq!(
            coord.complete(req_bytes, alt_reservation, set.clone()),
            Err(ResultDedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_bytes, reservation, set.clone()), Ok(()));

        // Cached result is reauthorized under current policy: revoking responder_b denies disclosure.
        let cached = coord.observe(req_bytes, alt_reservation, binding.expires_at, now + 4);
        prop_assert!(reauthorize(&set, |p| *p == responder_a || *p == responder_b));
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == responder_a),
            ShortCircuit::ReauthorizationDenied
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p == responder_a || *p == responder_b),
            ShortCircuit::Cached { results: set }
        );

        // Evicting results while unexpired reports ResultEvicted without rerunning.
        prop_assert!(coord.evict_results(&req_bytes, now + 5));
        prop_assert_eq!(
            coord.observe(req_bytes, alt_reservation, binding.expires_at, now + 6),
            ShortCircuit::ResultEvicted { reservation }
        );

        // At expiry both B20 and B21 refuse reruns with Expired.
        prop_assert_eq!(dedup.observe(&identity, binding.expires_at), Classification::Expired);
        prop_assert_eq!(
            coord.observe(req_bytes, alt_reservation, binding.expires_at, binding.expires_at),
            ShortCircuit::Expired
        );
    }
}
