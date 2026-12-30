//! Contract tests for `id-currency-registry` `LedgerKind` range split,
//! monotonic non-recycling `Allocator`, and embedded SQL migrations.

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    MIGRATION_0001_DOWN, MIGRATION_0001_UP, MIGRATION_0002_DOWN, MIGRATION_0002_UP,
    SYSTEM_RANGE_END, StoreError,
};

#[test]
fn ledger_kind_ranges_are_disjoint_non_zero_and_cover_u32_space() {
    assert_eq!(LedgerKind::Currency.as_str(), "currency");
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");

    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );
    assert_eq!(SYSTEM_RANGE_END + 1, CURRENCY_RANGE_START);

    // Ledger 0 is invalid across every kind.
    assert!(!LedgerKind::System.contains(0));
    assert!(!LedgerKind::Tenancy.contains(0));
    assert!(!LedgerKind::Currency.contains(0));

    // Boundary containment checks.
    assert!(LedgerKind::System.contains(1));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::System.contains(CURRENCY_RANGE_START));

    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(LEDGER_ID_MAX));
}

#[test]
fn allocator_is_monotonic_never_recycles_and_respects_out_of_band_reservations() {
    let mut allocator = Allocator::new(InMemoryStore::new());

    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(allocator.next_candidate(LedgerKind::System), Some(1));

    let first = allocator.allocate(LedgerKind::Currency, "usd");
    assert_eq!(first, Ok(CURRENCY_RANGE_START));

    let jump = CURRENCY_RANGE_START + 50;
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, jump, "eur"),
        Ok(())
    );
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(jump + 1)
    );
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Currency),
        u64::from(LEDGER_ID_MAX - jump)
    );

    // Re-reserving an already spent ledger fails with AlreadyAllocated.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, jump, "dup"),
        Err(AllocError::Store(StoreError::AlreadyAllocated(jump)))
    );

    // Next sequential allocation strictly exceeds the out-of-band reservation.
    let second = allocator.allocate(LedgerKind::Currency, "jpy");
    assert_eq!(second, Ok(jump + 1));

    // Out-of-range reservation fails cleanly.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, 0, "zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 0,
        })
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "wrong"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );
}

#[test]
fn allocator_exhaustion_and_embedded_migrations_are_intact() {
    let mut allocator = Allocator::new(InMemoryStore::new());
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "sys-max"),
        Ok(())
    );
    assert_eq!(allocator.next_candidate(LedgerKind::System), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::System, "sys-over"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    assert!(!MIGRATION_0001_UP.trim().is_empty());
    assert!(!MIGRATION_0001_DOWN.trim().is_empty());
    assert!(!MIGRATION_0002_UP.trim().is_empty());
    assert!(!MIGRATION_0002_DOWN.trim().is_empty());
}
