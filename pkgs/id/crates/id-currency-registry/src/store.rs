//! Storage seam for the registry.
//!
//! The production store is Postgres (migration `0001`); its
//! constraints are the authority. [`Store`] states the operations
//! the allocator and registry need, and [`InMemoryStore`] implements
//! them with exactly the migration's uniqueness and range rules, so
//! behaviour proven against the in-memory store is the behaviour the
//! schema enforces (the schema side is proven separately against a
//! real Postgres by `scripts/test-migration.sh`).

use std::collections::BTreeMap;
use std::fmt;

use crate::LedgerKind;
use crate::registry::{AccountRecord, CurrencyRecord, CurrencyStatus, IssuerGrant};

/// One row of `ledger_allocation` (design section 2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allocation {
    /// The allocated ledger u32 (never 0, never recycled).
    pub ledger_id: u32,
    /// Why this u32 was spent.
    pub kind: LedgerKind,
    /// Currency id, system-account purpose, or tenant id.
    pub owner_ref: String,
}

/// A stable read of the currency-registry rows that a gateway replays
/// against its durable intent log. Factory account rows are deliberately
/// outside this projection: the gateway intent log does not own them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CurrencyRegistrySnapshot {
    /// Currency ledger allocations, ordered by ledger id.
    pub allocations: Vec<Allocation>,
    /// All currency rows, ordered by currency id.
    pub currencies: Vec<CurrencyRecord>,
    /// Grants for currency ledgers, ordered by ledger, role, and account.
    pub grants: Vec<IssuerGrant>,
}

