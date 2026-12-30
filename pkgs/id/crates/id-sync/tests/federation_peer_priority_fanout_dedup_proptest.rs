#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `b15_peer_priority`, `b16_fanout_budget`,
//! and `b21_result_dedup` (Crate Audit 1A `id-sync`).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "scope/default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    /// `b15_peer_priority::plan` preserves deterministic priority ordering,
    /// demotes peers reported down by `RoutingAdvice` behind live peers,
    /// and skips duplicate, disabled, or non-queryable peers cleanly.
    #[test]
    fn b15_plan_orders_live_before_down_and_skips_duplicates(
        req_bytes in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0_u32..50, 2..8),
        down_mask in any::<u8>(),
        now in 100_u64..1000,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut advice = RoutingAdvice::default();

        for (idx, prio) in priorities.iter().enumerate() {
            let id = format!("peer-{idx}");
            remotes.push(RemoteEntry {
                peer_id: id.clone(),
                priority: *prio,
            });
            policies.insert(
                id.clone(),
                make_policy(&id, PeerClass::FullyTrusted, Some(0), Some(now + 100)),
            );
            if ((down_mask >> (idx % 8)) & 1) == 1 {
                advice.down.insert(id);
            }
        }
        // Add a duplicate of peer-0, a disabled peer, and a SendOnly peer.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });
        remotes.push(RemoteEntry {
            peer_id: "peer-disabled".to_owned(),
            priority: 0,
        });
        policies.insert(
            "peer-disabled".to_owned(),
            make_policy("peer-disabled", PeerClass::AcceptSignedFrom, None, None),
        );
        remotes.push(RemoteEntry {
            peer_id: "peer-send-only".to_owned(),
            priority: 0,
        });
        policies.insert(
            "peer-send-only".to_owned(),
            make_policy("peer-send-only", PeerClass::SendOnly, None, None),
        );
        remotes.push(RemoteEntry {
            peer_id: "peer-no-policy".to_owned(),
            priority: 0,
        });

        let mut disabled = BTreeSet::new();
        disabled.insert("peer-disabled".to_owned());

        let planned = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );

        prop_assert_eq!(planned.request_id, RequestId(req_bytes));
        prop_assert_eq!(planned.order.len(), priorities.len());
        prop_assert!(planned.skipped.contains(&("peer-0".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(planned.skipped.contains(&("peer-disabled".to_owned(), SkipReason::Disabled)));
        prop_assert!(planned.skipped.contains(&("peer-send-only".to_owned(), SkipReason::ClassForbidsQuery)));
        prop_assert!(planned.skipped.contains(&("peer-no-policy".to_owned(), SkipReason::NoPolicy)));

        // Verify all live peers precede all down peers in `planned.order`.
        let mut seen_down = false;
        for peer in &planned.order {
            let is_down = advice.down.contains(peer);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down, "live peer {peer} appeared after a down peer");
            }
        }
    }

    /// `b15_peer_priority::Search` enforces local-first ordering, rejects
    /// answers from unasked peers, and stops deterministically on deadline
    /// or result limit.
    #[test]
    fn b15_search_enforces_local_first_and_stops_at_limit_or_deadline(
        req_bytes in any::<[u8; 32]>(),
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        deadline in 10_u64..1000,
    ) {
        prop_assume!(r1 != r2);
        let p = id_sync::federation::slices::b15_peer_priority::Plan {
            request_id: RequestId(req_bytes),
            order: vec!["p1".to_owned(), "p2".to_owned()],
            skipped: Vec::new(),
        };
        let mut search = Search::new(p, 2, true, deadline);

        // Asking next before local answer is refused.
        prop_assert_eq!(search.next(deadline - 1), Err(SearchError::LocalNotFirst));

        let mut local_ids = BTreeSet::new();
        local_ids.insert(r1);
        prop_assert_eq!(search.record_local(Answer::Found(local_ids)), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        // Next asks p1; answering as p2 is refused.
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Ask("p1".to_owned())));
        prop_assert_eq!(
            search.record_remote("p2", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        // p1 supplies the second distinct result -> limit (2) reached.
        let mut remote_ids = BTreeSet::new();
        remote_ids.insert(r2);
        prop_assert_eq!(search.record_remote("p1", Answer::Found(remote_ids)), Ok(()));
        prop_assert_eq!(search.next(deadline - 1), Ok(Next::Stop(StopReason::LimitReached)));

        let outcome = search.outcome();
        prop_assert_eq!(outcome.stopped, Some(StopReason::LimitReached));
        prop_assert_eq!(outcome.not_asked, vec!["p2".to_owned()]);
        prop_assert!(outcome.results.get(&r1).is_some_and(|s| s.contains(&Source::Local)));
        prop_assert!(outcome.results.get(&r2).is_some_and(|s| s.contains(&Source::Remote("p1".to_owned()))));
    }

    /// `b16_fanout_budget::ScopedLedger` conserves `held + spent == reserved`
    /// while open, refunds exact unused amounts on `close`, and refuses
    /// over-reservation and missing `Scope::Node`.
    #[test]
    fn b16_scoped_ledger_conserves_budget_and_refunds_unused(
        res_id in any::<[u8; 32]>(),
        cap in 10_u64..10_000,
        reserve_frac in 1_u64..=10,
        use_frac in 0_u64..=10,
        now in 1_u64..1000,
        ttl in 1_u64..500,
        grace in 1_u64..200,
    ) {
        let reserve_amt = (cap * reserve_frac) / 10;
        let use_amt = (reserve_amt * use_frac) / 10;
        let expires_at = now + ttl;

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        limits.insert((Scope::Tenant("t1".to_owned()), Dimension::Work), cap);

        let mut ledger = ScopedLedger::new(limits, grace);
        let mut vec = Vector::new();
        vec.insert(Dimension::Work, reserve_amt);

        // Missing Scope::Node is rejected without state mutation.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![Scope::Tenant("t1".to_owned())], expires_at, now),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);

        let scopes = vec![Scope::Node, Scope::Tenant("t1".to_owned())];
        prop_assert_eq!(ledger.reserve(res_id, vec.clone(), scopes.clone(), expires_at, now), Ok(vec.clone()));
        // Idempotent retry with identical binding succeeds without double-charging.
        prop_assert_eq!(ledger.reserve(res_id, vec.clone(), scopes, expires_at, now), Ok(vec));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserve_amt);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        // Recording use transfers from held -> spent.
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, use_amt);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));
        prop_assert_eq!(
            ledger.held(&Scope::Node, Dimension::Work) + ledger.spent(&Scope::Node, Dimension::Work),
            reserve_amt
        );

        // Over-reservation is rejected atomically.
        let mut over = Vector::new();
        over.insert(Dimension::Work, reserve_amt - use_amt + 1);
        prop_assert_eq!(
            ledger.record_use(&res_id, &over, now),
            Err(BudgetError::OverReservation(Dimension::Work))
        );

        // Closing refunds exactly reserve_amt - use_amt; second close refunds empty.
        let refund = ledger.close(&res_id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::Work).copied().unwrap_or(0), reserve_amt - use_amt);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.close(&res_id), Ok(Vector::new()));

        // Prune before expires_at + grace drops 0; at expires_at + grace drops 1.
        prop_assert_eq!(ledger.prune(expires_at + grace - 1), 0);
        prop_assert_eq!(ledger.prune(expires_at + grace), 1);
    }

    /// `b16_fanout_budget::ChildAllocator` enforces strict hop decrement,
    /// peer-slot overhead per forward, and non-inflation across children + local use.
    #[test]
    fn b16_child_allocator_enforces_hops_and_conservation(
        req_bytes in any::<[u8; 32]>(),
        hops in 1_u64..8,
        total_slots in 2_u64..20,
        total_work in 10_u64..500,
        child_work in 0_u64..200,
        local_work in 0_u64..200,
        deadline in 50_u64..500,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, total_slots);
        grant_vec.insert(Dimension::Work, total_work);

        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_bytes),
            vector: grant_vec,
            deadline,
        });

        // Asking for hops >= grant hops is refused as TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        too_deep.insert(Dimension::PeerSlots, 0);
        prop_assert_eq!(alloc.allocate("child-deep", too_deep, deadline - 1), Err(AllocError::TooDeep));

        // Valid child allocation with hops - 1 and bounded work.
        let cw = child_work.min(total_work);
        let mut cvec = Vector::new();
        cvec.insert(Dimension::Hops, hops - 1);
        cvec.insert(Dimension::PeerSlots, 0);
        cvec.insert(Dimension::Work, cw);

        let child_grant = alloc.allocate("child-a", cvec.clone(), deadline - 1).unwrap();
        prop_assert_eq!(child_grant.deadline, deadline);
        prop_assert_eq!(alloc.remaining().get(&Dimension::PeerSlots).copied().unwrap_or(0), total_slots - 1);
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0), total_work - cw);

        // Local consumption within remaining succeeds; exceeding remaining fails.
        let rem_work = total_work - cw;
        let lw = local_work.min(rem_work);
        let mut lvec = Vector::new();
        lvec.insert(Dimension::Work, lw);
        prop_assert_eq!(alloc.consume(&lvec, deadline - 1), Ok(()));
        prop_assert_eq!(alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0), rem_work - lw);

        let mut exceed = Vector::new();
        exceed.insert(Dimension::Work, rem_work - lw + 1);
        prop_assert_eq!(alloc.consume(&exceed, deadline - 1), Err(AllocError::Exhausted(Dimension::Work)));

        // Past deadline always refuses.
        prop_assert_eq!(alloc.allocate("child-b", cvec, deadline), Err(AllocError::Expired));
    }

    /// `b21_result_dedup::ResultSet` produces order-independent digests across
    /// distinct results and responders, rejects conflicting bodies, and
    /// `RequestCoordinator` enforces single-execution, eviction, and reauthorization.
    #[test]
    fn b21_result_set_order_independent_and_coordinator_lifecycle(
        req in any::<[u8; 32]>(),
        res_id in any::<[u8; 32]>(),
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer1 in any::<[u8; 32]>(),
        peer2 in any::<[u8; 32]>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..32),
        proof2 in prop::collection::vec(any::<u8>(), 0..32),
        now in 10_u64..1000,
    ) {
        prop_assume!(id_a != id_b && peer1 != peer2);
        let mut set1 = ResultSet::new();
        prop_assert_eq!(set1.register(id_a, body_a, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set1.register(id_a, body_a, peer2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(set1.register(id_b, body_b, peer1, proof1.clone()), Registration::New);

        // Conflicting body digest for an existing result_id is rejected without overwriting.
        let mut flipped_body = body_a;
        flipped_body[0] ^= 0xff;
        prop_assert_eq!(
            set1.register(id_a, flipped_body, peer2, vec![1, 2, 3]),
            Registration::ConflictingBody
        );

        // Opposite insertion order yields identical digest.
        let mut set2 = ResultSet::new();
        set2.register(id_b, body_b, peer1, proof1);
        set2.register(id_a, body_a, peer2, proof2);
        set2.register(id_a, body_a, peer1, set1.get(&id_a).unwrap().provenance[&peer1].clone());
        prop_assert_eq!(set1.digest(), set2.digest());

        // Reauthorization gate: denying peer2 turns Cached into ReauthorizationDenied.
        prop_assert!(reauthorize(&set1, |_| true));
        prop_assert!(!reauthorize(&set1, |p| *p != peer2));

        let expires_at = now + 50;
        let mut coord = RequestCoordinator::new(1);
        prop_assert_eq!(coord.observe(req, res_id, expires_at, now), ShortCircuit::NewWork { reservation: res_id });
        prop_assert_eq!(
            coord.observe(req, [0xff; 32], expires_at, now),
            ShortCircuit::Attached { reservation: res_id, attachments: 1 }
        );

        // Capacity=1 refuses a distinct live request as LedgerFull.
        let mut other_req = req;
        other_req[0] ^= 0x01;
        prop_assert_eq!(coord.observe(other_req, res_id, expires_at, now), ShortCircuit::LedgerFull);

        // Completing with wrong reservation fails; right reservation succeeds and is idempotent.
        let mut bad_res = res_id;
        bad_res[0] ^= 0x80;
        prop_assert_eq!(coord.complete(req, bad_res, set1.clone()), Err(DedupError::ReservationMismatch));
        prop_assert_eq!(coord.complete(req, res_id, set1.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, res_id, set1.clone()), Ok(()));

        let cached = coord.observe(req, res_id, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: set1 });
        prop_assert_eq!(cached.reauthorized(|p| *p != peer2), ShortCircuit::ReauthorizationDenied);

        // Eviction preserves tombstone so duplicates get ResultEvicted instead of rerunning.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(coord.observe(req, res_id, expires_at, now), ShortCircuit::ResultEvicted { reservation: res_id });
        prop_assert_eq!(coord.observe(req, res_id, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
