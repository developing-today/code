#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Property-based tests for federation slices:
//! - `b20_request_identity` (canonical binding digest, RequestId derivation, DedupLedger lifecycle)
//! - `b15_peer_priority` (deterministic priority ordering, skip reasons, local-first Search state machine)
//! - `b16_fanout_budget` (atomic multi-scope ScopedLedger reservations, ChildAllocator sub-grant invariants)

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupLedger, QueryBinding, RequestId, RequestIdentity,
};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn arb_query_binding() -> impl Strategy<Value = QueryBinding> {
    (
        any::<[u8; 32]>(),
        prop::collection::vec(any::<u8>(), 0..=24),
        0u64..=100_000,
        1u64..=10_000,
        1u32..=16,
    )
        .prop_map(|(query_digest, scope, issued_at, ttl, initial_max_hops)| {
            QueryBinding {
                query_digest,
                scope,
                issued_at,
                expires_at: issued_at + ttl,
                initial_max_hops,
            }
        })
}

fn make_query_policy(peer_id: &str, class: PeerClass) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: ops,
        relay_granted: false,
        scope: "scope-1".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn b20_request_id_deterministic_and_sensitive_to_inputs(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        binding in arb_query_binding(),
    ) {
        let id1 = RequestId::derive(&origin, &nonce, &binding);
        let id2 = RequestId::derive(&origin, &nonce, &binding);
        prop_assert_eq!(id1, id2);

        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        prop_assert_eq!(identity.id, id1);
        prop_assert!(identity.binding_is_valid());

        // Flipping a bit in nonce changes the derived RequestId.
        let mut flipped_nonce = nonce;
        flipped_nonce[0] ^= 0x01;
        let id_diff = RequestId::derive(&origin, &flipped_nonce, &binding);
        prop_assert_ne!(id1, id_diff);
    }

    #[test]
    fn b20_dedup_ledger_lifecycle_and_cycle_detection(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        local_peer in any::<[u8; 32]>(),
        outcome in any::<[u8; 32]>(),
        binding in arb_query_binding(),
    ) {
        let now = binding.issued_at;
        let identity = RequestIdentity::new(origin, nonce, binding.clone());
        let mut ledger = DedupLedger::new(8, 30);

        // Path containing local_peer triggers Cycle before admission.
        prop_assert_eq!(
            ledger.observe_with_path(&identity, &[local_peer], &local_peer, now),
            Classification::Cycle
        );
        prop_assert!(ledger.is_empty());

        // First observation is New; repeat while in-flight is DuplicateInFlight.
        prop_assert_eq!(ledger.observe(&identity, now), Classification::New);
        prop_assert_eq!(ledger.len(), 1);
        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateInFlight
        );

        // Completing caches the outcome and classifies repeats as DuplicateCompleted.
        prop_assert_eq!(ledger.complete(&identity, outcome), Ok(()));
        prop_assert_eq!(ledger.cached_outcome(&identity.id), Some(outcome));
        prop_assert_eq!(
            ledger.observe(&identity, now),
            Classification::DuplicateCompleted
        );

        // After expires_at + cleanup_grace_secs, prune reclaims the entry.
        let pruned = ledger.prune(binding.expires_at + 30);
        prop_assert_eq!(pruned, 1);
        prop_assert!(ledger.is_empty());
    }

    #[test]
    fn b15_plan_orders_by_priority_and_enforces_local_first_search(
        req_id_bytes in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0u32..=100, 1..=6),
        deadline in 100u64..=10_000,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for (i, &prio) in priorities.iter().enumerate() {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: prio,
            });
            policies.insert(pid.clone(), make_query_policy(&pid, PeerClass::FullyTrusted));
        }
        // Append a duplicate of peer-0 to verify DuplicateEntry skip.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });

        let disabled = BTreeSet::new();
        let advice = RoutingAdvice {
            down: BTreeSet::new(),
        };
        let p = plan(
            RequestId(req_id_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            50,
        );

        prop_assert_eq!(p.order.len(), priorities.len());
        prop_assert!(p.skipped.contains(&("peer-0".to_owned(), SkipReason::DuplicateEntry)));

        // Verify non-decreasing priority order across planned remotes.
        let prio_map: BTreeMap<String, u32> = priorities
            .iter()
            .enumerate()
            .map(|(i, &pr)| (format!("peer-{i}"), pr))
            .collect();
        for pair in p.order.windows(2) {
            prop_assert!(prio_map[&pair[0]] <= prio_map[&pair[1]]);
        }

        // Calling next() before record_local() must fail with LocalNotFirst.
        let mut search = Search::new(p.clone(), 10, false, deadline);
        prop_assert_eq!(search.next(50), Err(SearchError::LocalNotFirst));

        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );

        // At or after deadline, search stops with StopReason::Deadline.
        prop_assert_eq!(search.next(deadline), Ok(Next::Stop(StopReason::Deadline)));
    }

    #[test]
    fn b16_scoped_ledger_atomic_reserve_and_release_conservation(
        res_id in any::<[u8; 32]>(),
        node_cap in 10u64..=500,
        req_hops in 1u64..=5,
        req_work in 1u64..=10,
        use_work in 0u64..=10,
        now in 0u64..=10_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Hops), node_cap);
        limits.insert((Scope::Node, Dimension::Work), node_cap);

        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec = Vector::new();
        vec.insert(Dimension::Hops, req_hops);
        vec.insert(Dimension::Work, req_work);

        // Omitting Scope::Node must be rejected with MissingNodeScope.
        prop_assert_eq!(
            ledger.reserve(
                res_id,
                vec.clone(),
                vec![Scope::Requester("req-1".to_owned())],
                now + 100,
                now,
            ),
            Err(BudgetError::MissingNodeScope)
        );

        // Reserve against Scope::Node succeeds and holds the requested vector.
        let reserved = ledger
            .reserve(res_id, vec.clone(), vec![Scope::Node], now + 100, now)
            .unwrap();
        prop_assert_eq!(reserved, vec);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), req_work);

        let bounded_use = use_work.min(req_work);
        let mut delta = Vector::new();
        delta.insert(Dimension::Work, bounded_use);
        prop_assert_eq!(ledger.record_use(&res_id, &delta, now), Ok(()));
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), bounded_use);

        // Closing releases held capacity while preserving spent totals.
        let unused = ledger.close(&res_id).unwrap();
        prop_assert_eq!(unused.get(&Dimension::Work).copied().unwrap_or(0), req_work - bounded_use);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), bounded_use);
    }

    #[test]
    fn b16_child_allocator_never_exceeds_parent_grant_and_decrements_hops(
        req_id_bytes in any::<[u8; 32]>(),
        parent_hops in 2u64..=10,
        parent_work in 20u64..=200,
        child_work in 1u64..=20,
        deadline in 100u64..=10_000,
    ) {
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, parent_hops);
        grant_vec.insert(Dimension::Work, parent_work);
        // Production ChildAllocator::allocate charges PeerSlots (the forward
        // itself costs a slot, b16:479) and check() refuses dimensions the
        // grant does not carry (OutsideGrant) — the grant must carry PeerSlots.
        grant_vec.insert(Dimension::PeerSlots, 4);

        let grant = Grant {
            request_id: RequestId(req_id_bytes),
            vector: grant_vec,
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);

        // Requesting child hops >= parent_hops must fail with TooDeep.
        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, parent_hops);
        too_deep.insert(Dimension::Work, child_work);
        prop_assert_eq!(
            alloc.allocate("child-bad", too_deep, 50),
            Err(AllocError::TooDeep)
        );

        // Valid child grant strictly decrements hops and deducts work from remaining.
        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, parent_hops - 1);
        child_vec.insert(Dimension::Work, child_work);
        let sub = alloc.allocate("child-1", child_vec, 50).unwrap();
        prop_assert_eq!(sub.deadline, deadline);
        prop_assert_eq!(
            alloc.remaining().get(&Dimension::Work).copied().unwrap_or(0),
            parent_work - child_work
        );

        // At or after deadline, allocation fails with Expired.
        let mut late_vec = Vector::new();
        late_vec.insert(Dimension::Hops, 1);
        late_vec.insert(Dimension::Work, 1);
        prop_assert_eq!(
            alloc.allocate("child-late", late_vec, deadline),
            Err(AllocError::Expired)
        );
    }
}
