#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_currency_registry::store::Allocation;
use id_currency_registry::{
    CURRENCY_RANGE_START, CurrencyRecord, CurrencyStatus, InMemoryStore, IssuerGrant, IssuerRole,
    LedgerKind, Store, StoreError, SupplyPolicy,
};

#[test]
fn store_enforces_unique_allocations_and_tracks_highest_in_range() {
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
    assert!(matches!(
        store.insert_allocation(alloc),
        Err(StoreError::AlreadyAllocated(_))
    ));
}

#[test]
fn store_currency_and_grant_lookups_appear_in_snapshot() {
    let mut store = InMemoryStore::new();
    store
        .insert_allocation(Allocation {
            ledger_id: CURRENCY_RANGE_START,
            kind: LedgerKind::Currency,
            owner_ref: "cur-snap".to_owned(),
        })
        .unwrap();
    let rec = CurrencyRecord {
        ledger_id: CURRENCY_RANGE_START,
        currency_id: "cur-snap".to_owned(),
        name: "Snap Coin".to_owned(),
        symbol: "SNP".to_owned(),
        scale: 4,
        issuer_id: "iss-1".to_owned(),
        supply_policy: SupplyPolicy {
            mintable: false,
            cap: Some(500),
            policy_uri: None,
        },
        status: CurrencyStatus::Active,
        graph_object_id: None,
    };
    store.insert_currency(rec).unwrap();
    store
        .insert_grant(IssuerGrant {
            ledger_id: CURRENCY_RANGE_START,
            account_id: "iss-1".to_owned(),
            role: IssuerRole::Issuer,
            granted_by: None,
        })
        .unwrap();

    assert!(store.symbol_taken("iss-1", "SNP"));
    assert_eq!(store.grants_for_ledger(CURRENCY_RANGE_START).len(), 1);
    let snap = store.currency_registry_snapshot().unwrap();
    assert_eq!(snap.allocations.len(), 1);
    assert_eq!(snap.currencies.len(), 1);
    assert_eq!(snap.grants.len(), 1);
}

#[test]
fn set_currency_status_rejects_unknown_ledger() {
    let mut store = InMemoryStore::new();
    assert!(matches!(
        store.set_currency_status(CURRENCY_RANGE_START + 99, CurrencyStatus::Frozen),
        Err(StoreError::UnknownLedger(_))
    ));
}
