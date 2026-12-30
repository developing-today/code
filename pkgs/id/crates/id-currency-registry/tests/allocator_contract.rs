#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_currency_registry::allocator::{AllocError, Allocator};
use id_currency_registry::store::InMemoryStore;
use id_currency_registry::{CURRENCY_RANGE_START, LedgerKind, SYSTEM_RANGE_END};

#[test]
fn allocator_assigns_monotonic_ids_within_ledger_kind_ranges() {
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));

    let mut alloc = Allocator::new(InMemoryStore::new());
    let first = alloc.allocate(LedgerKind::Currency, "cur-a").unwrap();
    let second = alloc.allocate(LedgerKind::Currency, "cur-b").unwrap();
    assert_eq!(first, CURRENCY_RANGE_START);
    assert_eq!(second, CURRENCY_RANGE_START + 1);
}

#[test]
fn allocator_reserve_specific_rejects_out_of_range_and_duplicates() {
    let mut alloc = Allocator::new(InMemoryStore::new());
    let err = alloc
        .reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "bad")
        .unwrap_err();
    assert!(matches!(err, AllocError::OutOfRange { .. }));

    let target = CURRENCY_RANGE_START + 10;
    alloc
        .reserve_specific(LedgerKind::Currency, target, "ok")
        .unwrap();
    let dup = alloc
        .reserve_specific(LedgerKind::Currency, target, "dup")
        .unwrap_err();
    assert!(matches!(dup, AllocError::Store(_)));
}
