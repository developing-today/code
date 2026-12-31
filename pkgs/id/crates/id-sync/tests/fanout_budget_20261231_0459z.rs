//! Contract tests for `id_sync::federation::slices::b16_fanout_budget` (#10263).

use std::collections::BTreeMap;

use id_sync::federation::slices::b16_fanout_budget::{
    AllocError, BudgetError, ChildAllocator, Dimension, Grant, Scope, ScopedLedger, Vector,
};
use id_sync::federation::slices::b20_request_identity::RequestId;

fn vec_of(pairs: &[(Dimension, u64)]) -> Vector {
    pairs.iter().copied().collect()
}

#[test]
fn scoped_ledger_atomic_refusals_and_idempotent_retry() -> Result<(), BudgetError> {
    let tenant = Scope::Tenant(String::from("tenant-a"));
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::PeerSlots), 10);
    limits.insert((Scope::Node, Dimension::Bytes), 1_000);
    limits.insert((tenant.clone(), Dimension::PeerSlots), 6);
    limits.insert((tenant.clone(), Dimension::Bytes), 600);

    let mut ledger = ScopedLedger::new(limits, 30);
    assert_eq!(ledger.grace(), 30);
    assert_eq!(ledger.open_reservation_count(), 0);
    assert_eq!(ledger.tombstone_count(), 0);

    // Duplicate scope and missing Scope::Node are refused atomically.
    assert_eq!(
        ledger.reserve(
            [1u8; 32],
            vec_of(&[(Dimension::PeerSlots, 1)]),
            vec![Scope::Node, Scope::Node],
            100,
            10,
        ),
        Err(BudgetError::DuplicateScope(Scope::Node))
    );
    assert_eq!(
        ledger.reserve(
            [1u8; 32],
            vec_of(&[(Dimension::PeerSlots, 1)]),
            vec![tenant.clone()],
            100,
            10,
        ),
        Err(BudgetError::MissingNodeScope)
    );
    assert_eq!(
        ledger.reserve(
            [1u8; 32],
            vec_of(&[(Dimension::Work, 1)]),
            vec![Scope::Node],
            100,
            10,
        ),
        Err(BudgetError::NoLimit(Scope::Node, Dimension::Work))
    );
    assert_eq!(
        ledger.reserve(
            [1u8; 32],
            vec_of(&[(Dimension::PeerSlots, 7)]),
            vec![Scope::Node, tenant.clone()],
            100,
            10,
        ),
        Err(BudgetError::OverCap(tenant.clone(), Dimension::PeerSlots))
    );
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
    assert_eq!(ledger.reservation_count(), 0);

    // Valid reservation and exact idempotent retry.
    let v = vec_of(&[(Dimension::PeerSlots, 4), (Dimension::Bytes, 400)]);
    let scopes = vec![Scope::Node, tenant.clone()];
    assert_eq!(
        ledger.reserve([2u8; 32], v.clone(), scopes.clone(), 100, 10)?,
        v
    );
    assert_eq!(
        ledger.reserve([2u8; 32], v.clone(), scopes.clone(), 100, 15)?,
        v
    );
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 4);
    assert_eq!(ledger.available(&tenant, Dimension::PeerSlots), Some(2));

    // Same id with different vector is a binding conflict.
    assert_eq!(
        ledger.reserve(
            [2u8; 32],
            vec_of(&[(Dimension::PeerSlots, 5), (Dimension::Bytes, 400)]),
            scopes,
            100,
            15,
        ),
        Err(BudgetError::BindingConflict)
    );

    Ok(())
}

