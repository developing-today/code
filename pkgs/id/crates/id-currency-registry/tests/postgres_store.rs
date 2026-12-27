//! `PostgresStore` against a real Postgres (#10070 item 1).
//!
//! Each test makes its own fresh database, applies migrations `0001`
//! and `0002`, and drives the registry through the store. The oracle
//! for refusals is [`InMemoryStore`]: the seam promises the two stores
//! give the same verdicts, and the Postgres store must also leave no
//! row behind for a refused write. The oracle for durability is a
//! second store opened over a fresh connection: what it reads back is
//! what the database holds.
//!
//! The tests need a server, so they are ignored by default. Run them
//! with `scripts/test-postgres-store.sh`, which starts a throwaway
//! cluster and sets `ID_CURRENCY_REGISTRY_PG` to a connection string
//! for a role allowed to create databases.

#![cfg(feature = "postgres")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use id_currency_registry::{
    AccountKind, Allocator, CURRENCY_RANGE_START, CurrencyRecord, CurrencyStatus, InMemoryStore,
    IssuerGrant, IssuerRole, LedgerKind, MIGRATION_0001_UP, MIGRATION_0002_UP, PostgresStore,
    RegisterAccount, RegisterCurrency, Registry, RegistryError, Store, StoreError, SupplyPolicy,
    store::Allocation,
};
use postgres::{Client, Config, NoTls};

/// `CREATE DATABASE` copies `template1` and fails while another
/// session is using it, so database creation is serialized.
static CREATE: Mutex<()> = Mutex::new(());

fn admin_config() -> Config {
    let url = std::env::var("ID_CURRENCY_REGISTRY_PG")
        .expect("ID_CURRENCY_REGISTRY_PG names the admin connection");
    url.parse().expect("ID_CURRENCY_REGISTRY_PG parses")
}

/// A fresh, migrated database named `name`; returns its config so a
/// test can open as many connections to it as it needs.
fn fresh_database(name: &str) -> Config {
    let _guard = CREATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut admin = admin_config().connect(NoTls).expect("admin connect");
    // One statement per call: a multi-statement batch runs as one
    // implicit transaction, which DROP/CREATE DATABASE refuse.
    admin
        .batch_execute(&format!("DROP DATABASE IF EXISTS {name}"))
        .expect("drop database");
    admin
        .batch_execute(&format!("CREATE DATABASE {name}"))
        .expect("create database");
    let mut config = admin_config();
    config.dbname(name);
    let mut client = config.connect(NoTls).expect("connect to fresh database");
    client
        .batch_execute(MIGRATION_0001_UP)
        .expect("migration 0001");
    client
        .batch_execute(MIGRATION_0002_UP)
        .expect("migration 0002");
    config
}

fn connect(config: &Config) -> Client {
    config.connect(NoTls).expect("connect")
}

fn open(config: &Config) -> PostgresStore {
    PostgresStore::open(connect(config)).expect("open store")
}

fn count(config: &Config, table: &str) -> i64 {
    connect(config)
        .query_one(&format!("SELECT count(*) FROM {table}"), &[])
        .expect("count")
        .get(0)
}

fn register_input(currency_id: &str, issuer_id: &str, symbol: &str) -> RegisterCurrency {
    RegisterCurrency {
        currency_id: currency_id.to_owned(),
        name: format!("{symbol} token"),
        symbol: symbol.to_owned(),
        scale: 2,
        issuer_id: issuer_id.to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: None,
            policy_uri: None,
        },
        graph_object_id: Some(format!("graph-{currency_id}")),
    }
}

fn account(currency_id: &str, account_id: &str, owner_id: &str) -> RegisterAccount {
    RegisterAccount {
        currency_id: currency_id.to_owned(),
        account_id: account_id.to_owned(),
        owner_id: owner_id.to_owned(),
        kind: AccountKind::Holder,
        salt: String::new(),
    }
}

/// Everything a registry wrote reads back, field for field, from a
/// second store opened over a new connection: currencies (including a
/// cap past `u64` and a policy URI that needs JSON escaping), status,
/// grants in grant order, accounts, and the allocator's position.
#[test]
#[ignore = "needs a Postgres server: run scripts/test-postgres-store.sh"]
fn writes_survive_a_reopen() {
    let config = fresh_database("pg_store_reopen");
    let mut registry = Registry::new(open(&config));
    let mut input = register_input("cur-abc", "issuer-1", "ABC");
    input.supply_policy = SupplyPolicy {
        mintable: true,
        cap: Some(u128::MAX - 7),
        policy_uri: Some("https://example.test/policy?\"q\"=1\\".to_owned()),
    };
    let abc = registry.register_currency(input).unwrap();
    let mut plain = register_input("cur-def", "issuer-2", "DEF");
    plain.supply_policy.mintable = false;
    plain.graph_object_id = None;
    let def = registry.register_currency(plain).unwrap();
    registry
        .grant_minter("cur-abc", "minter-b", "issuer-1")
        .unwrap();
    registry
        .grant_minter("cur-abc", "minter-a", "issuer-1")
        .unwrap();
    registry
        .register_account(account("cur-abc", "acct-1", "holder-1"))
        .unwrap();
    let frozen = registry.freeze_currency("cur-def", "issuer-2").unwrap();
    assert_eq!(frozen.status, CurrencyStatus::Frozen);
    let before_grants = registry.grants("cur-abc");
    drop(registry);

    let reopened = Registry::new(open(&config));
    assert_eq!(reopened.resolve("cur-abc"), Some(&abc));
    assert_eq!(reopened.resolve("cur-def"), Some(&frozen));
    assert_eq!(def.ledger_id, abc.ledger_id + 1);
    assert_eq!(reopened.grants("cur-abc"), before_grants);
    assert_eq!(reopened.minters("cur-abc"), vec!["minter-b", "minter-a"]);
    assert_eq!(
        reopened.store().highest_in_range(LedgerKind::Currency),
        Some(def.ledger_id)
    );

    // The account index survived too: recording the same account
    // again is refused by the reopened store's own view.
    let mut reopened = reopened;
    let again = reopened.register_account(account("cur-abc", "acct-1", "holder-1"));
    assert_eq!(
        again,
        Err(RegistryError::Store(StoreError::DuplicateAccountId(
            "acct-1".to_owned()
        )))
    );
}

