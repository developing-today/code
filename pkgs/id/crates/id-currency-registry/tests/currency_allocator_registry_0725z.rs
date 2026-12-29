//! Ledger range partition and monotonic allocator regression tests for
//! `id_currency_registry`.
//!
//! Covers `LedgerKind` range boundaries, monotonic allocation, explicit
//! reservation, out-of-range rejection, and remaining-capacity accounting.

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END, Store,
};

#[test]
fn ledger_kind_ranges_are_contiguous_and_disjoint() {
    let (sys_lo, sys_hi) = LedgerKind::System.range();
    let (cur_lo, cur_hi) = LedgerKind::Currency.range();
    assert_eq!(sys_hi, SYSTEM_RANGE_END);
    assert_eq!(cur_lo, CURRENCY_RANGE_START);
    assert_eq!(cur_hi, LEDGER_ID_MAX);
    assert_eq!(sys_hi.saturating_add(1), cur_lo);

    assert!(LedgerKind::System.contains(sys_lo));
    assert!(LedgerKind::System.contains(sys_hi));
    assert!(!LedgerKind::System.contains(cur_lo));

    assert!(LedgerKind::Currency.contains(cur_lo));
    assert!(LedgerKind::Currency.contains(cur_hi));
    assert!(!LedgerKind::Currency.contains(sys_hi));

    assert!(!LedgerKind::System.as_str().is_empty());
    assert!(!LedgerKind::Currency.as_str().is_empty());
    assert!(!LedgerKind::Tenancy.as_str().is_empty());
}

#[test]
fn allocator_issues_monotonic_ids_and_tracks_remaining_capacity() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());
    let initial_remaining = allocator.remaining_capacity(LedgerKind::Currency);
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );

    let first = allocator.allocate(LedgerKind::Currency, "issuer:alpha")?;
    let second = allocator.allocate(LedgerKind::Currency, "issuer:beta")?;
    assert_eq!(first, CURRENCY_RANGE_START);
    assert_eq!(second, CURRENCY_RANGE_START + 1);
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START + 2)
    );
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Currency),
        initial_remaining.saturating_sub(2)
    );
    assert_eq!(allocator.store().allocation_count(), 2);

    let stored = allocator.store().allocation(first);
    assert!(stored.is_some());
    if let Some(alloc) = stored {
        assert_eq!(alloc.kind, LedgerKind::Currency);
        assert_eq!(alloc.owner_ref, "issuer:alpha");
    }
    Ok(())
}

#[test]
fn reserve_specific_enforces_range_bounds_and_duplicate_rejection() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    let out_of_range = allocator.reserve_specific(
        LedgerKind::Currency,
        SYSTEM_RANGE_END,
        "issuer:wrong-range",
    );
    assert!(matches!(
        out_of_range,
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id,
        }) if ledger_id == SYSTEM_RANGE_END
    ));

    let target = CURRENCY_RANGE_START + 42;
    allocator.reserve_specific(LedgerKind::Currency, target, "issuer:reserved")?;
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(target + 1)
    );

    let dup = allocator.reserve_specific(LedgerKind::Currency, target, "issuer:dup");
    assert!(matches!(dup, Err(AllocError::Store(_))));

    let store = allocator.into_store();
    assert_eq!(store.highest_in_range(LedgerKind::Currency), Some(target));
    Ok(())
}
