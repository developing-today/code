//! Integration tests for `id_currency_registry::allocator` range bounds,
//! monotonic allocation, explicit reservation, and exhaustion behaviour.
//!
//! Refs #2062, Refs #2317.

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END, StoreError,
};

#[test]
fn ledger_kind_ranges_are_contiguous_and_disjoint_between_system_and_currency() {
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");
    assert_eq!(LedgerKind::Currency.as_str(), "currency");

    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );
    assert_eq!(SYSTEM_RANGE_END + 1, CURRENCY_RANGE_START);

    // Zero is never valid for any ledger kind.
    assert!(!LedgerKind::System.contains(0));
    assert!(!LedgerKind::Tenancy.contains(0));
    assert!(!LedgerKind::Currency.contains(0));

    // Boundary containment checks.
    assert!(LedgerKind::System.contains(1));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::System.contains(CURRENCY_RANGE_START));

    assert!(LedgerKind::Tenancy.contains(1));
    assert!(LedgerKind::Tenancy.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::Tenancy.contains(CURRENCY_RANGE_START));

    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(LEDGER_ID_MAX));
}

#[test]
fn allocate_is_monotonic_and_decrements_remaining_capacity() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    let initial_currency_cap = allocator.remaining_capacity(LedgerKind::Currency);
    let initial_system_cap = allocator.remaining_capacity(LedgerKind::System);

    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(allocator.next_candidate(LedgerKind::System), Some(1));

    let first_currency = allocator.allocate(LedgerKind::Currency, "currency:alpha")?;
    let second_currency = allocator.allocate(LedgerKind::Currency, "currency:beta")?;
    assert_eq!(first_currency, CURRENCY_RANGE_START);
    assert_eq!(second_currency, CURRENCY_RANGE_START + 1);
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Currency),
        initial_currency_cap - 2
    );

    // System range remains unaffected by currency allocations.
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::System),
        initial_system_cap
    );
    let first_system = allocator.allocate(LedgerKind::System, "system:core")?;
    assert_eq!(first_system, 1);
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::System),
        initial_system_cap - 1
    );

    // Tenancy shares the system/tenancy range (1..=SYSTEM_RANGE_END) and advances monotonically.
    let first_tenancy = allocator.allocate(LedgerKind::Tenancy, "tenant:acme")?;
    assert_eq!(first_tenancy, 2);
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Tenancy),
        initial_system_cap - 2
    );

    Ok(())
}

#[test]
fn reserve_specific_enforces_range_and_rejects_duplicates() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    // Zero is out of range for every kind.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, 0, "system:zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: 0,
        })
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, 0, "currency:zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 0,
        })
    );

    // Cross-range reservation must fail with OutOfRange.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "system:bad"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "currency:bad"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );

    // Valid reservation succeeds once and rejects a duplicate reservation.
    let target = CURRENCY_RANGE_START + 42;
    allocator.reserve_specific(LedgerKind::Currency, target, "currency:reserved")?;
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, target, "currency:duplicate"),
        Err(AllocError::Store(StoreError::AlreadyAllocated(target)))
    );

    // Next candidate jumps past the highest allocated id in the range.
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(target + 1)
    );

    Ok(())
}

#[test]
fn exhaustion_at_range_ceiling_returns_exhausted_error() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    // Reserving the ceiling id exhausts the monotonic currency cursor.
    allocator.reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "currency:ceiling")?;
    assert_eq!(allocator.next_candidate(LedgerKind::Currency), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::Currency), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::Currency, "currency:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::Currency,
        })
    );

    // Reserving SYSTEM_RANGE_END exhausts both System and Tenancy monotonic cursors.
    allocator.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "system:ceiling")?;
    assert_eq!(allocator.next_candidate(LedgerKind::System), None);
    assert_eq!(allocator.next_candidate(LedgerKind::Tenancy), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::Tenancy, "tenant:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::Tenancy,
        })
    );

    // Accessor helpers preserve underlying store cleanly.
    let _store_ref = allocator.store();
    let _store_mut = allocator.store_mut();
    let _owned_store = allocator.into_store();

    Ok(())
}