/// Every refusal the seam defines comes back as the in-memory store's
/// error, and a refused write leaves no row in the database.
#[test]
#[ignore = "needs a Postgres server: run scripts/test-postgres-store.sh"]
fn refusals_match_the_in_memory_store_and_write_nothing() {
    let config = fresh_database("pg_store_refusals");
    let mut pg = Registry::new(open(&config));
    let mut mem = Registry::new(InMemoryStore::new());
    for registry_result in [
        (
            pg.register_currency(register_input("cur-abc", "issuer-1", "ABC")),
            mem.register_currency(register_input("cur-abc", "issuer-1", "ABC")),
        ),
        // Two issuers may share a symbol.
        (
            pg.register_currency(register_input("cur-abc2", "issuer-2", "ABC")),
            mem.register_currency(register_input("cur-abc2", "issuer-2", "ABC")),
        ),
        // A duplicate currency_id and a duplicate (issuer, symbol).
        (
            pg.register_currency(register_input("cur-abc", "issuer-3", "XYZ")),
            mem.register_currency(register_input("cur-abc", "issuer-3", "XYZ")),
        ),
        (
            pg.register_currency(register_input("cur-other", "issuer-1", "ABC")),
            mem.register_currency(register_input("cur-other", "issuer-1", "ABC")),
        ),
    ] {
        assert_eq!(registry_result.0, registry_result.1);
    }
    assert_eq!(count(&config, "currency"), 2);
    assert_eq!(count(&config, "ledger_allocation"), 2);

    let grants = [
        pg.grant_minter("cur-abc", "minter-1", "issuer-1"),
        pg.grant_minter("cur-abc", "minter-1", "issuer-1"),
        pg.grant_minter("cur-abc", "minter-2", "issuer-2"),
    ];
    let mem_grants = [
        mem.grant_minter("cur-abc", "minter-1", "issuer-1"),
        mem.grant_minter("cur-abc", "minter-1", "issuer-1"),
        mem.grant_minter("cur-abc", "minter-2", "issuer-2"),
    ];
    assert_eq!(grants, mem_grants);
    assert_eq!(
        grants[1],
        Err(RegistryError::Store(StoreError::DuplicateGrant))
    );
    // Two issuer rows plus one minter.
    assert_eq!(count(&config, "currency_issuer"), 3);

    let slot_taken = RegisterAccount {
        account_id: "acct-2".to_owned(),
        ..account("cur-abc", "acct-1", "holder-1")
    };
    let accounts = [
        pg.register_account(account("cur-abc", "acct-1", "holder-1")),
        pg.register_account(account("cur-abc2", "acct-1", "holder-9")),
        pg.register_account(slot_taken.clone()),
    ];
    let mem_accounts = [
        mem.register_account(account("cur-abc", "acct-1", "holder-1")),
        mem.register_account(account("cur-abc2", "acct-1", "holder-9")),
        mem.register_account(slot_taken),
    ];
    assert_eq!(accounts, mem_accounts);
    assert_eq!(
        accounts[2],
        Err(RegistryError::Store(StoreError::DuplicateAccountSlot))
    );
    assert_eq!(count(&config, "account"), 1);

    // Store-level refusals the registry never reaches, on a store
    // opened over what the database now holds.
    drop(pg);
    let mut store = open(&config);
    let unknown = store.insert_grant(IssuerGrant {
        ledger_id: CURRENCY_RANGE_START + 99,
        account_id: "x".to_owned(),
        role: IssuerRole::Minter,
        granted_by: None,
    });
    assert_eq!(
        unknown,
        Err(StoreError::UnknownLedger(CURRENCY_RANGE_START + 99))
    );
    assert_eq!(
        store.set_currency_status(CURRENCY_RANGE_START + 99, CurrencyStatus::Frozen),
        Err(StoreError::UnknownLedger(CURRENCY_RANGE_START + 99))
    );
    assert_eq!(count(&config, "currency_issuer"), 3);
}

