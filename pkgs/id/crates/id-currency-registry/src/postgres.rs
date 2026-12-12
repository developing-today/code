//! The Postgres-backed registry [`Store`] (#10070 item 1; decision 1
//! on issue #2317: the registry store is Postgres).
//!
//! [`PostgresStore`] writes through to the tables of migration
//! `0001` and keeps an [`InMemoryStore`] as its read view:
//!
//! - **Open loads.** [`PostgresStore::open`] reads every
//!   `ledger_allocation`, `currency`, `currency_issuer` and `account`
//!   row into the view, each through the view's own constraint
//!   checks, so a database the seam would refuse is refused at open
//!   rather than half-trusted.
//! - **The seam's verdict comes first.** A write is checked against
//!   the view before it reaches the database, so a refusal is the
//!   same [`StoreError`] the in-memory store gives, and a refused
//!   write never touches the database.
//! - **The database decides last.** An accepted write is sent to
//!   Postgres, and only once Postgres has committed it does the view
//!   record it. If Postgres fails or refuses (a lost connection, or a
//!   row another writer put there), the store answers
//!   [`StoreError::Backend`] and the view is unchanged.
//!
//! The view is why reads answer from memory and return references,
//! as the [`Store`] seam requires. It is also why this store assumes
//! it is the only writer to its database: the design's gateway is the
//! single writer (design #2062 section 4), and a row written behind
//! its back stays invisible until the store is reopened. A write that
//! collides with such a row is refused by Postgres's constraints, not
//! silently overwritten.
//!
//! Ledger ids are chosen by [`crate::Allocator`] over this store, as
//! over any store. Each allocation also moves migration `0001`'s
//! sequence for its range past the new id, so the SQL
//! `allocate_ledger` function and this store never hand out the same
//! id, whichever of the two allocates first.
//!
//! The client is the synchronous `postgres` crate: the [`Store`] seam
//! is synchronous, and so is every caller of it today.

use std::fmt;

use postgres::{Client, Row};

use crate::LedgerKind;
use crate::registry::{
    AccountKind, AccountRecord, CurrencyRecord, CurrencyStatus, IssuerGrant, IssuerRole,
    SupplyPolicy,
};
use crate::store::{Allocation, CurrencyRegistrySnapshot, InMemoryStore, Store, StoreError};

/// A registry [`Store`] backed by Postgres (the tables of migration
/// `0001`), read through an in-memory view. See the module docs.
pub struct PostgresStore {
    client: Client,
    view: InMemoryStore,
}

impl fmt::Debug for PostgresStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PostgresStore")
            .field("view", &self.view)
            .finish_non_exhaustive()
    }
}

fn backend(err: &postgres::Error) -> StoreError {
    StoreError::Backend(err.to_string())
}

fn refused_row(table: &str, detail: impl fmt::Display) -> StoreError {
    StoreError::Backend(format!("{table} row refused at open: {detail}"))
}

fn ledger_from_db(table: &str, value: i64) -> Result<u32, StoreError> {
    u32::try_from(value).map_err(|_| refused_row(table, format!("ledger {value} is not a u32")))
}

fn ledger_kind(table: &str, text: &str) -> Result<LedgerKind, StoreError> {
    match text {
        "currency" => Ok(LedgerKind::Currency),
        "system" => Ok(LedgerKind::System),
        "tenancy" => Ok(LedgerKind::Tenancy),
        other => Err(refused_row(table, format!("unknown ledger kind {other}"))),
    }
}

fn currency_status(text: &str) -> Result<CurrencyStatus, StoreError> {
    match text {
        "active" => Ok(CurrencyStatus::Active),
        "frozen" => Ok(CurrencyStatus::Frozen),
        "sunset" => Ok(CurrencyStatus::Sunset),
        other => Err(refused_row("currency", format!("unknown status {other}"))),
    }
}

fn issuer_role(text: &str) -> Result<IssuerRole, StoreError> {
    match text {
        "issuer" => Ok(IssuerRole::Issuer),
        "minter" => Ok(IssuerRole::Minter),
        other => Err(refused_row(
            "currency_issuer",
            format!("unknown role {other}"),
        )),
    }
}

fn account_kind(text: &str) -> Result<AccountKind, StoreError> {
    match text {
        "issuer" => Ok(AccountKind::Issuer),
        "liquidity" => Ok(AccountKind::Liquidity),
        "fee" => Ok(AccountKind::Fee),
        "burn" => Ok(AccountKind::Burn),
        "holder" => Ok(AccountKind::Holder),
        other => Err(refused_row("account", format!("unknown kind {other}"))),
    }
}

/// The sequence migration `0001` allocates `kind` from.
const fn sequence_for(kind: LedgerKind) -> &'static str {
    match kind {
        LedgerKind::Currency => "ledger_currency_seq",
        LedgerKind::System | LedgerKind::Tenancy => "ledger_system_seq",
    }
}

