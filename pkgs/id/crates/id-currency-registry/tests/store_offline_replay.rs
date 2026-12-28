//! Offline-replay verification tests for `id_currency_registry::store`.
//!
//! Covers never-recycle ledger allocations, currency/symbol/grant/account
//! uniqueness constraints, cross-issuer symbol isolation, and snapshot
//! isolation from non-currency allocations and factory accounts.

use id_currency_registry::registry::{
    AccountKind, AccountRecord, CurrencyRecord, CurrencyStatus, IssuerGrant, IssuerRole,
    SupplyPolicy,
};
use id_currency_registry::store::{Allocation, InMemoryStore, Store, StoreError};
use id_currency_registry::{CURRENCY_RANGE_START, LedgerKind};

fn make_currency(
    ledger_id: u32,
    currency_id: &str,
    issuer_id: &str,
    symbol: &str,
) -> CurrencyRecord {
    CurrencyRecord {
        ledger_id,
        currency_id: currency_id.to_owned(),
        name: format!("Currency {symbol}"),
        symbol: symbol.to_owned(),
        scale: 2,
        issuer_id: issuer_id.to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: None,
            policy_uri: None,
        },
        status: CurrencyStatus::Active,
        graph_object_id: None,
    }
}

#[test]
fn offline_replay_enforces_never_recycle_and_currency_ledger_constraints() -> Result<(), StoreError>
{
    let mut store = InMemoryStore::new();
    let sys_id = 7u32;
    let cur_id = CURRENCY_RANGE_START;

    store.insert_allocation(Allocation {
        ledger_id: sys_id,
        kind: LedgerKind::System,
        owner_ref: "system-fees".to_owned(),
    })?;
    assert_eq!(
        store.insert_allocation(Allocation {
            ledger_id: sys_id,
            kind: LedgerKind::System,
            owner_ref: "system-replay-dup".to_owned(),
        }),
        Err(StoreError::AlreadyAllocated(sys_id))
    );

    // Reject currency registration on non-currency or unallocated ledgers.
    assert_eq!(
        store.insert_currency(make_currency(sys_id, "cur-wrong-kind", "iss-a", "WRG")),
        Err(StoreError::LedgerNotCurrency(sys_id))
    );
    assert_eq!(
        store.insert_currency(make_currency(cur_id, "cur-unallocated", "iss-a", "UNA")),
        Err(StoreError::UnknownLedger(cur_id))
    );
    assert_eq!(
        store.set_currency_status(cur_id, CurrencyStatus::Frozen),
        Err(StoreError::UnknownLedger(cur_id))
    );

    Ok(())
}

#[test]
fn offline_replay_enforces_symbol_namespace_per_issuer_and_global_currency_id()
-> Result<(), StoreError> {
    let mut store = InMemoryStore::new();
    let l1 = CURRENCY_RANGE_START;
    let l2 = CURRENCY_RANGE_START + 1;
    let l3 = CURRENCY_RANGE_START + 2;

    for (ledger_id, owner) in [(l1, "cur-1"), (l2, "cur-2"), (l3, "cur-3")] {
        store.insert_allocation(Allocation {
            ledger_id,
            kind: LedgerKind::Currency,
            owner_ref: owner.to_owned(),
        })?;
    }

    store.insert_currency(make_currency(l1, "cur-1", "issuer-alpha", "CRED"))?;

    // Same currency_id on a different ledger must fail.
    assert_eq!(
        store.insert_currency(make_currency(l2, "cur-1", "issuer-beta", "OTHER")),
        Err(StoreError::DuplicateCurrencyId("cur-1".to_owned()))
    );
    // Second currency on the same ledger must fail.
    assert_eq!(
        store.insert_currency(make_currency(l1, "cur-dup-ledger", "issuer-beta", "OTHER")),
        Err(StoreError::DuplicateCurrencyLedger(l1))
    );
    // Same (issuer, symbol) must fail.
    assert_eq!(
        store.insert_currency(make_currency(l2, "cur-2", "issuer-alpha", "CRED")),
        Err(StoreError::DuplicateSymbol {
            issuer_id: "issuer-alpha".to_owned(),
            symbol: "CRED".to_owned(),
        })
    );
    // Same symbol under a DIFFERENT issuer is allowed.
    store.insert_currency(make_currency(l2, "cur-2", "issuer-beta", "CRED"))?;
    assert_eq!(store.currency_count(), 2);
    assert!(store.symbol_taken("issuer-alpha", "CRED"));
    assert!(store.symbol_taken("issuer-beta", "CRED"));
    assert!(!store.symbol_taken("issuer-gamma", "CRED"));

    Ok(())
}

#[test]
fn offline_replay_enforces_grant_and_account_uniqueness_and_snapshot_isolation()
-> Result<(), StoreError> {
    let mut store = InMemoryStore::new();
    let sys_id = 3u32;
    let cur_id = CURRENCY_RANGE_START + 10;

    store.insert_allocation(Allocation {
        ledger_id: sys_id,
        kind: LedgerKind::System,
        owner_ref: "sys-reserve".to_owned(),
    })?;
    store.insert_allocation(Allocation {
        ledger_id: cur_id,
        kind: LedgerKind::Currency,
        owner_ref: "cur-10".to_owned(),
    })?;
    store.insert_currency(make_currency(cur_id, "cur-10", "issuer-10", "TOK"))?;

    let grant = IssuerGrant {
        ledger_id: cur_id,
        account_id: "minter-1".to_owned(),
        role: IssuerRole::Issuer,
        granted_by: Some("admin".to_owned()),
    };
    store.insert_grant(grant.clone())?;
    assert_eq!(
        store.insert_grant(grant.clone()),
        Err(StoreError::DuplicateGrant)
    );

    let account = AccountRecord {
        account_id: "acct-001".to_owned(),
        ledger_id: cur_id,
        owner_id: "user-1".to_owned(),
        kind: AccountKind::Holder,
        salt: "v1".to_owned(),
    };
    store.insert_account(account.clone())?;
    assert_eq!(
        store.insert_account(AccountRecord {
            owner_id: "user-2".to_owned(),
            ..account.clone()
        }),
        Err(StoreError::DuplicateAccountId("acct-001".to_owned()))
    );
    assert_eq!(
        store.insert_account(AccountRecord {
            account_id: "acct-002".to_owned(),
            ..account
        }),
        Err(StoreError::DuplicateAccountSlot)
    );

    // Snapshot includes only currency allocations/currencies/grants and excludes system rows.
    let snap = store.currency_registry_snapshot();
    assert!(snap.is_some());
    if let Some(snap) = snap {
        assert_eq!(snap.allocations.len(), 1);
        assert_eq!(snap.allocations[0].ledger_id, cur_id);
        assert_eq!(snap.currencies.len(), 1);
        assert_eq!(snap.grants, vec![grant]);
    }

    Ok(())
}
