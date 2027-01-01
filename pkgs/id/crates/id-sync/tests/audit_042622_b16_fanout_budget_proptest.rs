//! Property-based audit tests for `id-sync` federation slice B16
//! (`src/federation/slices/b16_fanout_budget.rs`, Run 240,
//! `2027-01-01T04:26:22Z`, Refs #10263).
//!
//! Covers `ScopedLedger` atomic reservation conservation (`held + spent <= limit`),
//! monotonic `spent`, partial `record_use` and `close` refund accounting, retry
//! idempotency vs. `BindingConflict`, tombstone `prune` saturating grace
//! boundaries, lazy expiry reclamation on `OverCap`, and `ChildAllocator`
//! depth/breadth partitioning, deadline preservation, `can_forward`, and
//! `u64::MAX` overflow safety.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn make_vec(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

proptest! {
    /// Atomic reserve -> partial `record_use` -> `close` preserves
    /// `held + spent <= limit`, exact `available()`, monotonic `spent`,
    /// exact unused refund, and idempotent second `close`.
    #[test]
    fn scoped_ledger_conservation_and_close_refund(
        res_id in any::<[u8; 32]>(),
        req_id in any::<[u8; 32]>(),
        tenant in "[a-z]{1,12}",
        cap_slots in 1_u64..=100,
        cap_work in 1_u64..=10_000,
        cap_bytes in 1_u64..=100_000,
        want_slots_pct in 0_u64..=100,
        want_work_pct in 0_u64..=100,
        want_bytes_pct in 0_u64..=100,
        use_slots_pct in 0_u64..=100,
        use_work_pct in 0_u64..=100,
        use_bytes_pct in 0_u64..=100,
        grace in 0_u64..=1_000,
    ) {
        let want_slots = cap_slots * want_slots_pct / 100;
        let want_work = cap_work * want_work_pct / 100;
        let want_bytes = cap_bytes * want_bytes_pct / 100;

        let use_slots = want_slots * use_slots_pct / 100;
        let use_work = want_work * use_work_pct / 100;
        let use_bytes = want_bytes * use_bytes_pct / 100;

        let scopes = vec![
            Scope::Node,
            Scope::Tenant(tenant),
            Scope::Query(RequestId(req_id)),
        ];

        let mut limits = BTreeMap::new();
        for s in &scopes {
            limits.insert((s.clone(), Dimension::PeerSlots), cap_slots);
            limits.insert((s.clone(), Dimension::Work), cap_work);
            limits.insert((s.clone(), Dimension::Bytes), cap_bytes);
        }

        let mut ledger = ScopedLedger::new(limits, grace);
        prop_assert_eq!(ledger.grace(), grace);

        let vec = make_vec(&[
            (Dimension::PeerSlots, want_slots),
            (Dimension::Work, want_work),
            (Dimension::Bytes, want_bytes),
        ]);
        let reserved = ledger.reserve(res_id, vec.clone(), scopes.clone(), 100, 10).unwrap();
        prop_assert_eq!(&reserved, &vec);
        prop_assert!(ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 1);

        // Exact retry is idempotent and never double-charges held.
        let retry = ledger.reserve(res_id, vec.clone(), scopes.clone(), 100, 20).unwrap();
        prop_assert_eq!(&retry, &vec);

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::PeerSlots), want_slots);
            prop_assert_eq!(ledger.spent(s, Dimension::PeerSlots), 0);
            prop_assert_eq!(
                ledger.available(s, Dimension::PeerSlots),
                Some(cap_slots - want_slots)
            );
            prop_assert_eq!(ledger.held(s, Dimension::Work), want_work);
            prop_assert_eq!(ledger.available(s, Dimension::Work), Some(cap_work - want_work));
            prop_assert_eq!(ledger.held(s, Dimension::Bytes), want_bytes);
            prop_assert_eq!(ledger.available(s, Dimension::Bytes), Some(cap_bytes - want_bytes));
        }

        let delta = make_vec(&[
            (Dimension::PeerSlots, use_slots),
            (Dimension::Work, use_work),
            (Dimension::Bytes, use_bytes),
        ]);
        ledger.record_use(&res_id, &delta, 30).unwrap();

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::PeerSlots), want_slots - use_slots);
            prop_assert_eq!(ledger.spent(s, Dimension::PeerSlots), use_slots);
            prop_assert_eq!(ledger.held(s, Dimension::Work), want_work - use_work);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), use_work);
            prop_assert_eq!(ledger.held(s, Dimension::Bytes), want_bytes - use_bytes);
            prop_assert_eq!(ledger.spent(s, Dimension::Bytes), use_bytes);
        }

        let refund = ledger.close(&res_id).unwrap();
        prop_assert_eq!(refund.get(&Dimension::PeerSlots).copied(), Some(want_slots - use_slots));
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(want_work - use_work));
        prop_assert_eq!(refund.get(&Dimension::Bytes).copied(), Some(want_bytes - use_bytes));
        prop_assert!(!ledger.is_open(&res_id));
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Second close is idempotent and refunds nothing.
        let second_refund = ledger.close(&res_id).unwrap();
        prop_assert!(second_refund.is_empty());

        for s in &scopes {
            prop_assert_eq!(ledger.held(s, Dimension::PeerSlots), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::PeerSlots), use_slots);
            prop_assert_eq!(ledger.available(s, Dimension::PeerSlots), Some(cap_slots - use_slots));
            prop_assert_eq!(ledger.held(s, Dimension::Work), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Work), use_work);
            prop_assert_eq!(ledger.held(s, Dimension::Bytes), 0);
            prop_assert_eq!(ledger.spent(s, Dimension::Bytes), use_bytes);
        }
    }

    /// Tombstones block reopening until `prune(now)` runs at
    /// `now >= expires_at.saturating_add(grace)`, and saturating addition
    /// handles `u64::MAX` safely without panic.
    #[test]
    fn scoped_ledger_tombstone_grace_and_saturating_prune(
        res_id in any::<[u8; 32]>(),
        expires_at in 10_u64..=10_000,
        grace in 1_u64..=10_000,
    ) {
        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), 100);
        let mut ledger = ScopedLedger::new(limits, grace);

        let vec = make_vec(&[(Dimension::Work, 10)]);
        ledger.reserve(res_id, vec.clone(), vec![Scope::Node], expires_at, 1).unwrap();

        // Binding conflict with different expiry leaves reservation untouched.
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![Scope::Node], expires_at + 1, 2),
            Err(BudgetError::BindingConflict)
        );

        ledger.close(&res_id).unwrap();
        prop_assert_eq!(
            ledger.reserve(res_id, vec.clone(), vec![Scope::Node], expires_at, 2),
            Err(BudgetError::Closed)
        );

        let boundary = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(boundary - 1), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);
        prop_assert_eq!(ledger.prune(boundary), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
    }

    /// Refused `ScopedLedger` operations leave all accounting untouched, and
    /// `OverCap` lazily reclaims expired open reservations before failing.
    #[test]
    fn scoped_ledger_refusals_and_lazy_expiry_reclamation(
        id1 in any::<[u8; 32]>(),
        id2 in any::<[u8; 32]>(),
        cap in 10_u64..=1_000,
    ) {
        prop_assume!(id1 != id2);

        let mut limits = BTreeMap::new();
        limits.insert((Scope::Node, Dimension::Work), cap);
        let mut ledger = ScopedLedger::new(limits, 50);

        // MissingNodeScope & DuplicateScope & NoLimit & Expired
        let vec_work = make_vec(&[(Dimension::Work, 5)]);
        prop_assert_eq!(
            ledger.reserve(id1, vec_work.clone(), vec![Scope::Tenant("t".to_owned())], 100, 10),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(
            ledger.reserve(id1, vec_work.clone(), vec![Scope::Node, Scope::Node], 100, 10),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(
            ledger.reserve(id1, make_vec(&[(Dimension::Bytes, 1)]), vec![Scope::Node], 100, 10),
            Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
        );
        prop_assert_eq!(
            ledger.reserve(id1, vec_work, vec![Scope::Node], 10, 10),
            Err(BudgetError::Expired)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Reserve full cap until t=50, verify u64::MAX OverCap fails cleanly.
        let full = make_vec(&[(Dimension::Work, cap)]);
        ledger.reserve(id1, full.clone(), vec![Scope::Node], 50, 10).unwrap();
        prop_assert_eq!(
            ledger.reserve(
                id2,
                make_vec(&[(Dimension::Work, u64::MAX)]),
                vec![Scope::Node],
                100,
                20
            ),
            Err(BudgetError::OverCap(Scope::Node, Dimension::Work))
        );
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), cap);

        // OutsideReservation and OverReservation leave held/spent intact.
        prop_assert_eq!(
            ledger.record_use(&id1, &make_vec(&[(Dimension::Bytes, 1)]), 20),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        prop_assert_eq!(
            ledger.record_use(&id1, &make_vec(&[(Dimension::Work, u64::MAX)]), 20),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), 0);

        // At now=50, id1 is expired so id2 reclaims its held capacity lazily.
        ledger.reserve(id2, full, vec![Scope::Node], 200, 50).unwrap();
        prop_assert!(!ledger.is_open(&id1));
        prop_assert!(ledger.is_open(&id2));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), cap);
    }

    /// `ChildAllocator` conserves partitioned dimensions (including one extra
    /// `PeerSlots` per forwarded child), enforces strictly decreasing hops,
    /// preserves deadlines, and makes retries idempotent.
    #[test]
    fn child_allocator_conservation_hops_and_retry(
        req_id in any::<[u8; 32]>(),
        parent_hops in 1_u64..=8,
        total_slots in 2_u64..=32,
        total_work in 10_u64..=5_000,
        deadline in 100_u64..=10_000,
        c1_work_pct in 0_u64..=40,
        local_work_pct in 0_u64..=40,
    ) {
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: make_vec(&[
                (Dimension::Hops, parent_hops),
                (Dimension::PeerSlots, total_slots),
                (Dimension::Work, total_work),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(deadline - 1));
        prop_assert!(!alloc.can_forward(deadline));

        // TooDeep refusal when child asks for >= parent_hops.
        let too_deep = make_vec(&[(Dimension::Hops, parent_hops), (Dimension::PeerSlots, 0)]);
        prop_assert_eq!(alloc.allocate("c_deep", too_deep, 10), Err(AllocError::TooDeep));

        // Overflow refusal when child asks for u64::MAX peer slots (checked_add(1)).
        let overflow_slots =
            make_vec(&[(Dimension::Hops, parent_hops - 1), (Dimension::PeerSlots, u64::MAX)]);
        prop_assert_eq!(
            alloc.allocate("c_overflow", overflow_slots, 10),
            Err(AllocError::Exhausted(Dimension::PeerSlots))
        );

        let c1_work = total_work * c1_work_pct / 100;
        let c1_slots = (total_slots - 1) / 2;
        let c1_vec = make_vec(&[
            (Dimension::Hops, parent_hops - 1),
            (Dimension::PeerSlots, c1_slots),
            (Dimension::Work, c1_work),
        ]);
        let g1 = alloc.allocate("child-1", c1_vec.clone(), 10).unwrap();
        prop_assert_eq!(g1.request_id, RequestId(req_id));
        prop_assert_eq!(g1.deadline, deadline);
        prop_assert_eq!(&g1.vector, &c1_vec);

        // Idempotent retry returns identical Grant without consuming extra slot.
        let g1_retry = alloc.allocate("child-1", c1_vec, 15).unwrap();
        prop_assert_eq!(&g1_retry, &g1);

        // Different vector for same child is a ChildConflict.
        let conflict_vec =
            make_vec(&[(Dimension::Hops, parent_hops - 1), (Dimension::Work, c1_work + 1)]);
        prop_assert_eq!(
            alloc.allocate("child-1", conflict_vec, 15),
            Err(AllocError::ChildConflict)
        );

        // Local consume cannot name Dimension::Hops.
        prop_assert_eq!(
            alloc.consume(&make_vec(&[(Dimension::Hops, 1)]), 20),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );

        let local_work = total_work * local_work_pct / 100;
        alloc.consume(&make_vec(&[(Dimension::Work, local_work)]), 20).unwrap();

        let rem = alloc.remaining();
        prop_assert_eq!(rem.get(&Dimension::Hops), None);
        prop_assert_eq!(
            rem.get(&Dimension::Work).copied(),
            Some(total_work - c1_work - local_work)
        );
        prop_assert_eq!(rem.get(&Dimension::PeerSlots).copied(), Some(total_slots - c1_slots - 1));
        prop_assert_eq!(alloc.children().len(), 1);
        prop_assert_eq!(
            alloc.can_forward(20),
            rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) > 0
        );
    }
}

#[test]
fn child_allocator_zero_hops_refuses_forward() {
    let grant = Grant {
        request_id: RequestId([7; 32]),
        vector: make_vec(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 4)]),
        deadline: 100,
    };
    let mut alloc = ChildAllocator::new(grant);
    assert!(!alloc.can_forward(10));
    assert_eq!(
        alloc.allocate("child", make_vec(&[(Dimension::PeerSlots, 1)]), 10),
        Err(AllocError::NoHopsLeft)
    );
}
