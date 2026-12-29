//! Scale, backpressure, and conservation tests for federation slice B16 (`b16_fanout_budget`).

#![allow(missing_docs)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, ReservationId, Scope, ScopedLedger,
    Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;

fn vec_of(entries: &[(Dimension, u64)]) -> Vector {
    entries.iter().copied().collect()
}

const fn rid(tag: u8) -> ReservationId {
    [tag; 32]
}

#[test]
fn scoped_ledger_lazy_evicts_expired_reservations_under_burst_pressure() -> Result<(), BudgetError>
{
    let tenant = Scope::Tenant("tenant-alpha".to_owned());
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::Work), 100);
    limits.insert((tenant.clone(), Dimension::Work), 60);

    let mut ledger = ScopedLedger::new(limits, 25);
    let scopes = vec![tenant.clone(), Scope::Node];

    // Fill tenant cap completely (60 / 60).
    ledger.reserve(
        rid(1),
        vec_of(&[(Dimension::Work, 60)]),
        scopes.clone(),
        50,
        10,
    )?;
    ledger.record_use(&rid(1), &vec_of(&[(Dimension::Work, 20)]), 20)?;
    assert_eq!(ledger.held(&tenant, Dimension::Work), 40);
    assert_eq!(ledger.spent(&tenant, Dimension::Work), 20);
    assert_eq!(ledger.available(&tenant, Dimension::Work), Some(0));

    // Before expiry, a new burst reservation is refused without mutating state.
    let err = ledger.reserve(
        rid(2),
        vec_of(&[(Dimension::Work, 30)]),
        scopes.clone(),
        90,
        49,
    );
    assert_eq!(
        err,
        Err(BudgetError::OverCap(tenant.clone(), Dimension::Work))
    );
    assert_eq!(ledger.open_reservation_count(), 1);
    assert_eq!(ledger.tombstone_count(), 0);

    // At expiry (now == 50), reserve lazily closes expired reservations, refunding unused held (40)
    // while keeping spent (20) permanently charged.
    ledger.reserve(rid(2), vec_of(&[(Dimension::Work, 30)]), scopes, 90, 50)?;
    assert!(!ledger.is_open(&rid(1)));
    assert!(ledger.is_open(&rid(2)));
    assert_eq!(ledger.open_reservation_count(), 1);
    assert_eq!(ledger.tombstone_count(), 1);
    assert_eq!(ledger.spent(&tenant, Dimension::Work), 20);
    assert_eq!(ledger.held(&tenant, Dimension::Work), 30);
    assert_eq!(ledger.available(&tenant, Dimension::Work), Some(10));
    Ok(())
}

#[test]
fn scoped_ledger_tombstone_grace_blocks_reopen_until_pruned() -> Result<(), BudgetError> {
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::Bytes), 1024);

    let mut ledger = ScopedLedger::new(limits, 40);
    let want = vec_of(&[(Dimension::Bytes, 256)]);

    ledger.reserve(rid(10), want.clone(), vec![Scope::Node], 100, 10)?;
    ledger.reserve(rid(11), want.clone(), vec![Scope::Node], 200, 10)?;
    let refund = ledger.close(&rid(10))?;
    assert_eq!(refund, want);
    assert_eq!(ledger.tombstone_count(), 1);

    // Idempotent second close refunds nothing.
    assert_eq!(ledger.close(&rid(10))?, Vector::new());

    // Reopening the closed id within grace window fails with Closed.
    assert_eq!(
        ledger.reserve(rid(10), want.clone(), vec![Scope::Node], 100, 120),
        Err(BudgetError::Closed)
    );
    // Pruning before expires_at + grace (140) drops nothing.
    assert_eq!(ledger.prune(139), 0);
    assert_eq!(ledger.tombstone_count(), 1);

    // Pruning at expires_at + grace drops the tombstone but keeps the open reservation.
    assert_eq!(ledger.prune(140), 1);
    assert_eq!(ledger.tombstone_count(), 0);
    assert_eq!(ledger.open_reservation_count(), 1);
    assert!(ledger.is_open(&rid(11)));
    Ok(())
}

