//! Integration tests for id-currency-registry ledger range split and monotonic allocator (Refs #2317).

use std::error::Error;

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    MIGRATION_0001_DOWN, MIGRATION_0001_UP, MIGRATION_0002_DOWN, MIGRATION_0002_UP,
    SYSTEM_RANGE_END,
};

#[test]
fn ledger_kind_ranges_are_disjoint_nonzero_and_contiguous() {
    assert_eq!(SYSTEM_RANGE_END + 1, CURRENCY_RANGE_START);
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");
    assert_eq!(LedgerKind::Currency.as_str(), "currency");

    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );

    assert!(!MIGRATION_0001_UP.is_empty());
    assert!(!MIGRATION_0001_DOWN.is_empty());
    assert!(!MIGRATION_0002_UP.is_empty());
    assert!(!MIGRATION_0002_DOWN.is_empty());
}

#[test]
fn allocator_monotonic_allocation_and_out_of_band_reservation() -> Result<(), Box<dyn Error>> {
    let mut alloc = Allocator::new(InMemoryStore::default());

    let initial_currency_cap = alloc.remaining_capacity(LedgerKind::Currency);
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(alloc.next_candidate(LedgerKind::System), Some(1));

    let c1 = alloc.allocate(LedgerKind::Currency, "currency:alpha")?;
    let c2 = alloc.allocate(LedgerKind::Currency, "currency:beta")?;
    assert_eq!(c1, CURRENCY_RANGE_START);
    assert_eq!(c2, CURRENCY_RANGE_START + 1);
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        initial_currency_cap - 2
    );

    let s1 = alloc.allocate(LedgerKind::System, "system:core")?;
    assert_eq!(s1, 1);

    let zero_err = alloc.reserve_specific(LedgerKind::System, 0, "invalid:zero");
    assert_eq!(
        zero_err,
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: 0,
        })
    );

    let cross_err = alloc.reserve_specific(
        LedgerKind::Currency,
        SYSTEM_RANGE_END,
        "invalid:cross_range",
    );
    assert_eq!(
        cross_err,
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );

    let jump_id = CURRENCY_RANGE_START + 10;
    alloc.reserve_specific(LedgerKind::Currency, jump_id, "currency:reserved")?;
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(jump_id + 1)
    );
    let c3 = alloc.allocate(LedgerKind::Currency, "currency:gamma")?;
    assert_eq!(c3, jump_id + 1);
    Ok(())
}
