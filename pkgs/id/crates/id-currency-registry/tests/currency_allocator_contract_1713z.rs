//! Additive `LedgerKind` range-split and monotonic never-recycled `Allocator`
//! contract tests for `id-currency-registry` (`Refs #2317`).

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END, StoreError,
};

#[test]
fn ledger_kind_range_split_constants_and_membership() {
    assert_eq!(SYSTEM_RANGE_END, 0x000F_FFFF);
    assert_eq!(CURRENCY_RANGE_START, 0x0010_0000);
    assert_eq!(LEDGER_ID_MAX, u32::MAX);

    assert_eq!(LedgerKind::Currency.as_str(), "currency");
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");

    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );

    // Ledger 0 is invalid in TigerBeetle and excluded from every range.
    assert!(!LedgerKind::System.contains(0));
    assert!(!LedgerKind::Tenancy.contains(0));
    assert!(!LedgerKind::Currency.contains(0));

    assert!(LedgerKind::System.contains(1));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::System.contains(CURRENCY_RANGE_START));
    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(LEDGER_ID_MAX));
}

#[test]
fn shared_system_and_tenancy_range_stays_strictly_monotonic() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    let sys_1 = allocator.allocate(LedgerKind::System, "sys-bootstrap")?;
    assert_eq!(sys_1, 1);

    let tenant_2 = allocator.allocate(LedgerKind::Tenancy, "tenant-alpha")?;
    assert_eq!(tenant_2, 2);

    allocator.reserve_specific(LedgerKind::Tenancy, 10, "tenant-reserved")?;
    assert_eq!(allocator.next_candidate(LedgerKind::System), Some(11));
    assert_eq!(allocator.next_candidate(LedgerKind::Tenancy), Some(11));

    let sys_11 = allocator.allocate(LedgerKind::System, "sys-audit")?;
    assert_eq!(sys_11, 11);

    assert_eq!(
        allocator.remaining_capacity(LedgerKind::System),
        u64::from(SYSTEM_RANGE_END - 11)
    );
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Tenancy),
        u64::from(SYSTEM_RANGE_END - 11)
    );

    // Currency range remains completely independent.
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    Ok(())
}

#[test]
fn out_of_band_reservation_shrinks_capacity_and_prevents_reuse() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());

    let first = allocator.allocate(LedgerKind::Currency, "cur-usd")?;
    assert_eq!(first, CURRENCY_RANGE_START);

    let reserved = CURRENCY_RANGE_START + 500;
    allocator.reserve_specific(LedgerKind::Currency, reserved, "cur-reserved")?;
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Currency),
        u64::from(LEDGER_ID_MAX - reserved)
    );

    let next = allocator.allocate(LedgerKind::Currency, "cur-eur")?;
    assert_eq!(next, reserved + 1);

    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, first, "cur-dup-first"),
        Err(AllocError::Store(StoreError::AlreadyAllocated(first)))
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, reserved, "cur-dup-reserved"),
        Err(AllocError::Store(StoreError::AlreadyAllocated(reserved)))
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, 0, "cur-zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 0,
        })
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "cur-low"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );
    Ok(())
}

#[test]
fn boundary_exhaustion_error_display_and_into_store_round_trip() -> Result<(), AllocError> {
    let mut allocator = Allocator::new(InMemoryStore::new());
    allocator.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "sys-last")?;
    assert_eq!(allocator.next_candidate(LedgerKind::System), None);
    assert_eq!(allocator.next_candidate(LedgerKind::Tenancy), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::System, "sys-overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    allocator.reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "cur-last")?;
    assert_eq!(allocator.next_candidate(LedgerKind::Currency), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::Currency), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::Currency, "cur-overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::Currency,
        })
    );

    assert_eq!(
        AllocError::Exhausted {
            kind: LedgerKind::Tenancy,
        }
        .to_string(),
        "ledger range for kind tenancy is exhausted"
    );
    assert_eq!(
        AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: 7,
        }
        .to_string(),
        "ledger 7 is outside the currency range"
    );

    let store = allocator.into_store();
    let rewrapped = Allocator::new(store);
    assert_eq!(rewrapped.next_candidate(LedgerKind::System), None);
    assert_eq!(rewrapped.next_candidate(LedgerKind::Currency), None);
    Ok(())
}