#[test]
fn scoped_ledger_refusals_preserve_invariants_atomically() -> Result<(), BudgetError> {
    let query = Scope::Query(RequestId([3u8; 32]));
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::PeerSlots), 8);
    limits.insert((query.clone(), Dimension::PeerSlots), 8);

    let mut ledger = ScopedLedger::new(limits, 10);
    let want = vec_of(&[(Dimension::PeerSlots, 4)]);

    assert_eq!(
        ledger.reserve(rid(20), want.clone(), vec![query.clone()], 50, 0),
        Err(BudgetError::MissingNodeScope)
    );
    assert_eq!(
        ledger.reserve(rid(20), want.clone(), vec![Scope::Node, Scope::Node], 50, 0),
        Err(BudgetError::DuplicateScope(Scope::Node))
    );
    assert_eq!(
        ledger.reserve(
            rid(20),
            vec_of(&[(Dimension::Bytes, 16)]),
            vec![Scope::Node],
            50,
            0
        ),
        Err(BudgetError::NoLimit(Scope::Node, Dimension::Bytes))
    );
    assert_eq!(ledger.reservation_count(), 0);

    // Valid reservation + idempotent retry + binding conflict check.
    let scopes = vec![query, Scope::Node];
    assert_eq!(
        ledger.reserve(rid(20), want.clone(), scopes.clone(), 50, 5)?,
        want
    );
    assert_eq!(
        ledger.reserve(rid(20), want, scopes.clone(), 50, 6)?,
        vec_of(&[(Dimension::PeerSlots, 4)])
    );
    assert_eq!(
        ledger.reserve(rid(20), vec_of(&[(Dimension::PeerSlots, 3)]), scopes, 50, 6),
        Err(BudgetError::BindingConflict)
    );

    // Recording use outside reserved dimensions or above reservation fails cleanly.
    assert_eq!(
        ledger.record_use(&rid(20), &vec_of(&[(Dimension::Work, 1)]), 10),
        Err(BudgetError::OutsideReservation(Dimension::Work))
    );
    assert_eq!(
        ledger.record_use(&rid(20), &vec_of(&[(Dimension::PeerSlots, 5)]), 10),
        Err(BudgetError::OverReservation(Dimension::PeerSlots))
    );
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 4);
    assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 0);
    Ok(())
}

#[test]
fn child_allocator_enforces_breadth_depth_conservation_and_retry() -> Result<(), AllocError> {
    let grant = Grant {
        request_id: RequestId([9u8; 32]),
        vector: vec_of(&[
            (Dimension::Hops, 3),
            (Dimension::PeerSlots, 5),
            (Dimension::Work, 100),
            (Dimension::Bytes, 1000),
        ]),
        deadline: 500,
    };
    let mut alloc = ChildAllocator::new(grant);
    assert!(alloc.can_forward(100));

    // Rejects child asking for >= parent hops.
    assert_eq!(
        alloc.allocate("peer-deep", vec_of(&[(Dimension::Hops, 3)]), 100),
        Err(AllocError::TooDeep)
    );
    // Rejects consuming Hops locally.
    assert_eq!(
        alloc.consume(&vec_of(&[(Dimension::Hops, 1)]), 100),
        Err(AllocError::OutsideGrant(Dimension::Hops))
    );

    // Local work consumes from shared budget.
    alloc.consume(
        &vec_of(&[(Dimension::Work, 25), (Dimension::Bytes, 200)]),
        100,
    )?;

    // Forward to child-1 with 2 hops, 2 peer slots (+1 slot for the forward itself = 3).
    let c1_vec = vec_of(&[
        (Dimension::Hops, 2),
        (Dimension::PeerSlots, 2),
        (Dimension::Work, 40),
        (Dimension::Bytes, 500),
    ]);
    let g1 = alloc.allocate("peer-1", c1_vec.clone(), 120)?;
    assert_eq!(g1.deadline, 500);
    assert_eq!(g1.vector, c1_vec);

    // Idempotent retry returns the exact same grant; differing vector is a ChildConflict.
    assert_eq!(alloc.allocate("peer-1", c1_vec, 125)?, g1);
    assert_eq!(
        alloc.allocate("peer-1", vec_of(&[(Dimension::Hops, 1)]), 125),
        Err(AllocError::ChildConflict)
    );

    // Remaining: PeerSlots = 5 - (2 + 1) = 2, Work = 100 - 25 - 40 = 35, Bytes = 300.
    let rem = alloc.remaining();
    assert_eq!(rem.get(&Dimension::PeerSlots), Some(&2));
    assert_eq!(rem.get(&Dimension::Work), Some(&35));
    assert_eq!(rem.get(&Dimension::Bytes), Some(&300));

    // Second child requesting 2 peer slots needs 3 total (2 + 1 forward) -> Exhausted.
    assert_eq!(
        alloc.allocate(
            "peer-2",
            vec_of(&[(Dimension::Hops, 1), (Dimension::PeerSlots, 2)]),
            130
        ),
        Err(AllocError::Exhausted(Dimension::PeerSlots))
    );

    // Deadline expiry stops both allocation and local consumption.
    assert!(!alloc.can_forward(500));
    assert_eq!(
        alloc.allocate("peer-2", vec_of(&[(Dimension::Hops, 1)]), 500),
        Err(AllocError::Expired)
    );
    assert_eq!(
        alloc.consume(&vec_of(&[(Dimension::Work, 1)]), 500),
        Err(AllocError::Expired)
    );
    Ok(())
}
