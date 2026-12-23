# id-currency-registry

Currency control-plane registry — slices **F1** (registry + allocator,
issue **#2317**), **F2** (deterministic account factory, issue **#2318**),
and **G1** (refundable-grants registry + pending-transfer service, issue
**#2294**) of the currency control-plane design (#2062,
`doc/2026-10-29T12-42-21Z_design_currency_control_plane`). It unblocks F4
(reconciliation + supply audit).

TigerBeetle's `ledger` is a bare non-zero `u32` with no metadata.
This crate is the authority for which u32 means what.

## What is here

- `migrations/0001_currency_registry.up.sql` & `0001_currency_registry.down.sql`
  (exported as `MIGRATION_0001_UP` / `MIGRATION_0001_DOWN`) — the core Postgres
  schema:
  - `ledger_allocation` — the u32 allocator's ledger (design §2.1),
    with the ratified range split as a check constraint
    (`1..=0x000F_FFFF` tenancy/system via `SYSTEM_RANGE_END`,
    `0x0010_0000..=u32::MAX` currencies via `CURRENCY_RANGE_START` and
    `LEDGER_ID_MAX`), the `allocate_ledger(kind, owner_ref)` function over
    monotonic sequences (`LedgerKind::{Currency, System, Tenancy}`), and a
    trigger that refuses deletes — ledger ids are **never recycled**
    (design §6).
  - `currency` — the currency record (§2.2): `currency_id` globally
    unique, `(issuer_id, symbol)` unique (symbol is per-issuer,
    §2.3), `graph_object_id` linkage to the signed canonical record
    (§2.4).
  - `currency_issuer` — issuer/minter grants, drafted from §4.2.
  - `account` — the index of deterministic factory accounts, drafted from §3.
- `migrations/0002_grants.up.sql` & `0002_grants.down.sql` (exported as
  `MIGRATION_0002_UP` / `MIGRATION_0002_DOWN`) — the refundable-grants schema
  (slice G1, #2294): creates the `grant_record` table plus the
  `grant_record_live_key_hash`, `grant_record_user`, and
  `grant_record_pending_window` indexes.
- `src/allocator.rs`, `src/registry.rs`, `src/store.rs` — the allocator and
  registry semantics over a `Store` seam (`Allocator`, `Registry`,
  `InMemoryStore`, `CurrencyRegistrySnapshot`), enforcing the same constraints
  in memory so behaviour is testable without a database. Production writes go
  through the gateway's signed path (design §2.5); this crate states the
  registry rules that path must enforce.
- `src/factory.rs` — slice F2 deterministic account factory (#2318):
  `Factory`, `AccountCluster`, `CurrencyAccounts`, `AccountSpec`,
  `AccountFlags`, `CreateOutcome`, `derive_account_id`, `account_spec`,
  `ACCOUNT_DOMAIN_SEP`, and `PLATFORM_OWNER_ID`.
- `src/grants.rs` — slice G1 refundable-grants service (#2294):
  `GrantService`, `GrantStore`, `InMemoryGrantStore`, `PendingLedger`,
  `StubLedger`, `Grant`, `GrantState`, `GrantConfig`, `RegisterGrant`,
  `PendingTransferSpec`, `ClawbackTransferSpec`, `steam_key_hash`,
  `steam_key_hash_u64`, `GRANT_TRANSFER_CODE`, `CLAWBACK_TRANSFER_CODE`, and
  `DEFAULT_TIMEOUT_SLACK_SECONDS`.
- `src/postgres.rs` (feature `postgres`) — `PostgresStore`, the
  same `Store` seam written through to the migration `0001` tables and
  loaded back on open (#10070 item 1). It vets each write with the
  in-memory store's rules first, so refusals match, and assumes it
  is the single writer to its database.

## Decisions applied

From the ledger item `currency-registry-decisions-2317` (answered
2026-11-16, recorded on issue #2317):

1. Registry store: **Postgres**.
2. Ledger u32: **bigint + `0..4294967295` check**; the design §6
   range split is ratified.
3. `currency_id` **globally unique**; `symbol` unique **per issuer**.
4. The `currency_issuer` / `account` columns the design does not
   tabulate are **fleet-drafted** from design §2.1–2.2, §2.4, §3
   and §4.2 — they land here for ratification.

## Verify

```sh
cargo test -p id-currency-registry
scripts/test-migration.sh       # needs initdb/pg_ctl/psql on PATH
scripts/test-postgres-store.sh  # needs initdb/pg_ctl on PATH
```

`cargo test -p id-currency-registry` runs the offline acceptance and B93 oracle
suites (`acceptance`, `factory_acceptance`, `grants_acceptance`,
`b93_allocator_oracle`, `b93_factory_oracle`, `b93_grants_oracle`,
`b93_registry_oracle`, and `b93_store_oracle`) without requiring Postgres.
`scripts/test-postgres-store.sh` boots a temporary Postgres instance, sets
`ID_CURRENCY_REGISTRY_PG`, and runs
`cargo test -p id-currency-registry --features postgres --test postgres_store -- --ignored`.