fn currency_from_row(row: &Row) -> Result<CurrencyRecord, StoreError> {
    let ledger: i64 = row.try_get("ledger_id").map_err(|e| backend(&e))?;
    let scale: i16 = row.try_get("scale").map_err(|e| backend(&e))?;
    let status: String = row.try_get("status").map_err(|e| backend(&e))?;
    let mintable: Option<bool> = row.try_get("mintable").map_err(|e| backend(&e))?;
    let cap: Option<String> = row.try_get("cap").map_err(|e| backend(&e))?;
    let cap = cap
        .map(|text| {
            text.parse::<u128>()
                .map_err(|_| refused_row("currency", format!("supply cap {text} is not a u128")))
        })
        .transpose()?;
    Ok(CurrencyRecord {
        ledger_id: ledger_from_db("currency", ledger)?,
        currency_id: row.try_get("currency_id").map_err(|e| backend(&e))?,
        name: row.try_get("name").map_err(|e| backend(&e))?,
        symbol: row.try_get("symbol").map_err(|e| backend(&e))?,
        scale: u8::try_from(scale)
            .map_err(|_| refused_row("currency", format!("scale {scale} is not a u8")))?,
        issuer_id: row.try_get("issuer_id").map_err(|e| backend(&e))?,
        supply_policy: SupplyPolicy {
            mintable: mintable
                .ok_or_else(|| refused_row("currency", "supply_policy has no mintable flag"))?,
            cap,
            policy_uri: row.try_get("policy_uri").map_err(|e| backend(&e))?,
        },
        status: currency_status(&status)?,
        graph_object_id: row.try_get("graph_object_id").map_err(|e| backend(&e))?,
    })
}

impl PostgresStore {
    /// Open the store over `client`, a connection to a database that
    /// migration `0001` has been applied to, and load its rows.
    ///
    /// Grants and accounts load in the order they were recorded
    /// (`created_at`, then key), which is the order
    /// [`Store::grants_for_ledger`] promises.
    ///
    /// # Errors
    ///
    /// [`StoreError::Backend`] when a query fails or a row is one the
    /// [`Store`] seam would refuse (an id out of range, an unknown
    /// enum value, a duplicate the view rejects).
    pub fn open(mut client: Client) -> Result<Self, StoreError> {
        let mut view = InMemoryStore::new();
        for row in client
            .query(
                "SELECT ledger_id, kind, owner_ref FROM ledger_allocation ORDER BY ledger_id",
                &[],
            )
            .map_err(|e| backend(&e))?
        {
            let ledger: i64 = row.try_get(0).map_err(|e| backend(&e))?;
            let kind: String = row.try_get(1).map_err(|e| backend(&e))?;
            view.insert_allocation(Allocation {
                ledger_id: ledger_from_db("ledger_allocation", ledger)?,
                kind: ledger_kind("ledger_allocation", &kind)?,
                owner_ref: row.try_get(2).map_err(|e| backend(&e))?,
            })
            .map_err(|e| refused_row("ledger_allocation", e))?;
        }
        for row in client
            .query(
                "SELECT ledger_id, currency_id, name, symbol, scale, issuer_id, \
                 (supply_policy->>'mintable')::boolean AS mintable, \
                 supply_policy->>'cap' AS cap, \
                 supply_policy->>'policy_uri' AS policy_uri, \
                 status, graph_object_id \
                 FROM currency ORDER BY ledger_id",
                &[],
            )
            .map_err(|e| backend(&e))?
        {
            view.insert_currency(currency_from_row(&row)?)
                .map_err(|e| refused_row("currency", e))?;
        }
        for row in client
            .query(
                "SELECT ledger_id, account_id, role, granted_by FROM currency_issuer \
                 ORDER BY created_at, ledger_id, account_id, role",
                &[],
            )
            .map_err(|e| backend(&e))?
        {
            let ledger: i64 = row.try_get(0).map_err(|e| backend(&e))?;
            let role: String = row.try_get(2).map_err(|e| backend(&e))?;
            view.insert_grant(IssuerGrant {
                ledger_id: ledger_from_db("currency_issuer", ledger)?,
                account_id: row.try_get(1).map_err(|e| backend(&e))?,
                role: issuer_role(&role)?,
                granted_by: row.try_get(3).map_err(|e| backend(&e))?,
            })
            .map_err(|e| refused_row("currency_issuer", e))?;
        }
        for row in client
            .query(
                "SELECT account_id, ledger_id, owner_id, kind, salt FROM account \
                 ORDER BY created_at, account_id",
                &[],
            )
            .map_err(|e| backend(&e))?
        {
            let ledger: i64 = row.try_get(1).map_err(|e| backend(&e))?;
            let kind: String = row.try_get(3).map_err(|e| backend(&e))?;
            view.insert_account(AccountRecord {
                account_id: row.try_get(0).map_err(|e| backend(&e))?,
                ledger_id: ledger_from_db("account", ledger)?,
                owner_id: row.try_get(2).map_err(|e| backend(&e))?,
                kind: account_kind(&kind)?,
                salt: row.try_get(4).map_err(|e| backend(&e))?,
            })
            .map_err(|e| refused_row("account", e))?;
        }
        Ok(Self { client, view })
    }

    /// Close the store and hand back its connection.
    #[must_use]
    pub fn into_client(self) -> Client {
        self.client
    }
}

