#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_currency_registry::store::{Allocation, InMemoryStore, Store, StoreError};
use id_currency_registry::{CURRENCY_RANGE_START, LedgerKind};

#[test]
fn in_memory_store_tracks_allocations_and_produces_snapshot() {
    let mut store = InMemoryStore::new();
    assert_eq!(store.highest_in_range(LedgerKind::Currency), None);

    let alloc = Allocation {
        ledger_id: CURRENCY_RANGE_START,
        kind: LedgerKind::Currency,
        owner_ref: "cur-1".to_owned(),
    };
    store.insert_allocation(alloc.clone()).unwrap();
    assert_eq!(
        store.highest_in_range(LedgerKind::Currency),
        Some(CURRENCY_RANGE_START)
    );
    assert_eq!(
        store.allocation(CURRENCY_RANGE_START).unwrap().owner_ref,
        "cur-1"
    );
    assert!(!store.symbol_taken("issuer-1", "GLD"));

    let dup = store.insert_allocation(alloc).unwrap_err();
    assert!(matches!(dup, StoreError::AlreadyAllocated(id) if id == CURRENCY_RANGE_START));

    let snap = store.currency_registry_snapshot().unwrap();
    assert_eq!(snap.allocations.len(), 1);
    assert!(snap.currencies.is_empty());
}