#[test]
fn scoped_ledger_record_use_close_refund_and_tombstone_prune() -> Result<(), BudgetError> {
    let mut limits = BTreeMap::new();
    limits.insert((Scope::Node, Dimension::PeerSlots), 8);
    limits.insert((Scope::Node, Dimension::Bytes), 500);

    let mut ledger = ScopedLedger::new(limits, 25);
    let id = [9u8; 32];
    ledger.reserve(
        id,
        vec_of(&[(Dimension::PeerSlots, 5), (Dimension::Bytes, 300)]),
        vec![Scope::Node],
        100,
        10,
    )?;
    assert!(ledger.is_open(&id));

    // Outside-reservation and over-reservation writes are refused.
    assert_eq!(
        ledger.record_use(&id, &vec_of(&[(Dimension::Work, 1)]), 20),
        Err(BudgetError::OutsideReservation(Dimension::Work))
    );
    assert_eq!(
        ledger.record_use(&id, &vec_of(&[(Dimension::PeerSlots, 6)]), 20),
        Err(BudgetError::OverReservation(Dimension::PeerSlots))
    );

    // Partial use moves held -> spent; close refunds unused held only.
    ledger.record_use(
        &id,
        &vec_of(&[(Dimension::PeerSlots, 2), (Dimension::Bytes, 120)]),
        20,
    )?;
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 3);
    assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 2);

    let refund = ledger.close(&id)?;
    assert_eq!(
        refund,
        vec_of(&[(Dimension::PeerSlots, 3), (Dimension::Bytes, 180)])
    );
    assert_eq!(ledger.close(&id)?, Vector::new());
    assert!(!ledger.is_open(&id));
    assert_eq!(ledger.held(&Scope::Node, Dimension::PeerSlots), 0);
    assert_eq!(ledger.spent(&Scope::Node, Dimension::PeerSlots), 2);
    assert_eq!(
        ledger.available(&Scope::Node, Dimension::PeerSlots),
        Some(6)
    );
    assert_eq!(ledger.tombstone_count(), 1);

    // Tombstone blocks reopening until expiry + grace (100 + 25 = 125).
    assert_eq!(
        ledger.reserve(
            id,
            vec_of(&[(Dimension::PeerSlots, 5), (Dimension::Bytes, 300)]),
            vec![Scope::Node],
            100,
            50,
        ),
        Err(BudgetError::Closed)
    );
    assert_eq!(ledger.prune(124), 0);
    assert_eq!(ledger.prune(125), 1);
    assert_eq!(ledger.reservation_count(), 0);

    Ok(())
}

#[test]
fn child_allocator_enforces_hop_decrement_peer_slot_cost_and_local_use() -> Result<(), AllocError> {
    let grant = Grant {
        request_id: RequestId([7u8; 32]),
        vector: vec_of(&[
            (Dimension::Hops, 2),
            (Dimension::PeerSlots, 5),
            (Dimension::Bytes, 1_000),
        ]),
        deadline: 200,
    };
    let mut alloc = ChildAllocator::new(grant.clone());
    assert_eq!(alloc.grant(), &grant);
    assert_eq!(alloc.remaining_hops(), 2);
    assert!(alloc.can_forward(100));
    assert!(!alloc.can_forward(200));

    // Hops must strictly decrease (2 -> at most 1).
    assert_eq!(
        alloc.allocate(
            "peer-a",
            vec_of(&[(Dimension::Hops, 2), (Dimension::PeerSlots, 1)]),
            100
        ),
        Err(AllocError::TooDeep)
    );

    // Allocating (Hops: 1, PeerSlots: 2, Bytes: 400) costs 2 + 1 = 3 PeerSlots.
    let child_vec = vec_of(&[
        (Dimension::Hops, 1),
        (Dimension::PeerSlots, 2),
        (Dimension::Bytes, 400),
    ]);
    let child_grant = alloc.allocate("peer-a", child_vec.clone(), 100)?;
    assert_eq!(child_grant.request_id, RequestId([7u8; 32]));
    assert_eq!(child_grant.deadline, 200);
    assert_eq!(child_grant.vector, child_vec);

    // Idempotent retry succeeds; differing allocation for same child conflicts.
    assert_eq!(alloc.allocate("peer-a", child_vec, 105)?, child_grant);
    assert_eq!(
        alloc.allocate(
            "peer-a",
            vec_of(&[(Dimension::Hops, 1), (Dimension::PeerSlots, 1)]),
            105
        ),
        Err(AllocError::ChildConflict)
    );
    assert_eq!(
        alloc.remaining(),
        vec_of(&[(Dimension::PeerSlots, 2), (Dimension::Bytes, 600)])
    );

    // Local consume cannot touch Hops and cannot exceed remaining Bytes.
    assert_eq!(
        alloc.consume(&vec_of(&[(Dimension::Hops, 1)]), 110),
        Err(AllocError::OutsideGrant(Dimension::Hops))
    );
    alloc.consume(&vec_of(&[(Dimension::Bytes, 250)]), 110)?;
    assert_eq!(
        alloc.remaining(),
        vec_of(&[(Dimension::PeerSlots, 2), (Dimension::Bytes, 350)])
    );
    assert_eq!(alloc.children().len(), 1);

    Ok(())
}
