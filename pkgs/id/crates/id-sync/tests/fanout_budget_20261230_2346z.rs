//! Integration tests for `id_sync::federation::slices::b16_fanout_budget`
//! (`ScopedLedger` and `ChildAllocator`, Refs #10263).
//!
//! ABI.md drift audit (Run 20270101-131322, base 3f95dfa787f6):
//! Pure Rust `id-sync` integration test suite for `b16_fanout_budget`;
//! no `extern "C"`, `#[no_mangle]`, or Roc host/WASM linear-memory FFI
//! surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;

fn req_id(byte: u8) -> RequestId {
    RequestId([byte; 32])
}

fn res_id(byte: u8) -> ReservationId {
    [byte; 32]
}

fn vec_of(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

fn base_ledger(grace: u64) -> ScopedLedger {
    let mut limits = BTreeMap::new();
    for scope in [
        Scope::Node,
        Scope::Tenant("tenant-a".to_owned()),
        Scope::Requester("origin-1".to_owned()),
        Scope::SupplyingPeer("peer-1".to_owned()),
        Scope::Query(req_id(1)),
        Scope::Query(req_id(2)),
    ] {
        let cap = match scope {
            Scope::Node => 100,
            Scope::Tenant(_) => 80,
            Scope::Requester(_) => 60,
            Scope::SupplyingPeer(_) => 50,
            Scope::Query(_) => 40,
        };
        limits.insert((scope.clone(), Dimension::PeerSlots), cap);
        limits.insert((scope.clone(), Dimension::Work), cap * 10);
        limits.insert((scope, Dimension::Bytes), cap * 100);
    }
    ScopedLedger::new(limits, grace)
}

#[test]
fn scoped_ledger_enforces_multi_scope_atomic_reservation_and_validation() {
    let mut ledger = base_ledger(30);
    assert_eq!(ledger.grace(), 30);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.tombstone_count(), 0);
    assert_eq!(ledger.reservation_count(), 0);

    // Missing Node scope is refused with zero state mutation.
    let err = ledger.reserve(
        res_id(1),
        vec_of(&[(Dimension::PeerSlots, 5)]),
        vec![Scope::Tenant("tenant-a".to_owned())],
        1_000,
        100,
    );
    assert_eq!(err, Err(BudgetError::MissingNodeScope));
    assert_eq!(ledger.reservation_count(), 0);

    // Duplicate scope is refused.
    let dup = ledger.reserve(
        res_id(2),
        vec_of(&[(Dimension::PeerSlots, 5)]),
        vec![Scope::Node, Scope::Node],
        1_000,
        100,
    );
    assert_eq!(dup, Err(BudgetError::DuplicateScope(Scope::Node)));

    // Unconfigured scope/dimension returns NoLimit without partial mutation.
    let no_lim = ledger.reserve(
        res_id(3),
        vec_of(&[(Dimension::Hops, 2)]),
        vec![Scope::Node],
        1_000,
        100,
    );
    assert_eq!(
        no_lim,
        Err(BudgetError::NoLimit(Scope::Node, Dimension::Hops))
    );

    // Already-expired request is refused.
    let exp = ledger.reserve(
        res_id(4),
        vec_of(&[(Dimension::PeerSlots, 5)]),
        vec![Scope::Node],
        100,
        100,
    );
    assert_eq!(exp, Err(BudgetError::Expired));

    // OverCap on the tightest scope (Query cap = 40) refuses atomically.
    let scopes = vec![
        Scope::Node,
        Scope::Tenant("tenant-a".to_owned()),
        Scope::Requester("origin-1".to_owned()),
        Scope::SupplyingPeer("peer-1".to_owned()),
        Scope::Query(req_id(1)),
    ];
    let over = ledger.reserve(
        res_id(5),
        vec_of(&[(Dimension::PeerSlots, 41)]),
        scopes.clone(),
        1_000,
        100,
    );
    assert_eq!(
        over,
        Err(BudgetError::OverCap(
            Scope::Query(req_id(1)),
            Dimension::PeerSlots
        ))
    );
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);

    // Valid multi-scope reservation succeeds and updates held + available across every scope.
    let want = vec_of(&[
        (Dimension::PeerSlots, 10),
        (Dimension::Work, 150),
        (Dimension::Bytes, 2_000),
    ]);
    let granted = ledger.reserve(res_id(10), want.clone(), scopes.clone(), 1_000, 100);
    assert_eq!(granted, Ok(want.clone()));
    assert!(ledger.is_open(&res_id(10)));
    assert_eq!(ledger.open_reservation_count(), 1);
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 10);
    assert_eq!(
        ledger.available(&Scope::Node, Dimension::PeerSlots),
        Some(90)
    );
    assert_eq!(
        ledger.available(&Scope::Query(req_id(1)), Dimension::PeerSlots),
        Some(30)
    );
    assert_eq!(ledger.available(&Scope::Node, Dimension::Hops), None);

    // Idempotent retry with identical binding returns Ok without double-charging.
    let retry = ledger.reserve(res_id(10), want, scopes.clone(), 1_000, 200);
    assert!(retry.is_ok());
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 10);

    // Conflicting binding on same reservation id returns BindingConflict.
    let conflict = ledger.reserve(
        res_id(10),
        vec_of(&[(Dimension::PeerSlots, 11)]),
        scopes,
        1_000,
        200,
    );
    assert_eq!(conflict, Err(BudgetError::BindingConflict));
}

