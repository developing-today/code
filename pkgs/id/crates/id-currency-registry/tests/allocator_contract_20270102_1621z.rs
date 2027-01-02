//! Contract tests for `id_currency_registry::allocator` (#2062, #2317).

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END,
};

#[test]
fn initial_candidates_and_capacities_match_ratified_range_split() {
    let allocator = Allocator::new(InMemoryStore::new());

    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(allocator.next_candidate(LedgerKind::System), Some(1));
    assert_eq!(allocator.next_candidate(LedgerKind::Tenancy), Some(1));

    assert_eq!(
        allocator.remaining_capacity(LedgerKind::System),
        u64::from(SYSTEM_RANGE_END)
    );
    assert_eq!(
        allocator.remaining_capacity(LedgerKind::Currency),
        u64::from(LEDGER_ID_MAX) - u64::from(CURRENCY_RANGE_START) + 1
    );
}

#[test]
fn monotonic_allocation_and_out_of_band_reservation_never_recycle_ids() {
    let mut allocator = Allocator::new(InMemoryStore::new());

    let first = allocator.allocate(LedgerKind::Currency, "cur:usd");
    assert_eq!(first, Ok(CURRENCY_RANGE_START));

    // Out-of-band reservation jumps the high-water mark; next allocate advances past it.
    let jump = CURRENCY_RANGE_START + 250;
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, jump, "cur:reserved"),
        Ok(())
    );
    assert_eq!(
        allocator.next_candidate(LedgerKind::Currency),
        Some(jump + 1)
    );
    assert_eq!(
        allocator.allocate(LedgerKind::Currency, "cur:eur"),
        Ok(jump + 1)
    );

    // Re-reserving an already-allocated ID fails with a Store error rather than recycling.
    let dup = allocator.reserve_specific(LedgerKind::Currency, jump, "cur:dup");
    assert!(matches!(dup, Err(AllocError::Store(_))));

    // System/Tenancy range stays independent of Currency allocations.
    assert_eq!(allocator.allocate(LedgerKind::System, "sys:core"), Ok(1));
    assert_eq!(allocator.allocate(LedgerKind::Tenancy, "ten:alpha"), Ok(2));
}

#[test]
fn out_of_range_and_zero_reservations_are_rejected_and_exhaustion_is_typed() {
    let mut allocator = Allocator::new(InMemoryStore::new());

    // Ledger 0 is invalid in TigerBeetle for every kind.
    for kind in [
        LedgerKind::Currency,
        LedgerKind::System,
        LedgerKind::Tenancy,
    ] {
        assert_eq!(
            allocator.reserve_specific(kind, 0, "bad:zero"),
            Err(AllocError::OutOfRange { kind, ledger_id: 0 })
        );
    }

    // Cross-range reservations fail closed.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, SYSTEM_RANGE_END, "bad:sys-in-cur"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::Currency,
            ledger_id: SYSTEM_RANGE_END,
        })
    );
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "bad:cur-in-sys"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );

    // Reserving the top ID of each range exhausts monotonic allocation immediately.
    assert_eq!(
        allocator.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "sys:top"),
        Ok(())
    );
    assert_eq!(allocator.next_candidate(LedgerKind::System), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        allocator.allocate(LedgerKind::System, "sys:overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    assert_eq!(
        allocator.reserve_specific(LedgerKind::Currency, LEDGER_ID_MAX, "cur:top"),
        Ok(())
    );
    assert_eq!(allocator.next_candidate(LedgerKind::Currency), None);
    assert_eq!(allocator.remaining_capacity(LedgerKind::Currency), 0);
    let exhausted = allocator.allocate(LedgerKind::Currency, "cur:overflow");
    assert_eq!(
        exhausted,
        Err(AllocError::Exhausted {
            kind: LedgerKind::Currency,
        })
    );
}