impl Store for PostgresStore {
    fn currency_registry_snapshot(&self) -> Option<CurrencyRegistrySnapshot> {
        self.view.currency_registry_snapshot()
    }

    fn insert_allocation(&mut self, allocation: Allocation) -> Result<(), StoreError> {
        self.view.check_allocation(&allocation)?;
        let ledger = i64::from(allocation.ledger_id);
        let mut tx = self.client.transaction().map_err(|e| backend(&e))?;
        tx.execute(
            "INSERT INTO ledger_allocation (ledger_id, kind, owner_ref) VALUES ($1, $2, $3)",
            &[&ledger, &allocation.kind.as_str(), &allocation.owner_ref],
        )
        .map_err(|e| backend(&e))?;
        // Keep the SQL allocator's sequence past every id this store
        // hands out, so `allocate_ledger` never reissues one. A fresh
        // sequence (`is_called` false) would hand out its start value
        // next, so it is moved even when the id equals that value.
        let sequence = sequence_for(allocation.kind);
        tx.execute(
            &format!(
                "SELECT setval('{sequence}', $1, true) FROM {sequence} \
                 WHERE last_value < $1 OR NOT is_called"
            ),
            &[&ledger],
        )
        .map_err(|e| backend(&e))?;
        tx.commit().map_err(|e| backend(&e))?;
        self.view.insert_allocation(allocation)
    }

    fn allocation(&self, ledger_id: u32) -> Option<&Allocation> {
        self.view.allocation(ledger_id)
    }

    fn highest_in_range(&self, kind: LedgerKind) -> Option<u32> {
        self.view.highest_in_range(kind)
    }

    fn insert_currency(&mut self, record: CurrencyRecord) -> Result<(), StoreError> {
        self.view.check_currency(&record)?;
        let ledger = i64::from(record.ledger_id);
        let scale = i16::from(record.scale);
        let cap = record.supply_policy.cap.map(|cap| cap.to_string());
        self.client
            .execute(
                "INSERT INTO currency (ledger_id, currency_id, name, symbol, scale, issuer_id, \
                 supply_policy, status, graph_object_id) VALUES ($1, $2, $3, $4, $5, $6, \
                 jsonb_build_object('mintable', $7::boolean, 'cap', $8::text::numeric, \
                 'policy_uri', $9::text), $10, $11)",
                &[
                    &ledger,
                    &record.currency_id,
                    &record.name,
                    &record.symbol,
                    &scale,
                    &record.issuer_id,
                    &record.supply_policy.mintable,
                    &cap,
                    &record.supply_policy.policy_uri,
                    &record.status.as_str(),
                    &record.graph_object_id,
                ],
            )
            .map_err(|e| backend(&e))?;
        self.view.insert_currency(record)
    }

    fn set_currency_status(
        &mut self,
        ledger_id: u32,
        status: CurrencyStatus,
    ) -> Result<(), StoreError> {
        self.view.check_currency_status(ledger_id)?;
        let updated = self
            .client
            .execute(
                "UPDATE currency SET status = $2, updated_at = now() WHERE ledger_id = $1",
                &[&i64::from(ledger_id), &status.as_str()],
            )
            .map_err(|e| backend(&e))?;
        if updated != 1 {
            return Err(StoreError::Backend(format!(
                "currency row for ledger {ledger_id} is missing from the database"
            )));
        }
        self.view.set_currency_status(ledger_id, status)
    }

    fn currency_by_id(&self, currency_id: &str) -> Option<&CurrencyRecord> {
        self.view.currency_by_id(currency_id)
    }

    fn currency_by_ledger(&self, ledger_id: u32) -> Option<&CurrencyRecord> {
        self.view.currency_by_ledger(ledger_id)
    }

    fn symbol_taken(&self, issuer_id: &str, symbol: &str) -> bool {
        self.view.symbol_taken(issuer_id, symbol)
    }

    fn insert_grant(&mut self, grant: IssuerGrant) -> Result<(), StoreError> {
        self.view.check_grant(&grant)?;
        self.client
            .execute(
                "INSERT INTO currency_issuer (ledger_id, account_id, role, granted_by) \
                 VALUES ($1, $2, $3, $4)",
                &[
                    &i64::from(grant.ledger_id),
                    &grant.account_id,
                    &grant.role.as_str(),
                    &grant.granted_by,
                ],
            )
            .map_err(|e| backend(&e))?;
        self.view.insert_grant(grant)
    }

    fn grants_for_ledger(&self, ledger_id: u32) -> Vec<IssuerGrant> {
        self.view.grants_for_ledger(ledger_id)
    }

    fn insert_account(&mut self, account: AccountRecord) -> Result<(), StoreError> {
        self.view.check_account(&account)?;
        self.client
            .execute(
                "INSERT INTO account (account_id, ledger_id, owner_id, kind, salt) \
                 VALUES ($1, $2, $3, $4, $5)",
                &[
                    &account.account_id,
                    &i64::from(account.ledger_id),
                    &account.owner_id,
                    &account.kind.as_str(),
                    &account.salt,
                ],
            )
            .map_err(|e| backend(&e))?;
        self.view.insert_account(account)
    }
}