#[test]
fn scoped_ledger_use_close_expiry_reclaim_and_tombstone_pruning() {
    let mut ledger = base_ledger(50);
    let scopes = vec![Scope::Node, Scope::Query(req_id(1))];
    let id_a = res_id(20);
    let want = vec_of(&[(Dimension::PeerSlots, 30), (Dimension::Work, 200)]);
    assert!(
        ledger
            .reserve(id_a, want.clone(), scopes.clone(), 500, 100)
            .is_ok()
    );

    // Recording use outside reserved dimensions or above reserved cap fails cleanly.
    assert_eq!(
        ledger.record_use(&id_a, &vec_of(&[(Dimension::Bytes, 1)]), 200),
        Err(BudgetError::OutsideReservation(Dimension::Bytes))
    );
    assert_eq!(
        ledger.record_use(&id_a, &vec_of(&[(Dimension::PeerSlots, 31)]), 200),
        Err(BudgetError::OverReservation(Dimension::PeerSlots))
    );
    assert_eq!(
        ledger.record_use(&res_id(99), &vec_of(&[(Dimension::PeerSlots, 1)]), 200),
        Err(BudgetError::Unknown)
    );

    // Valid use moves held -> spent across every scope.
    assert_eq!(
        ledger.record_use(
            &id_a,
            &vec_of(&[(Dimension::PeerSlots, 12), (Dimension::Work, 80)]),
            250,
        ),
        Ok(())
    );
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 18);
    assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 12);
    assert_eq!(ledger.held(&Scope::Query(req_id(1)), Dimension::Work), 120);
    assert_eq!(ledger.spent(&Scope::Query(req_id(1)), Dimension::Work), 80);

    // Closing refunds only unused held; spent stays permanently charged.
    let refund = ledger.close(&id_a);
    assert_eq!(
        refund,
        Ok(vec_of(&[
            (Dimension::PeerSlots, 18),
            (Dimension::Work, 120)
        ]))
    );
    assert!(!ledger.is_open(&id_a));
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.tombstone_count(), 1);
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
    assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 12);
    assert_eq!(
        ledger.available(&Scope::Node, Dimension::PeerSlots),
        Some(88)
    );

    // Double close refunds empty vector; reusing closed reservation id is refused.
    assert_eq!(ledger.close(&id_a), Ok(Vector::new()));
    assert_eq!(
        ledger.reserve(id_a, want, scopes.clone(), 500, 300),
        Err(BudgetError::Closed)
    );
    assert_eq!(
        ledger.record_use(&id_a, &vec_of(&[(Dimension::PeerSlots, 1)]), 300),
        Err(BudgetError::Closed)
    );

    // Tombstone survives before expires_at + grace (500 + 50 = 550) and is pruned at 550.
    assert_eq!(ledger.prune(549), 0);
    assert_eq!(ledger.tombstone_count(), 1);
    assert_eq!(ledger.prune(550), 1);
    assert_eq!(ledger.tombstone_count(), 0);

    // Reserve nearly full Query(2) cap (35 of 40) with expiry 600, then at now=600 a new
    // reservation of 30 triggers automatic close_expired reclaim and succeeds.
    let q2_scopes = vec![Scope::Node, Scope::Query(req_id(2))];
    assert!(
        ledger
            .reserve(
                res_id(21),
                vec_of(&[(Dimension::PeerSlots, 35)]),
                q2_scopes.clone(),
                600,
                550
            )
            .is_ok()
    );
    assert!(
        ledger
            .reserve(
                res_id(22),
                vec_of(&[(Dimension::PeerSlots, 30)]),
                q2_scopes,
                900,
                600
            )
            .is_ok()
    );
    assert!(!ledger.is_open(&res_id(21)));
    assert!(ledger.is_open(&res_id(22)));
    // Open reservation is never pruned even far in the future.
    assert_eq!(ledger.prune(5_000), 1);
    assert!(ledger.is_open(&res_id(22)));
}