/// A store failure. Each variant mirrors a constraint in migration
/// `0001`, named so a caller can tell a uniqueness rejection (a
/// verdict about the request) from an unknown reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The ledger id is already allocated; ids are never recycled.
    AlreadyAllocated(u32),
    /// A `currency_id` is already registered (globally unique,
    /// decision 3 on issue #2317).
    DuplicateCurrencyId(String),
    /// A currency is already registered for this ledger; each ledger
    /// can identify at most one currency.
    DuplicateCurrencyLedger(u32),
    /// The `(issuer_id, symbol)` pair is already registered; symbol
    /// is unique per issuer, not globally (design section 2.3).
    DuplicateSymbol {
        /// The issuer whose namespace already holds the symbol.
        issuer_id: String,
        /// The conflicting symbol.
        symbol: String,
    },
    /// No allocation exists for this ledger id.
    UnknownLedger(u32),
    /// The ledger exists but is not a currency allocation.
    LedgerNotCurrency(u32),
    /// The derived account id is already recorded.
    DuplicateAccountId(String),
    /// An account already occupies this `(ledger, owner, kind, salt)`
    /// slot.
    DuplicateAccountSlot,
    /// This `(ledger, account, role)` grant already exists.
    DuplicateGrant,
    /// A durable store's backend failed or refused a write that the
    /// store's own verdict accepted (for the Postgres store: a lost
    /// connection, or another writer behind the single-writer
    /// gateway's back). Nothing was recorded in the store's view;
    /// reopen it to reload what the backend holds.
    Backend(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyAllocated(id) => {
                write!(f, "ledger {id} is already allocated and never recycled")
            }
            Self::DuplicateCurrencyId(id) => {
                write!(f, "currency_id {id} is already registered")
            }
            Self::DuplicateCurrencyLedger(id) => {
                write!(f, "ledger {id} already has a registered currency")
            }
            Self::DuplicateSymbol { issuer_id, symbol } => {
                write!(f, "issuer {issuer_id} already registers symbol {symbol}")
            }
            Self::UnknownLedger(id) => write!(f, "ledger {id} is not allocated"),
            Self::LedgerNotCurrency(id) => {
                write!(f, "ledger {id} is not a currency allocation")
            }
            Self::DuplicateAccountId(id) => {
                write!(f, "account {id} is already recorded")
            }
            Self::DuplicateAccountSlot => {
                write!(
                    f,
                    "an account already occupies this (ledger, owner, kind, salt) slot"
                )
            }
            Self::DuplicateGrant => write!(f, "this issuer grant already exists"),
            Self::Backend(detail) => write!(f, "registry store backend failed: {detail}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// The operations the allocator and registry require of a store.
///
/// Implementations must enforce the migration's constraints, not
/// just record rows: a store that accepts a duplicate `currency_id`
/// or more than one currency for a ledger is not a registry store.
pub trait Store {
    /// A complete snapshot of the currency rows this store owns, when it
    /// can enumerate them. Gateway startup uses this to compare durable
    /// registry state with the intent log before replay mutates anything.
    ///
    /// The default keeps existing store implementations source-compatible;
    /// stores that persist registry rows should implement this method so
    /// startup can also detect rows that have no matching intent.
    fn currency_registry_snapshot(&self) -> Option<CurrencyRegistrySnapshot> {
        None
    }

    /// Record a new allocation. Fails with
    /// [`StoreError::AlreadyAllocated`] if the id is taken — this is
    /// the never-recycle rule at the storage layer.
    fn insert_allocation(&mut self, allocation: Allocation) -> Result<(), StoreError>;

    /// Look up an allocation by ledger id.
    fn allocation(&self, ledger_id: u32) -> Option<&Allocation>;

    /// The highest allocated id inside `kind`'s range, if any. The
    /// allocator derives the next candidate from this, so allocation
    /// stays monotonic even across reservations made out of band.
    fn highest_in_range(&self, kind: LedgerKind) -> Option<u32>;

    /// Record a currency row for an allocated currency ledger.
    fn insert_currency(&mut self, record: CurrencyRecord) -> Result<(), StoreError>;

    /// Set the lifecycle status of the currency recorded for
    /// `ledger_id` (the registry's status-transition write,
    /// #13342). Fails with [`StoreError::UnknownLedger`] if no
    /// currency row exists for the ledger.
    fn set_currency_status(
        &mut self,
        ledger_id: u32,
        status: CurrencyStatus,
    ) -> Result<(), StoreError>;

    /// Look up a currency by its semantic id.
    fn currency_by_id(&self, currency_id: &str) -> Option<&CurrencyRecord>;

    /// Look up a currency by its ledger id.
    fn currency_by_ledger(&self, ledger_id: u32) -> Option<&CurrencyRecord>;

    /// Whether `symbol` is already registered in `issuer_id`'s
    /// namespace. Lets the registry reject before spending a ledger
    /// id; [`Store::insert_currency`] still enforces the rule.
    fn symbol_taken(&self, issuer_id: &str, symbol: &str) -> bool;

    /// Record an issuer/minter grant.
    fn insert_grant(&mut self, grant: IssuerGrant) -> Result<(), StoreError>;

    /// Every grant recorded for `ledger_id`, in insertion order (the
    /// `currency_issuer` rows for one currency). Empty for a ledger
    /// with no currency. This is the read side of
    /// [`Store::insert_grant`]: a caller that rebuilds state after a
    /// restart reads the minter set back from here instead of keeping
    /// its own copy (#10070 item 1).
    fn grants_for_ledger(&self, ledger_id: u32) -> Vec<IssuerGrant>;

    /// Record a factory account index row.
    fn insert_account(&mut self, account: AccountRecord) -> Result<(), StoreError>;
}

/// In-memory [`Store`] enforcing the migration's constraints.
///
/// Used by tests, by callers that rebuild the registry from another
/// durable record, and as the read view of the Postgres store
/// (`postgres` feature), whose writes it vets before they reach the
/// database.
#[derive(Debug, Default, Clone)]
pub struct InMemoryStore {
    allocations: BTreeMap<u32, Allocation>,
    currencies_by_id: BTreeMap<String, CurrencyRecord>,
    currencies_by_ledger: BTreeMap<u32, String>,
    grants: Vec<IssuerGrant>,
    accounts: Vec<AccountRecord>,
}

impl InMemoryStore {
    /// A new, empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Look up a recorded factory account row by its derived `account_id`.
    #[must_use]
    pub fn account_by_id(&self, account_id: &str) -> Option<&AccountRecord> {
        self.accounts.iter().find(|a| a.account_id == account_id)
    }

    /// All recorded factory account rows for `ledger_id`, in insertion order.
    #[must_use]
    pub fn accounts_for_ledger(&self, ledger_id: u32) -> Vec<AccountRecord> {
        self.accounts
            .iter()
            .filter(|a| a.ledger_id == ledger_id)
            .cloned()
            .collect()
    }

    /// Total number of allocated ledgers across all kinds.
    #[must_use]
    pub fn allocation_count(&self) -> usize {
        self.allocations.len()
    }

    /// Total number of registered currencies.
    #[must_use]
    pub fn currency_count(&self) -> usize {
        self.currencies_by_id.len()
    }

    /// Whether the store has no allocations, currencies, grants, or accounts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.allocations.is_empty()
            && self.currencies_by_id.is_empty()
            && self.grants.is_empty()
            && self.accounts.is_empty()
    }
}

impl InMemoryStore {
    /// The [`Store::insert_allocation`] verdict, without the write.
    pub(crate) fn check_allocation(&self, allocation: &Allocation) -> Result<(), StoreError> {
        if self.allocations.contains_key(&allocation.ledger_id) {
            return Err(StoreError::AlreadyAllocated(allocation.ledger_id));
        }
        Ok(())
    }

    /// The [`Store::insert_currency`] verdict, without the write.
    pub(crate) fn check_currency(&self, record: &CurrencyRecord) -> Result<(), StoreError> {
        match self.allocations.get(&record.ledger_id) {
            None => return Err(StoreError::UnknownLedger(record.ledger_id)),
            Some(allocation) if allocation.kind != LedgerKind::Currency => {
                return Err(StoreError::LedgerNotCurrency(record.ledger_id));
            }
            Some(_) => {}
        }
        if self.currencies_by_id.contains_key(&record.currency_id) {
            return Err(StoreError::DuplicateCurrencyId(record.currency_id.clone()));
        }
        if self.currencies_by_ledger.contains_key(&record.ledger_id) {
            return Err(StoreError::DuplicateCurrencyLedger(record.ledger_id));
        }
        if self.symbol_taken(&record.issuer_id, &record.symbol) {
            return Err(StoreError::DuplicateSymbol {
                issuer_id: record.issuer_id.clone(),
                symbol: record.symbol.clone(),
            });
        }
        Ok(())
    }

    /// The [`Store::set_currency_status`] verdict, without the write.
    pub(crate) fn check_currency_status(&self, ledger_id: u32) -> Result<(), StoreError> {
        if self.currencies_by_ledger.contains_key(&ledger_id) {
            Ok(())
        } else {
            Err(StoreError::UnknownLedger(ledger_id))
        }
    }

    /// The [`Store::insert_grant`] verdict, without the write.
    pub(crate) fn check_grant(&self, grant: &IssuerGrant) -> Result<(), StoreError> {
        if self.currency_by_ledger(grant.ledger_id).is_none() {
            return Err(StoreError::UnknownLedger(grant.ledger_id));
        }
        if self.grants.iter().any(|g| {
            g.ledger_id == grant.ledger_id
                && g.account_id == grant.account_id
                && g.role == grant.role
        }) {
            return Err(StoreError::DuplicateGrant);
        }
        Ok(())
    }

    /// The [`Store::insert_account`] verdict, without the write.
    pub(crate) fn check_account(&self, account: &AccountRecord) -> Result<(), StoreError> {
        if self.currency_by_ledger(account.ledger_id).is_none() {
            return Err(StoreError::UnknownLedger(account.ledger_id));
        }
        if self
            .accounts
            .iter()
            .any(|a| a.account_id == account.account_id)
        {
            return Err(StoreError::DuplicateAccountId(account.account_id.clone()));
        }
        if self.accounts.iter().any(|a| {
            a.ledger_id == account.ledger_id
                && a.owner_id == account.owner_id
                && a.kind == account.kind
                && a.salt == account.salt
        }) {
            return Err(StoreError::DuplicateAccountSlot);
        }
        Ok(())
    }
}

impl Store for InMemoryStore {
    fn currency_registry_snapshot(&self) -> Option<CurrencyRegistrySnapshot> {
        let currency_ledgers: std::collections::BTreeSet<u32> = self
            .allocations
            .values()
            .filter(|allocation| allocation.kind == LedgerKind::Currency)
            .map(|allocation| allocation.ledger_id)
            .collect();
        Some(CurrencyRegistrySnapshot {
            allocations: self
                .allocations
                .values()
                .filter(|allocation| allocation.kind == LedgerKind::Currency)
                .cloned()
                .collect(),
            currencies: self.currencies_by_id.values().cloned().collect(),
            grants: self
                .grants
                .iter()
                .filter(|grant| currency_ledgers.contains(&grant.ledger_id))
                .cloned()
                .collect(),
        })
    }

    fn insert_allocation(&mut self, allocation: Allocation) -> Result<(), StoreError> {
        self.check_allocation(&allocation)?;
        self.allocations.insert(allocation.ledger_id, allocation);
        Ok(())
    }

    fn allocation(&self, ledger_id: u32) -> Option<&Allocation> {
        self.allocations.get(&ledger_id)
    }

    fn highest_in_range(&self, kind: LedgerKind) -> Option<u32> {
        self.allocations
            .keys()
            .filter(|id| kind.contains(**id))
            .max()
            .copied()
    }

    fn insert_currency(&mut self, record: CurrencyRecord) -> Result<(), StoreError> {
        self.check_currency(&record)?;
        self.currencies_by_ledger
            .insert(record.ledger_id, record.currency_id.clone());
        self.currencies_by_id
            .insert(record.currency_id.clone(), record);
        Ok(())
    }

    fn set_currency_status(
        &mut self,
        ledger_id: u32,
        status: CurrencyStatus,
    ) -> Result<(), StoreError> {
        self.check_currency_status(ledger_id)?;
        let currency_id = self
            .currencies_by_ledger
            .get(&ledger_id)
            .cloned()
            .ok_or(StoreError::UnknownLedger(ledger_id))?;
        if let Some(record) = self.currencies_by_id.get_mut(&currency_id) {
            record.status = status;
        }
        Ok(())
    }

    fn currency_by_id(&self, currency_id: &str) -> Option<&CurrencyRecord> {
        self.currencies_by_id.get(currency_id)
    }

    fn currency_by_ledger(&self, ledger_id: u32) -> Option<&CurrencyRecord> {
        self.currencies_by_ledger
            .get(&ledger_id)
            .and_then(|id| self.currencies_by_id.get(id))
    }

    fn symbol_taken(&self, issuer_id: &str, symbol: &str) -> bool {
        self.currencies_by_id
            .values()
            .any(|c| c.issuer_id == issuer_id && c.symbol == symbol)
    }

    fn insert_grant(&mut self, grant: IssuerGrant) -> Result<(), StoreError> {
        self.check_grant(&grant)?;
        self.grants.push(grant);
        Ok(())
    }

    fn grants_for_ledger(&self, ledger_id: u32) -> Vec<IssuerGrant> {
        self.grants
            .iter()
            .filter(|g| g.ledger_id == ledger_id)
            .cloned()
            .collect()
    }

    fn insert_account(&mut self, account: AccountRecord) -> Result<(), StoreError> {
        self.check_account(&account)?;
        self.accounts.push(account);
        Ok(())
    }
}

/// A mutable reference to a store is itself a store. This is what
/// lets [`crate::Allocator`] and [`crate::Registry`] share one store
/// without either owning it.
impl<T: Store + ?Sized> Store for &mut T {
    fn currency_registry_snapshot(&self) -> Option<CurrencyRegistrySnapshot> {
        (**self).currency_registry_snapshot()
    }

    fn insert_allocation(&mut self, allocation: Allocation) -> Result<(), StoreError> {
        (**self).insert_allocation(allocation)
    }

    fn allocation(&self, ledger_id: u32) -> Option<&Allocation> {
        (**self).allocation(ledger_id)
    }

    fn highest_in_range(&self, kind: LedgerKind) -> Option<u32> {
        (**self).highest_in_range(kind)
    }

    fn insert_currency(&mut self, record: CurrencyRecord) -> Result<(), StoreError> {
        (**self).insert_currency(record)
    }

    fn set_currency_status(
        &mut self,
        ledger_id: u32,
        status: CurrencyStatus,
    ) -> Result<(), StoreError> {
        (**self).set_currency_status(ledger_id, status)
    }

    fn currency_by_id(&self, currency_id: &str) -> Option<&CurrencyRecord> {
        (**self).currency_by_id(currency_id)
    }

    fn currency_by_ledger(&self, ledger_id: u32) -> Option<&CurrencyRecord> {
        (**self).currency_by_ledger(ledger_id)
    }

    fn symbol_taken(&self, issuer_id: &str, symbol: &str) -> bool {
        (**self).symbol_taken(issuer_id, symbol)
    }

    fn insert_grant(&mut self, grant: IssuerGrant) -> Result<(), StoreError> {
        (**self).insert_grant(grant)
    }

    fn grants_for_ledger(&self, ledger_id: u32) -> Vec<IssuerGrant> {
        (**self).grants_for_ledger(ledger_id)
    }

    fn insert_account(&mut self, account: AccountRecord) -> Result<(), StoreError> {
        (**self).insert_account(account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CURRENCY_RANGE_START;
    use crate::registry::{AccountKind, IssuerRole, SupplyPolicy};

    fn sample_currency(ledger_id: u32, currency_id: &str, symbol: &str) -> CurrencyRecord {
        CurrencyRecord {
            ledger_id,
            currency_id: currency_id.to_owned(),
            name: format!("Currency {symbol}"),
            symbol: symbol.to_owned(),
            scale: 2,
            issuer_id: "issuer-1".to_owned(),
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
    fn empty_store_and_allocation_constraints() -> Result<(), StoreError> {
        let mut store = InMemoryStore::new();
        assert!(store.is_empty());
        assert_eq!(store.allocation_count(), 0);
        assert_eq!(store.currency_count(), 0);

        store.insert_allocation(Allocation {
            ledger_id: 1,
            kind: LedgerKind::System,
            owner_ref: "sys-1".to_owned(),
        })?;
        store.insert_allocation(Allocation {
            ledger_id: CURRENCY_RANGE_START,
            kind: LedgerKind::Currency,
            owner_ref: "cur-1".to_owned(),
        })?;
        assert!(!store.is_empty());
        assert_eq!(store.allocation_count(), 2);
        assert_eq!(store.highest_in_range(LedgerKind::System), Some(1));
        assert_eq!(
            store.highest_in_range(LedgerKind::Currency),
            Some(CURRENCY_RANGE_START)
        );
        assert_eq!(
            store.insert_allocation(Allocation {
                ledger_id: CURRENCY_RANGE_START,
                kind: LedgerKind::Currency,
                owner_ref: "cur-dup".to_owned(),
            }),
            Err(StoreError::AlreadyAllocated(CURRENCY_RANGE_START))
        );
        Ok(())
    }

    #[test]
    fn currency_grant_and_account_uniqueness_and_queries() -> Result<(), StoreError> {
        let mut store = InMemoryStore::new();
        store.insert_allocation(Allocation {
            ledger_id: 5,
            kind: LedgerKind::System,
            owner_ref: "sys".to_owned(),
        })?;
        assert_eq!(
            store.insert_currency(sample_currency(5, "bad-kind", "BAD")),
            Err(StoreError::LedgerNotCurrency(5))
        );
        assert_eq!(
            store.insert_currency(sample_currency(CURRENCY_RANGE_START, "unalloc", "UNA")),
            Err(StoreError::UnknownLedger(CURRENCY_RANGE_START))
        );

        store.insert_allocation(Allocation {
            ledger_id: CURRENCY_RANGE_START,
            kind: LedgerKind::Currency,
            owner_ref: "cur-1".to_owned(),
        })?;
        store.insert_currency(sample_currency(CURRENCY_RANGE_START, "cur-1", "USDX"))?;
        assert_eq!(store.currency_count(), 1);

        store.set_currency_status(CURRENCY_RANGE_START, CurrencyStatus::Frozen)?;
        assert_eq!(
            store.currency_by_id("cur-1").map(|c| c.status),
            Some(CurrencyStatus::Frozen)
        );

        let grant = IssuerGrant {
            ledger_id: CURRENCY_RANGE_START,
            account_id: "issuer-1".to_owned(),
            role: IssuerRole::Issuer,
            granted_by: None,
        };
        store.insert_grant(grant.clone())?;
        assert_eq!(store.insert_grant(grant), Err(StoreError::DuplicateGrant));

        let acct = AccountRecord {
            account_id: "acct-hex-1".to_owned(),
            ledger_id: CURRENCY_RANGE_START,
            owner_id: "holder-1".to_owned(),
            kind: AccountKind::Holder,
            salt: String::new(),
        };
        store.insert_account(acct.clone())?;
        assert_eq!(store.account_by_id("acct-hex-1"), Some(&acct));
        assert_eq!(
            store.accounts_for_ledger(CURRENCY_RANGE_START),
            vec![acct.clone()]
        );
        assert_eq!(
            store.insert_account(AccountRecord {
                account_id: "acct-hex-2".to_owned(),
                ..acct
            }),
            Err(StoreError::DuplicateAccountSlot)
        );
        Ok(())
    }

    #[test]
    fn snapshot_excludes_non_currency_allocations_and_mut_ref_delegates() -> Result<(), StoreError>
    {
        let mut store = InMemoryStore::new();
        {
            let mut_ref: &mut InMemoryStore = &mut store;
            Store::insert_allocation(
                &mut &mut *mut_ref,
                Allocation {
                    ledger_id: 2,
                    kind: LedgerKind::Tenancy,
                    owner_ref: "tenant-1".to_owned(),
                },
            )?;
            Store::insert_allocation(
                &mut &mut *mut_ref,
                Allocation {
                    ledger_id: CURRENCY_RANGE_START,
                    kind: LedgerKind::Currency,
                    owner_ref: "cur-1".to_owned(),
                },
            )?;
            Store::insert_currency(
                &mut &mut *mut_ref,
                sample_currency(CURRENCY_RANGE_START, "cur-1", "EURX"),
            )?;
        }

        let snapshot = store.currency_registry_snapshot();
        assert!(snapshot.is_some());
        if let Some(snap) = snapshot {
            assert_eq!(snap.allocations.len(), 1);
            assert_eq!(snap.allocations[0].ledger_id, CURRENCY_RANGE_START);
            assert_eq!(snap.currencies.len(), 1);
            assert_eq!(snap.currencies[0].currency_id, "cur-1");
        }
        Ok(())
    }
}
