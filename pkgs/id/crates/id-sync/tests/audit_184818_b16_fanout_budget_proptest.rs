//! Property-based audit tests for `id_sync::federation::slices::b16_fanout_budget` (Run 206).
//!
//! Covers `ScopedLedger` cap conservation, monotonic spend, idempotent retries,
//! conflict/close/expiry/tombstone pruning, and `ChildAllocator` breadth × depth
//! tree budget conservation and hop propagation.
//!
//! ## ABI.md Boundary Note
//! Federation B16 fanout-budget property tests in `id-sync` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `1108a4e57a6f623c7c4b6a358bbc6f736994f08d` (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use proptest::prelude::*;

fn vec_from(pairs: &[(Dimension, u64)]) -> Vector {
    pairs.iter().copied().collect()
}

fn default_limits(cap: u64) -> BTreeMap<(Scope, Dimension), u64> {
    let mut limits = BTreeMap::new();
    for scope in [
        Scope::Node,
        Scope::Tenant(String::from("tenant-a")),
        Scope::Requester(String::from("req-1")),
    ] {
        for dim in [
            Dimension::Hops,
            Dimension::PeerSlots,
            Dimension::Work,
            Dimension::Bytes,
        ] {
            limits.insert((scope.clone(), dim), cap);
        }
    }
    limits
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn scoped_ledger_enforces_scope_validation_idempotency_and_conflicts(
        id in any::<ReservationId>(),
        work in 1_u64..=50_u64,
        bytes in 1_u64..=50_u64,
        expires_at in 10_u64..=1_000_u64,
        grace in 0_u64..=100_u64,
    ) {
        let mut ledger = ScopedLedger::new(default_limits(100), grace);
        prop_assert_eq!(ledger.grace(), grace);
        let req_vec = vec_from(&[(Dimension::Work, work), (Dimension::Bytes, bytes)]);
        let tenant = Scope::Tenant(String::from("tenant-a"));

        // Missing Scope::Node must be rejected with zero mutation.
        prop_assert_eq!(
            ledger.reserve(id, req_vec.clone(), vec![tenant.clone()], expires_at, 0),
            Err(BudgetError::MissingNodeScope)
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Duplicate scope must be rejected with zero mutation.
        prop_assert_eq!(
            ledger.reserve(
                id,
                req_vec.clone(),
                vec![Scope::Node, Scope::Node],
                expires_at,
                0,
            ),
            Err(BudgetError::DuplicateScope(Scope::Node))
        );
        prop_assert_eq!(ledger.reservation_count(), 0);

        // Unconfigured scope returns NoLimit.
        let unknown_peer = Scope::SupplyingPeer(String::from("unconfigured"));
        prop_assert_eq!(
            ledger.reserve(
                id,
                req_vec.clone(),
                vec![Scope::Node, unknown_peer.clone()],
                expires_at,
                0,
            ),
            Err(BudgetError::NoLimit(unknown_peer, Dimension::Work))
        );

        // Expired at creation (now >= expires_at) must be rejected.
        prop_assert_eq!(
            ledger.reserve(
                id,
                req_vec.clone(),
                vec![Scope::Node, tenant.clone()],
                expires_at,
                expires_at,
            ),
            Err(BudgetError::Expired)
        );

        // Valid reservation succeeds and accounts held identically across all scopes.
        let scopes = vec![Scope::Node, tenant.clone()];
        let granted = ledger
            .reserve(id, req_vec.clone(), scopes.clone(), expires_at, 0)
            .expect("valid reserve");
        prop_assert_eq!(&granted, &req_vec);
        prop_assert!(ledger.is_open(&id));
        prop_assert_eq!(ledger.open_reservation_count(), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);
        prop_assert_eq!(ledger.held(&tenant, Dimension::Work), work);
        prop_assert_eq!(ledger.available(&Scope::Node, Dimension::Work), Some(100 - work));

        // Exact retry is idempotent and does not double-charge.
        let retry = ledger
            .reserve(id, req_vec.clone(), scopes.clone(), expires_at, 1)
            .expect("idempotent retry");
        prop_assert_eq!(retry, req_vec);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), work);

        // Conflicting binding on same id is rejected.
        let alt_vec = vec_from(&[(Dimension::Work, work + 1), (Dimension::Bytes, bytes)]);
        prop_assert_eq!(
            ledger.reserve(id, alt_vec, scopes, expires_at, 1),
            Err(BudgetError::BindingConflict)
        );
    }

    #[test]
    fn scoped_ledger_record_use_close_refund_and_tombstone_prune(
        id in any::<ReservationId>(),
        reserved_work in 1_u64..=100_u64,
        used_frac in 0_u64..=100_u64,
        expires_at in 10_u64..=500_u64,
        grace in 1_u64..=100_u64,
    ) {
        let mut ledger = ScopedLedger::new(default_limits(200), grace);
        let tenant = Scope::Tenant(String::from("tenant-a"));
        let scopes = vec![Scope::Node, tenant.clone()];
        let req_vec = vec_from(&[(Dimension::Work, reserved_work)]);

        ledger
            .reserve(id, req_vec.clone(), scopes.clone(), expires_at, 0)
            .expect("reserve");

        let use_amt = (reserved_work.saturating_mul(used_frac)) / 100;
        // Recording unreserved dimension fails with OutsideReservation.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_from(&[(Dimension::Bytes, 1)]), 1),
            Err(BudgetError::OutsideReservation(Dimension::Bytes))
        );
        // Recording over reserved amount fails with OverReservation.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_from(&[(Dimension::Work, reserved_work + 1)]), 1),
            Err(BudgetError::OverReservation(Dimension::Work))
        );
        // Recording at or past expiry fails with Expired.
        prop_assert_eq!(
            ledger.record_use(&id, &vec_from(&[(Dimension::Work, use_amt)]), expires_at),
            Err(BudgetError::Expired)
        );

        // Valid use moves amount from held -> spent across every scope.
        ledger
            .record_use(&id, &vec_from(&[(Dimension::Work, use_amt)]), 1)
            .expect("record_use");
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.spent(&tenant, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), reserved_work - use_amt);

        // Close refunds strictly the unused held portion; spent stays charged.
        let refund = ledger.close(&id).expect("close");
        prop_assert_eq!(refund.get(&Dimension::Work).copied(), Some(reserved_work - use_amt));
        prop_assert!(!ledger.is_open(&id));
        prop_assert_eq!(ledger.held(&Scope::Node, Dimension::Work), 0);
        prop_assert_eq!(ledger.spent(&Scope::Node, Dimension::Work), use_amt);
        prop_assert_eq!(ledger.open_reservation_count(), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        // Closing again refunds nothing.
        prop_assert!(ledger.close(&id).expect("second close").is_empty());

        // Reopening a closed reservation while tombstoned fails with Closed.
        prop_assert_eq!(
            ledger.reserve(id, req_vec, scopes, expires_at, 2),
            Err(BudgetError::Closed)
        );

        // Tombstone survives before expires_at + grace and is dropped at expires_at + grace.
        let prune_before = expires_at.saturating_add(grace).saturating_sub(1);
        prop_assert_eq!(ledger.prune(prune_before), 0);
        prop_assert_eq!(ledger.tombstone_count(), 1);

        let prune_at = expires_at.saturating_add(grace);
        prop_assert_eq!(ledger.prune(prune_at), 1);
        prop_assert_eq!(ledger.tombstone_count(), 0);
        prop_assert_eq!(ledger.reservation_count(), 0);
    }

    #[test]
    fn scoped_ledger_maintains_cap_and_monotonic_spend_under_random_ops(
        cap in 20_u64..=80_u64,
        ops in prop::collection::vec((0_u8..4_u8, 0_u8..5_u8, 1_u64..=30_u64, 0_u64..=40_u64), 1..=36),
    ) {
        let mut ledger = ScopedLedger::new(default_limits(cap), 5);
        let tenant = Scope::Tenant(String::from("tenant-a"));
        let scopes = vec![Scope::Node, tenant.clone()];
        let mut prev_spent = 0_u64;

        for (op_kind, slot, amt, ts) in ops {
            let mut id = [0_u8; 32];
            id[0] = slot;
            match op_kind {
                0 => {
                    let _ = ledger.reserve(
                        id,
                        vec_from(&[(Dimension::Work, amt)]),
                        scopes.clone(),
                        ts.saturating_add(10),
                        ts,
                    );
                }
                1 => {
                    let _ = ledger.record_use(&id, &vec_from(&[(Dimension::Work, amt)]), ts);
                }
                2 => {
                    let _ = ledger.close(&id);
                }
                _ => {
                    let _ = ledger.close_expired(ts);
                    let _ = ledger.prune(ts);
                }
            }

            for scope in [&Scope::Node, &tenant] {
                let held = ledger.held(scope, Dimension::Work);
                let spent = ledger.spent(scope, Dimension::Work);
                prop_assert!(held.saturating_add(spent) <= cap);
                prop_assert_eq!(
                    ledger.available(scope, Dimension::Work),
                    Some(cap - held - spent)
                );
            }
            let node_spent = ledger.spent(&Scope::Node, Dimension::Work);
            prop_assert!(node_spent >= prev_spent);
            prev_spent = node_spent;
            prop_assert_eq!(
                ledger.open_reservation_count() + ledger.tombstone_count(),
                ledger.reservation_count()
            );
        }
    }

    #[test]
    fn child_allocator_conserves_breadth_work_bytes_and_strictly_decreases_hops(
        req_id in any::<[u8; 32]>(),
        parent_hops in 1_u64..=8_u64,
        parent_slots in 2_u64..=12_u64,
        parent_work in 10_u64..=200_u64,
        parent_bytes in 10_u64..=200_u64,
        deadline in 20_u64..=500_u64,
        child_requests in prop::collection::vec((0_u8..6_u8, 0_u64..=8_u64, 0_u64..=4_u64, 0_u64..=40_u64), 1..=12),
    ) {
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: vec_from(&[
                (Dimension::Hops, parent_hops),
                (Dimension::PeerSlots, parent_slots),
                (Dimension::Work, parent_work),
                (Dimension::Bytes, parent_bytes),
            ]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant.clone());
        prop_assert_eq!(alloc.grant(), &grant);
        prop_assert_eq!(alloc.remaining_hops(), parent_hops);
        prop_assert!(alloc.can_forward(0));
        prop_assert!(!alloc.can_forward(deadline));

        // Consuming Hops locally is always forbidden.
        prop_assert_eq!(
            alloc.consume(&vec_from(&[(Dimension::Hops, 1)]), 0),
            Err(AllocError::OutsideGrant(Dimension::Hops))
        );
        // Allocating at or past deadline is always Expired.
        prop_assert_eq!(
            alloc.allocate("late-child", vec_from(&[(Dimension::Hops, 0)]), deadline),
            Err(AllocError::Expired)
        );
        // Asking for >= parent_hops is always TooDeep.
        prop_assert_eq!(
            alloc.allocate("too-deep", vec_from(&[(Dimension::Hops, parent_hops)]), 0),
            Err(AllocError::TooDeep)
        );

        let mut local_work = 0_u64;
        for (child_idx, want_hops, want_slots, want_work) in child_requests {
            let child_name = format!("peer-{child_idx}");
            let child_vec = vec_from(&[
                (Dimension::Hops, want_hops),
                (Dimension::PeerSlots, want_slots),
                (Dimension::Work, want_work),
            ]);
            let already_exists = alloc.children().contains_key(&child_name);
            let res = alloc.allocate(&child_name, child_vec.clone(), 1);
            match res {
                Ok(child_grant) => {
                    prop_assert_eq!(child_grant.request_id, RequestId(req_id));
                    prop_assert_eq!(child_grant.deadline, deadline);
                    prop_assert_eq!(&child_grant.vector, &child_vec);
                    prop_assert!(want_hops < parent_hops);
                    // Idempotent retry returns the exact same grant.
                    prop_assert_eq!(
                        alloc.allocate(&child_name, child_vec.clone(), 1),
                        Ok(child_grant)
                    );
                    // Conflicting allocation for same child returns ChildConflict.
                    let mut conflict_vec = child_vec;
                    conflict_vec.insert(Dimension::Work, want_work.saturating_add(1));
                    prop_assert_eq!(
                        alloc.allocate(&child_name, conflict_vec, 1),
                        Err(AllocError::ChildConflict)
                    );
                }
                Err(AllocError::TooDeep) => {
                    prop_assert!(!already_exists && want_hops >= parent_hops);
                }
                Err(AllocError::ChildConflict) => {
                    prop_assert!(already_exists);
                }
                Err(AllocError::Exhausted(_)) => {}
                Err(other) => {
                    prop_assert!(false, "unexpected allocation error: {other:?}");
                }
            }

            // Try a small local consume of 1 work unit.
            if alloc.consume(&vec_from(&[(Dimension::Work, 1)]), 1).is_ok() {
                local_work = local_work.saturating_add(1);
            }

            // Verify exact conservation law across all non-hop dimensions.
            let rem = alloc.remaining();
            let sum_slots: u64 = alloc
                .children()
                .values()
                .filter_map(|v| v.get(&Dimension::PeerSlots))
                .sum();
            let sum_work: u64 = alloc
                .children()
                .values()
                .filter_map(|v| v.get(&Dimension::Work))
                .sum();
            let forwards = u64::try_from(alloc.children().len()).unwrap();
            prop_assert_eq!(
                sum_slots + forwards + rem.get(&Dimension::PeerSlots).copied().unwrap_or(0),
                parent_slots
            );
            prop_assert_eq!(
                sum_work + local_work + rem.get(&Dimension::Work).copied().unwrap_or(0),
                parent_work
            );
            prop_assert_eq!(rem.get(&Dimension::Bytes).copied(), Some(parent_bytes));
            prop_assert!(!rem.contains_key(&Dimension::Hops));
            prop_assert_eq!(
                alloc.can_forward(1),
                rem.get(&Dimension::PeerSlots).copied().unwrap_or(0) > 0
            );
        }
    }

    #[test]
    fn child_allocator_with_zero_hops_refuses_all_forwards(
        req_id in any::<[u8; 32]>(),
        slots in 1_u64..=10_u64,
        deadline in 10_u64..=100_u64,
    ) {
        let grant = Grant {
            request_id: RequestId(req_id),
            vector: vec_from(&[(Dimension::Hops, 0), (Dimension::PeerSlots, slots)]),
            deadline,
        };
        let mut alloc = ChildAllocator::new(grant);
        prop_assert_eq!(alloc.remaining_hops(), 0);
        prop_assert!(!alloc.can_forward(0));
        prop_assert_eq!(
            alloc.allocate("child-0", vec_from(&[(Dimension::Hops, 0)]), 0),
            Err(AllocError::NoHopsLeft)
        );
    }
}
