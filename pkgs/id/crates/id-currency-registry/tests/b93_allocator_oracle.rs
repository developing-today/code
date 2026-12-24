#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LedgerKind, SYSTEM_RANGE_END, Store,
};

#[test]
fn allocator_hands_out_monotonic_ids_within_each_kind_range() {
    let mut alloc = Allocator::new(InMemoryStore::new());

    let c1 = alloc.allocate(LedgerKind::Currency, "cur-a").unwrap();
    let c2 = alloc.allocate(LedgerKind::Currency, "cur-b").unwrap();
    assert_eq!(c1, CURRENCY_RANGE_START);
    assert_eq!(c2, CURRENCY_RANGE_START + 1);

    let s1 = alloc.allocate(LedgerKind::System, "sys-a").unwrap();
    assert!(s1 >= 1 && s1 <= SYSTEM_RANGE_END);
    assert_ne!(s1, 0);
}

#[test]
fn reserve_specific_enforces_range_and_never_recycles() {
    let mut alloc = Allocator::new(InMemoryStore::new());

    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, 0, "zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 0,
        })
    );
    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "wrong-range"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );

    let target = CURRENCY_RANGE_START + 10;
    alloc
        .reserve_specific(LedgerKind::Currency, target, "reserved")
        .unwrap();
    assert!(
        alloc
            .reserve_specific(LedgerKind::Currency, target, "dup")
            .is_err()
    );

    // Subsequent sequential allocation advances strictly past the reserved high-water mark.
    let next = alloc
        .allocate(LedgerKind::Currency, "after-reserve")
        .unwrap();
    assert_eq!(next, target + 1);
}

#[test]
fn allocator_store_accessors_preserve_allocated_state() {
    let mut alloc = Allocator::new(InMemoryStore::new());
    let id = alloc.allocate(LedgerKind::Currency, "cur-1").unwrap();
    assert_eq!(alloc.store().allocation(id).unwrap().owner_ref, "cur-1");
    let store = alloc.into_store();
    assert!(store.allocation(id).is_some());
}
