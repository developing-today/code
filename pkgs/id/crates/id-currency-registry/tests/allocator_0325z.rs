//! Integration contract tests for `id_currency_registry::allocator` (#2317).
//!
//! Exercises the monotonic, never-recycled, range-split `TigerBeetle` ledger-u32
//! allocator: range boundaries, shared `System`/`Tenancy` monotonicity,
//! out-of-band reservation capacity contraction, exhaustion, and out-of-range
//! or duplicate reservation refusals.

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END, StoreError,
};

#[test]
fn ledger_kind_range_boundaries_exclude_zero_and_split_system_from_currency() {
    assert_eq!(LedgerKind::Currency.as_str(), "currency");
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Tenancy.as_str(), "tenancy");

    assert_eq!(
        LedgerKind::Currency.range(),
        (CURRENCY_RANGE_START, LEDGER_ID_MAX)
    );
    assert_eq!(LedgerKind::System.range(), (1, SYSTEM_RANGE_END));
    assert_eq!(LedgerKind::Tenancy.range(), (1, SYSTEM_RANGE_END));

    assert!(!LedgerKind::Currency.contains(0));
    assert!(!LedgerKind::System.contains(0));
    assert!(!LedgerKind::Tenancy.contains(0));

    assert!(LedgerKind::System.contains(1));
    assert!(LedgerKind::System.contains(SYSTEM_RANGE_END));
    assert!(!LedgerKind::System.contains(CURRENCY_RANGE_START));

    assert!(!LedgerKind::Currency.contains(SYSTEM_RANGE_END));
    assert!(LedgerKind::Currency.contains(CURRENCY_RANGE_START));
    assert!(LedgerKind::Currency.contains(LEDGER_ID_MAX));
}

#[test]
fn shared_system_and_tenancy_range_is_monotonic_and_isolated_from_currency() {
    let mut alloc = Allocator::new(InMemoryStore::new());

    let initial_sys_cap = alloc.remaining_capacity(LedgerKind::System);
    let initial_cur_cap = alloc.remaining_capacity(LedgerKind::Currency);
    assert_eq!(initial_sys_cap, u64::from(SYSTEM_RANGE_END));
    assert_eq!(
        initial_cur_cap,
        u64::from(LEDGER_ID_MAX) - u64::from(CURRENCY_RANGE_START) + 1
    );

    assert_eq!(alloc.next_candidate(LedgerKind::System), Some(1));
    assert_eq!(alloc.next_candidate(LedgerKind::Tenancy), Some(1));
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );

    assert_eq!(alloc.allocate(LedgerKind::System, "sys:fees"), Ok(1));
    assert_eq!(alloc.next_candidate(LedgerKind::Tenancy), Some(2));
    assert_eq!(alloc.allocate(LedgerKind::Tenancy, "tenant:alpha"), Ok(2));
    assert_eq!(alloc.next_candidate(LedgerKind::System), Some(3));
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::System),
        initial_sys_cap - 2
    );
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Tenancy),
        initial_sys_cap - 2
    );

    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        initial_cur_cap
    );
    assert_eq!(
        alloc.allocate(LedgerKind::Currency, "cur:gold"),
        Ok(CURRENCY_RANGE_START)
    );
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START + 1)
    );
}

#[test]
fn reserve_specific_contracts_remaining_capacity_and_never_recycles() {
    let mut alloc = Allocator::new(InMemoryStore::new());

    let reserved_id = CURRENCY_RANGE_START + 500;
    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, reserved_id, "cur:reserved"),
        Ok(())
    );
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(reserved_id + 1)
    );
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        u64::from(LEDGER_ID_MAX - reserved_id)
    );

    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, reserved_id, "cur:dup"),
        Err(AllocError::Store(StoreError::AlreadyAllocated(reserved_id)))
    );

    assert_eq!(
        alloc.allocate(LedgerKind::Currency, "cur:next"),
        Ok(reserved_id + 1)
    );
}

#[test]
fn out_of_range_reservations_and_range_exhaustion_fail_closed() {
    let mut alloc = Allocator::new(InMemoryStore::new());

    assert_eq!(
        alloc.reserve_specific(LedgerKind::System, 0, "bad:zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: 0,
        })
    );
    assert_eq!(
        alloc.reserve_specific(
            LedgerKind::System,
            CURRENCY_RANGE_START,
            "bad:currency-in-sys"
        ),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );
    assert_eq!(
        alloc.reserve_specific(
            LedgerKind::Currency,
            SYSTEM_RANGE_END,
            "bad:sys-in-currency"
        ),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );

    assert_eq!(
        alloc.reserve_specific(LedgerKind::Tenancy, SYSTEM_RANGE_END, "tenant:last"),
        Ok(())
    );
    assert_eq!(alloc.next_candidate(LedgerKind::System), None);
    assert_eq!(alloc.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        alloc.allocate(LedgerKind::System, "sys:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    assert_eq!(
        alloc.reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "cur:max"),
        Ok(())
    );
    assert_eq!(alloc.next_candidate(LedgerKind::Currency), None);
    assert_eq!(alloc.remaining_capacity(LedgerKind::Currency), 0);
    assert_eq!(
        alloc.allocate(LedgerKind::Currency, "cur:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::Currency,
        })
    );
}
