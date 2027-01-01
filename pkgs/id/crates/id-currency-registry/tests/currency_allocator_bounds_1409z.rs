//! Integration tests for `id-currency-registry` monotonic, non-zero,
//! never-recycled ledger-u32 allocator bounds (`Refs #2062`, `Refs #2317`,
//! `Refs #2318`).

use std::error::Error;

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LEDGER_ID_MAX, LedgerKind,
    SYSTEM_RANGE_END,
};

#[test]
fn allocator_enforces_range_split_monotonic_jumps_and_never_recycles() -> Result<(), Box<dyn Error>>
{
    assert_eq!(SYSTEM_RANGE_END, 0x000F_FFFF);
    assert_eq!(CURRENCY_RANGE_START, 0x0010_0000);
    assert_eq!(LEDGER_ID_MAX, u32::MAX);

    let mut alloc = Allocator::new(InMemoryStore::new());
    assert_eq!(alloc.next_candidate(LedgerKind::System), Some(1));
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );

    // Ledger 0 is invalid in both ranges.
    assert_eq!(
        alloc.reserve_specific(LedgerKind::System, 0, "bad-zero"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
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

    // First monotonic currency allocation starts at CURRENCY_RANGE_START.
    let first = alloc.allocate(LedgerKind::Currency, "curr-a")?;
    assert_eq!(first, CURRENCY_RANGE_START);

    // Out-of-band high reservation advances next_candidate past it and drops remaining capacity.
    let reserved = CURRENCY_RANGE_START + 500;
    alloc.reserve_specific(LedgerKind::Currency, reserved, "curr-reserved")?;
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(reserved + 1)
    );
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        u64::from(LEDGER_ID_MAX - reserved)
    );

    // Re-reserving an already allocated id fails rather than recycling it.
    assert!(matches!(
        alloc.reserve_specific(LedgerKind::Currency, reserved, "dup"),
        Err(AllocError::Store(_))
    ));

    let next = alloc.allocate(LedgerKind::Currency, "curr-b")?;
    assert_eq!(next, reserved + 1);
    Ok(())
}

#[test]
fn allocator_reports_exhaustion_at_range_ceiling() -> Result<(), Box<dyn Error>> {
    let mut alloc = Allocator::new(InMemoryStore::new());
    alloc.reserve_specific(LedgerKind::System, SYSTEM_RANGE_END, "sys-last")?;
    assert_eq!(alloc.next_candidate(LedgerKind::System), None);
    assert_eq!(alloc.remaining_capacity(LedgerKind::System), 0);
    assert_eq!(
        alloc.allocate(LedgerKind::System, "sys-overflow"),
        Err(AllocError::Exhausted {
            kind: LedgerKind::System,
        })
    );

    // Exhausting System leaves Currency range completely unaffected.
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    Ok(())
}
