#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Property-based tests for `federation::slices::b15_peer_priority`,
//! `federation::slices::b16_fanout_budget`, and `receive_budget`.
//! Refs #4406, #20785.

use id_sync::federation::slices::b20_request_identity::RequestId;
use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use proptest::prelude::*;

fn trusted_policy(peer_id: &str) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class: PeerClass::AcceptSignedFrom,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #[test]
    fn b15_plan_dedupes_orders_by_priority_and_demotes_down_peers(
        req_id in any::<[u8; 32]>(),
        p1 in 0u32..50,
        p2 in 0u32..50,
        p3 in 0u32..50,
        now in 10u64..1_000,
    ) {
        let mut policies = BTreeMap::new();
        policies.insert("p1".to_owned(), trusted_policy("p1"));
        policies.insert("p2".to_owned(), trusted_policy("p2"));
        policies.insert("p3".to_owned(), trusted_policy("p3"));

        let remotes = vec![
            RemoteEntry { peer_id: "p1".to_owned(), priority: p1 },
            RemoteEntry { peer_id: "p2".to_owned(), priority: p2 },
            RemoteEntry { peer_id: "p3".to_owned(), priority: p3 },
            RemoteEntry { peer_id: "p1".to_owned(), priority: 0 }, // duplicate
            RemoteEntry { peer_id: "unknown".to_owned(), priority: 0 },
        ];

        let mut advice = RoutingAdvice::default();
        advice.down.insert("p1".to_owned());

        let planned = plan(RequestId(req_id), &remotes, &policies, &BTreeSet::new(), Some(&advice), now);
        prop_assert_eq!(planned.order.len(), 3);
        // Down peer p1 must be demoted behind healthy peers p2 and p3.
        prop_assert_eq!(planned.order.last().map(String::as_str), Some("p1"));
        prop_assert!(planned.skipped.contains(&("p1".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(planned.skipped.contains(&("unknown".to_owned(), SkipReason::NoPolicy)));

        // Search stops immediately at deadline once local answer is recorded.
        let mut search = Search::new(planned, 5, true, now + 10);
        search.record_local(Answer::NotFound).unwrap();
        prop_assert_eq!(search.next(now + 10).unwrap(), Next::Stop(StopReason::Deadline));
    }

    #[test]
    fn b16_scoped_ledger_and_child_allocator_conserve_budget_and_depth(
        res_id in any::<[u8; 32]>(),
        req_id in any::<[u8; 32]>(),
        cap_bytes in 100u64..10_000,
        want_bytes in 1u64..100,
        hops in 1u64..8,
        peer_slots in 2u64..8,
        now in 10u64..1_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Bytes), cap_bytes);
        let mut ledger = ScopedLedger::new(limits, 60);

        let mut vec_ok = Vector::new();
        vec_ok.insert(Dimension::Bytes, want_bytes);

        // Missing Scope::Node is rejected.
        prop_assert_eq!(
            ledger.reserve(res_id, vec_ok.clone(), vec![Scope::Query(RequestId(req_id))], now + 100, now),
            Err(BudgetError::MissingNodeScope)
        );

        // Valid reservation holds want_bytes and is idempotent on identical retry.
        ledger.reserve(res_id, vec_ok.clone(), vec![Scope::Node], now + 100, now).unwrap();
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want_bytes);
        ledger.reserve(res_id, vec_ok, vec![Scope::Node], now + 100, now).unwrap();
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), want_bytes);

        // Closing releases held budget back to 0.
        ledger.close(&res_id).unwrap();
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Bytes), 0);

        // ChildAllocator strictly decrements hops and refuses child_hops >= parent_hops.
        let mut grant_vec = Vector::new();
        grant_vec.insert(Dimension::Hops, hops);
        grant_vec.insert(Dimension::PeerSlots, peer_slots);
        let mut alloc = ChildAllocator::new(Grant {
            request_id: RequestId(req_id),
            vector: grant_vec,
            deadline: now + 100,
        });

        let mut too_deep = Vector::new();
        too_deep.insert(Dimension::Hops, hops);
        prop_assert_eq!(
            alloc.allocate("child-bad", too_deep, now),
            Err(AllocError::TooDeep)
        );

        let mut child_vec = Vector::new();
        child_vec.insert(Dimension::Hops, hops - 1);
        child_vec.insert(Dimension::PeerSlots, 1);
        let child_grant = alloc.allocate("child-1", child_vec, now).unwrap();
        prop_assert_eq!(child_grant.vector.get(&Dimension::Hops), Some(&(hops - 1)));
        // 1 slot for child + 1 slot for forwarding itself = 2 PeerSlots committed.
        let remaining = alloc.remaining();
        prop_assert_eq!(remaining.get(&Dimension::PeerSlots), Some(&(peer_slots - 2)));
    }

    #[test]
    fn receive_budget_is_atomic_and_checks_objects_before_bytes(
        max_objects in 1u64..100,
        max_bytes in 1u64..1_000,
        obj_step in 1u64..20,
        byte_step in 1u64..200,
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();

        // Exceeding both dimensions at once reports ObjectLimit and leaves budget untouched.
        let both_over = budget.accept_recorded(max_objects + 1, max_bytes + 1, &mut metrics);
        prop_assert_eq!(both_over, Err(ReceivePause::ObjectLimit));
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), 1);

        // Exceeding only bytes reports ByteLimit and leaves budget untouched.
        let bytes_over = budget.accept_recorded(0, max_bytes + 1, &mut metrics);
        prop_assert_eq!(bytes_over, Err(ReceivePause::ByteLimit));
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(metrics.total_pauses(), 2);

        // Valid charge subtracts exact objects and bytes.
        let o = obj_step.min(max_objects);
        let b = byte_step.min(max_bytes);
        budget.accept_recorded(o, b, &mut metrics).unwrap();
        prop_assert_eq!(budget.remaining_objects(), max_objects - o);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes - b);
        prop_assert_eq!(
            budget.is_exhausted(),
            budget.remaining_objects() == 0 || budget.remaining_bytes() == 0
        );
    }
}
