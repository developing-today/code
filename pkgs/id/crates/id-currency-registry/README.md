# id-currency-registry

Currency control-plane registry — slice **F1** of the currency
control-plane design (#2062,
`doc/2026-10-29T12-42-21Z_design_currency_control_plane`), filed as
issue **#2317**. It unblocks F2 (account factory) and F4
(reconciliation + supply audit).

TigerBeetle's `ledger` is a bare non-zero `u32` with no metadata.
This crate is the authority for which u32 means what.

## What is here

- `migrations/0001_currency_registry.up.sql` / `0001_currency_registry.down.sql`
  (`MIGRATION_0001_UP` / `MIGRATION_0001_DOWN`) — the Postgres schema:
  - `ledger_allocation` — the u32 allocator's ledger (design §2.1),
    with the ratified range split as a check constraint
    (`1..=0xFFFFF` tenancy/system, `0x100000..` currencies), the
    `allocate_ledger(kind, owner_ref)` function over monotonic
    sequences, and a trigger that refuses deletes — ledger ids are
    **never recycled** (design §6).
  - `currency` — the currency record (§2.2): `currency_id` globally
    unique, `(issuer_id, symbol)` unique (symbol is per-issuer,
    §2.3), `graph_object_id` linkage to the signed canonical record
    (§2.4).
  - `currency_issuer` — issuer/minter grants, drafted from §4.2.
  - `account` — the index of deterministic factory accounts,
    drafted from §3 (derivation itself is implemented in
    `src/factory.rs`, slice F2, issue #2318).
- `migrations/0002_grants.up.sql` / `0002_grants.down.sql`
  (`MIGRATION_0002_UP` / `MIGRATION_0002_DOWN`, slice G1, #2294) —
  the `grant_record` table for refundable pending-transfer grants
  (states `pending`, `posted`, `voided`, `expired`,
  `clawback_pending`, `clawback_settled`, `debt`; `correction_of`
  lineage; partial unique index `grant_record_live_key_hash`
  enforcing at most one live non-voided grant per `steam_key_hash`, plus
  `grant_record_user` on `(user_id, id)` and partial index
  `grant_record_pending_window` on `(window_ends_at)` where `state = 'pending'`).
- `src/` — six public modules: `allocator`, `registry`, and `store`
  (the `Store` seam and in-memory store enforcing registry
  constraints without a database; production writes go through the
  gateway's signed path, design §2.5), `factory` (slice F2, #2318:
  BLAKE3 `derive_account_id`, idempotent `Factory::ensure_account` /
  `ensure_currency_accounts`, and `factory::transfer_code` submodule),
  `grants` (slice G1, #2294: `Grant`, `GrantConfig`, `GrantService`,
  `GrantState`, `GrantStore`, `InMemoryGrantStore`, `PendingLedger`,
  `StubLedger`, and `steam_key_hash`), and feature-gated `postgres`.
  The crate root also exports `LedgerKind`, `SYSTEM_RANGE_END`,
  `CURRENCY_RANGE_START`, and `LEDGER_ID_MAX`.
- `src/postgres.rs` (feature `postgres`) — `PostgresStore`, the
  same seam written through to the migration `0001` tables and
  loaded back on open (#10070 item 1). It vets each write with the
  in-memory store's rules first, so refusals match, and assumes it
  is the single writer to its database.
- `tests/` — thirty integration test suites covering acceptance,
  contract, oracle, regression/scale, offline-replay guard, and Postgres
  verification:
  - Acceptance suites: `tests/acceptance.rs` (slice F1, #2317),
    `tests/factory_acceptance.rs` (slice F2, #2318),
    `tests/grants_acceptance.rs` (slice G1, #2294), and
    `tests/postgres_store.rs` (feature `postgres`, #10070 item 1).
  - Contract suites: `tests/allocator_contract.rs`,
    `tests/factory_contract.rs`, `tests/grants_contract.rs`,
    `tests/registry_contract.rs`, and `tests/store_contract.rs`.
  - B93 oracle suites: `tests/b93_allocator_oracle.rs`,
    `tests/b93_factory_oracle.rs`, `tests/b93_grants_oracle.rs`,
    `tests/b93_registry_oracle.rs`, and `tests/b93_store_oracle.rs`.
  - Allocator, range-split, standards, and scale regression suites:
    `tests/allocator_0325z.rs`,
    `tests/allocator_bounds_20261229_2307z.rs`,
    `tests/allocator_registry_1013z.rs`,
    `tests/currency_allocator_bounds_1409z.rs`,
    `tests/currency_allocator_contract_1713z.rs`,
    `tests/currency_allocator_kind_1319z.rs`,
    `tests/currency_allocator_ranges_0928z.rs`,
    `tests/currency_allocator_registry_0725z.rs`,
    `tests/currency_cloud_scale_0257z.rs`,
    `tests/currency_registry_0615z.rs`,
    `tests/currency_registry_core_1216z.rs`,
    `tests/currency_standards_1501z.rs`,
    `tests/currency_standards_1723z.rs`, and
    `tests/factory_grants_standards_2210z.rs`.
  - Offline-replay guard suites: `tests/offline_replay_grants_guards.rs`
    and `tests/store_offline_replay.rs`.

## Decisions applied

From the ledger item `currency-registry-decisions-2317` (answered
2026-11-16, recorded on issue #2317):

1. Registry store: **Postgres**.
2. Ledger u32: **bigint + `0..=4294967295` (`BETWEEN 0 AND 4294967295`) check**; the design §6
   range split is ratified.
3. `currency_id` **globally unique**; `symbol` unique **per issuer**.
4. The `currency_issuer` / `account` columns the design does not
   tabulate are **fleet-drafted** from design §2.1–2.2, §2.4, §3
   and §4.2 — they land here for ratification.

## Verify

```sh
cargo test -p id-currency-registry
cargo test -p id-currency-registry --features postgres
scripts/test-migration.sh       # migration 0001; needs initdb/pg_ctl/psql on PATH
scripts/test-postgres-store.sh  # needs initdb/pg_ctl on PATH
```