/// The duplicate-ledger refusal has the same typed verdict in both
/// stores, and Postgres writes no currency row on refusal.
#[test]
#[ignore = "needs a Postgres server: run scripts/test-postgres-store.sh"]
fn duplicate_currency_ledger_refusal_matches_the_in_memory_store() {
    let config = fresh_database("pg_store_duplicate_currency_ledger");
    let mut pg = open(&config);
    let mut memory = InMemoryStore::new();
    let ledger_id = CURRENCY_RANGE_START;
    let allocation = Allocation {
        ledger_id,
        kind: LedgerKind::Currency,
        owner_ref: "currency-a".to_owned(),
    };
    pg.insert_allocation(allocation.clone()).unwrap();
    memory.insert_allocation(allocation).unwrap();

    let currency = |currency_id: &str, issuer_id: &str, symbol: &str| CurrencyRecord {
        ledger_id,
        currency_id: currency_id.to_owned(),
        name: format!("{symbol} token"),
        symbol: symbol.to_owned(),
        scale: 2,
        issuer_id: issuer_id.to_owned(),
        supply_policy: SupplyPolicy {
            mintable: true,
            cap: None,
            policy_uri: None,
        },
        status: CurrencyStatus::Active,
        graph_object_id: Some(format!("graph-{currency_id}")),
    };
    let first = currency("currency-a", "issuer-a", "AAA");
    assert_eq!(
        pg.insert_currency(first.clone()),
        memory.insert_currency(first)
    );
    let second = currency("currency-b", "issuer-b", "BBB");
    let pg_result = pg.insert_currency(second.clone());
    let memory_result = memory.insert_currency(second);
    assert_eq!(pg_result, memory_result);
    assert_eq!(
        pg_result,
        Err(StoreError::DuplicateCurrencyLedger(ledger_id))
    );

    // The schema remains the independent oracle: bypassing PostgresStore's
    // preflight still hits currency.ledger_id's primary-key constraint.
    let sql_ledger_id = i64::from(ledger_id);
    let sql_error = connect(&config)
        .execute(
            "INSERT INTO currency (ledger_id, currency_id, name, symbol, scale, issuer_id) \
             VALUES ($1, $2, $3, $4, $5, $6)",
            &[
                &sql_ledger_id,
                &"currency-sql",
                &"SQL token",
                &"SQL",
                &2_i16,
                &"issuer-sql",
            ],
        )
        .unwrap_err();
    assert_eq!(sql_error.code().map(|code| code.code()), Some("23505"));
    assert_eq!(count(&config, "currency"), 1);
    assert_eq!(
        pg.currency_by_ledger(ledger_id)
            .map(|row| row.currency_id.as_str()),
        Some("currency-a")
    );
    assert!(pg.currency_by_id("currency-b").is_none());
}

/// The store's allocations and the SQL `allocate_ledger` function
/// never hand out the same id, whichever allocates first.
#[test]
#[ignore = "needs a Postgres server: run scripts/test-postgres-store.sh"]
fn sql_allocator_and_store_never_collide() {
    let config = fresh_database("pg_store_sequences");
    let mut sql = connect(&config);
    let mut allocator = Allocator::new(open(&config));

    let first = allocator.allocate(LedgerKind::Currency, "store-1").unwrap();
    assert_eq!(first, CURRENCY_RANGE_START);
    let after: i64 = sql
        .query_one("SELECT allocate_ledger('currency', 'sql-1')", &[])
        .unwrap()
        .get(0);
    assert_eq!(after, i64::from(first) + 1);

    let system = allocator.allocate(LedgerKind::System, "fees").unwrap();
    let tenancy: i64 = sql
        .query_one("SELECT allocate_ledger('tenancy', 'tenant-1')", &[])
        .unwrap()
        .get(0);
    assert_eq!(system, 1);
    assert_eq!(tenancy, 2);

    // The SQL side allocated behind this store's back, so its view is
    // stale: the next store allocation picks an id Postgres already
    // holds, which Postgres refuses and the view does not record.
    let stale = allocator.allocate(LedgerKind::Currency, "store-2");
    assert!(
        matches!(
            stale,
            Err(id_currency_registry::AllocError::Store(
                StoreError::Backend(_)
            ))
        ),
        "{stale:?}"
    );
    assert_eq!(
        allocator.store().highest_in_range(LedgerKind::Currency),
        Some(first)
    );

    // Reopened, the store sees the SQL allocations and continues
    // after them; the sequence then continues after the store.
    let client = allocator.into_store().into_client();
    let mut allocator = Allocator::new(PostgresStore::open(client).unwrap());
    let next = allocator.allocate(LedgerKind::Currency, "store-3").unwrap();
    assert_eq!(i64::from(next), after + 1);
    let next_system = allocator.allocate(LedgerKind::Tenancy, "tenant-2").unwrap();
    assert_eq!(i64::from(next_system), tenancy + 1);
    let sql_next: i64 = sql
        .query_one("SELECT allocate_ledger('currency', 'sql-2')", &[])
        .unwrap()
        .get(0);
    assert_eq!(sql_next, i64::from(next) + 1);
}
