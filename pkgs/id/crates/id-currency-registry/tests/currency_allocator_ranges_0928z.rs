//! Monotonic ledger-u32 range partitioning, remaining-capacity accounting,
//! and never-recycled reservation tests for `id-currency-registry`
//! (Refs #2317, Refs #2318).

use std::error::Error;

use id_currency_registry::allocator::{AllocError, Allocator};
use id_currency_registry::store::InMemoryStore;
use id_currency_registry::{CURRENCY_RANGE_START, LEDGER_ID_MAX, LedgerKind, SYSTEM_RANGE_END};

#[test]
fn ledger_kind_ranges_partition_u32_space_without_overlap() {
    assert_eq!(LedgerKind::System.as_str(), "system");
    assert_eq!(LedgerKind::Currency.as_str(), "currency");

    let (sys_start, sys_end) = LedgerKind::System.range();
    let (cur_start, cur_end) = LedgerKind::Currency.range();
    assert_eq!(sys_end, SYSTEM_RANGE_END);
    assert_eq!(cur_start, CURRENCY_RANGE_START);
    assert_eq!(cur_end, LEDGER_ID_MAX);
    assert_eq!(sys_end.saturating_add(1), cur_start);

    assert!(LedgerKind::System.contains(sys_start));
    assert!(LedgerKind::System.contains(sys_end));
    assert!(!LedgerKind::System.contains(cur_start));
    assert!(LedgerKind::Currency.contains(cur_start));
    assert!(LedgerKind::Currency.contains(cur_end));
    assert!(!LedgerKind::Currency.contains(sys_end));
}

#[test]
fn allocator_next_candidate_and_capacity_advance_monotonically_across_reservations()
-> Result<(), Box<dyn Error>> {
    let mut alloc = Allocator::new(InMemoryStore::new());

    let initial_cap = alloc.remaining_capacity(LedgerKind::Currency);
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );

    let first = alloc.allocate(LedgerKind::Currency, "tenant-cur-1")?;
    assert_eq!(first, CURRENCY_RANGE_START);
    assert_eq!(
        alloc.next_candidate(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START + 1)
    );
    assert_eq!(
        alloc.remaining_capacity(LedgerKind::Currency),
        initial_cap - 1
    );

    // Reserving ahead advances the monotonic high-water mark so skipped IDs are never recycled.
    let jumped = CURRENCY_RANGE_START + 5;
    alloc.reserve_specific(LedgerKind::Currency, jumped, "tenant-cur-jump")?;
    let after_jump = alloc.allocate(LedgerKind::Currency, "tenant-cur-next")?;
    assert_eq!(after_jump, jumped + 1);

    // Cross-kind reservation must fail with OutOfRange.
    let cross_err = alloc.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "wrong-kind");
    assert!(matches!(cross_err, Err(AllocError::OutOfRange { .. })));

    // System allocations remain independent of currency allocations.
    let sys_id = alloc.allocate(LedgerKind::System, "sys-ledger-1")?;
    assert!(LedgerKind::System.contains(sys_id));
    Ok(())
}