#[test]
fn child_allocator_partitions_breadth_depth_local_use_and_deadlines() {
    let grant = Grant {
        request_id: req_id(7),
        vector: vec_of(&[
            (Dimension::Hops, 2),
            (Dimension::PeerSlots, 5),
            (Dimension::Work, 100),
            (Dimension::Bytes, 1_000),
        ]),
        deadline: 1_000,
    };
    let mut alloc = ChildAllocator::new(grant.clone());
    assert_eq!(alloc.grant(), &grant);
    assert_eq!(alloc.remaining_hops(), 2);
    assert!(alloc.can_forward(999));
    assert!(!alloc.can_forward(1_000));

    // Local consume rejects Hops and expired timestamps, accepts Work/Bytes.
    assert_eq!(
        alloc.consume(&vec_of(&[(Dimension::Hops, 1)]), 500),
        Err(AllocError::OutsideGrant(Dimension::Hops))
    );
    assert_eq!(
        alloc.consume(&vec_of(&[(Dimension::Work, 10)]), 1_000),
        Err(AllocError::Expired)
    );
    assert_eq!(
        alloc.consume(
            &vec_of(&[(Dimension::Work, 20), (Dimension::Bytes, 200)]),
            500
        ),
        Ok(())
    );

    // Child requesting hops >= parent hops is TooDeep.
    let too_deep = alloc.allocate(
        "peer-a",
        vec_of(&[(Dimension::Hops, 2), (Dimension::PeerSlots, 1)]),
        500,
    );
    assert_eq!(too_deep, Err(AllocError::TooDeep));

    // Forward to peer-a with 2 child slots consumes 2 + 1 (forward slot) = 3 PeerSlots.
    let child_a_vec = vec_of(&[
        (Dimension::Hops, 1),
        (Dimension::PeerSlots, 2),
        (Dimension::Work, 40),
        (Dimension::Bytes, 400),
    ]);
    let child_a = alloc.allocate("peer-a", child_a_vec.clone(), 500);
    assert_eq!(
        child_a,
        Ok(Grant {
            request_id: req_id(7),
            vector: child_a_vec.clone(),
            deadline: 1_000,
        })
    );
    assert_eq!(alloc.children().len(), 1);
    assert_eq!(
        alloc.remaining(),
        vec_of(&[
            (Dimension::PeerSlots, 2),
            (Dimension::Work, 40),
            (Dimension::Bytes, 400),
        ])
    );

    // Idempotent retry for peer-a succeeds; altered allocation returns ChildConflict.
    assert!(alloc.allocate("peer-a", child_a_vec, 600).is_ok());
    assert_eq!(
        alloc.allocate(
            "peer-a",
            vec_of(&[(Dimension::Hops, 1), (Dimension::PeerSlots, 1)]),
            600,
        ),
        Err(AllocError::ChildConflict)
    );

    // Second child requesting 2 PeerSlots needs 2 + 1 = 3 > 2 remaining -> Exhausted.
    assert_eq!(
        alloc.allocate(
            "peer-b",
            vec_of(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 2)]),
            600,
        ),
        Err(AllocError::Exhausted(Dimension::PeerSlots))
    );

    // Leaf forward to peer-b with 1 PeerSlot uses 1 + 1 = 2 remaining slots; can_forward becomes false.
    assert!(
        alloc
            .allocate(
                "peer-b",
                vec_of(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 1)]),
                600,
            )
            .is_ok()
    );
    assert!(!alloc.can_forward(600));

    // A grant with 0 hops cannot forward at all.
    let mut leaf = ChildAllocator::new(Grant {
        request_id: req_id(8),
        vector: vec_of(&[(Dimension::Hops, 0), (Dimension::PeerSlots, 4)]),
        deadline: 1_000,
    });
    assert!(!leaf.can_forward(100));
    assert_eq!(
        leaf.allocate("peer-c", vec_of(&[(Dimension::PeerSlots, 1)]), 100),
        Err(AllocError::NoHopsLeft)
    );
}
