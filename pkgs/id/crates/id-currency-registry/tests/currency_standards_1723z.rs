//! Monotonic, never-recycled ledger-u32 allocator separation between System
//! and Currency ranges for `id-currency-registry` (Refs #2062, Refs #2317).

use std::error::Error;

use id_currency_registry::{
    AllocError, Allocator, CURRENCY_RANGE_START, InMemoryStore, LedgerKind, SYSTEM_RANGE_END,
};

#[test]
fn system_and_currency_ranges_allocate_independently_without_overlap() -> Result<(), Box<dyn Error>>
{
    let mut alloc = Allocator::new(InMemoryStore::new());

    let s1 = alloc.allocate(LedgerKind::System, "sys-one")?;
    let s2 = alloc.allocate(LedgerKind::System, "sys-two")?;
    assert_eq!(s2, s1 + 1);
    assert!(s1 >= 1 && s2 <= SYSTEM_RANGE_END);

    let c1 = alloc.allocate(LedgerKind::Currency, "cur-one")?;
    let c2 = alloc.allocate(LedgerKind::Currency, "cur-two")?;
    assert_eq!(c1, CURRENCY_RANGE_START);
    assert_eq!(c2, CURRENCY_RANGE_START + 1);
    assert!(c1 > SYSTEM_RANGE_END);

    // System reservation above SYSTEM_RANGE_END must be rejected as OutOfRange.
    assert_eq!(
        alloc.reserve_specific(LedgerKind::System, CURRENCY_RANGE_START, "wrong-kind"),
        Err(AllocError::OutOfRange {
            kind: LedgerKind::System,
            ledger_id: CURRENCY_RANGE_START,
        })
    );

    // Reserving a higher Currency ID advances the high-water mark permanently.
    let high = CURRENCY_RANGE_START + 25;
    alloc.reserve_specific(LedgerKind::Currency, high, "reserved-high")?;
    let c3 = alloc.allocate(LedgerKind::Currency, "cur-three")?;
    assert_eq!(c3, high + 1);
    Ok(())
}
