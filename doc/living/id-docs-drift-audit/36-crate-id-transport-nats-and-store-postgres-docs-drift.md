# ID Docs Drift Audit -- Slice 36: Crates `id-transport-nats` and `id-store-postgres` Docs and Book Contract

- **Snapshot commit**: `4de1626b2c3146453f5c253e2395598c1c0978ec`
- **Generated (UTC)**: `2026-12-29T02:54:00Z`
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

## Coverage Statement

- **Audited docs**:
  - `pkgs/id/crates/id-transport-nats/src/lib.rs:1-60` (crate module docs)
  - `pkgs/id/crates/id-transport-nats/Cargo.toml:1-12`
  - `pkgs/id/crates/id-store-postgres/src/lib.rs:1-30` (crate module docs)
  - `pkgs/id/crates/id-store-postgres/Cargo.toml:1-12`
  - `pkgs/id/book/concepts/architecture.md:7,42,50`
  - `pkgs/id/book/development/layout.md:45,57`
  - `pkgs/id/book/getting-started/shape.md:13`
  - `pkgs/id/book/library/crates.md:5,13,29,87`
  - `pkgs/id/book/library/data-crates.md:17`
  - `pkgs/id/book/library/facade.md:100,115`
  - `pkgs/id/book/research/research-transports.md:13,103`
- **Claims extracted**: `11`
- **Verdicts**: `7` holds | `4` drifted | `0` unverifiable

## Behavioural and Contract Claims

| ID | Doc `file:line` | Claim Summary | Code Evidence (`file:line`) | Verdict | Disposition |
| --- | --- | --- | --- | --- | --- |
| `NP-01` | `pkgs/id/book/library/crates.md:5` | Claims workspace has `38` members (`id` root + `32` crates under `pkgs/id/crates/`), `37` sub-members, and `8` sub-members with `0` `pub mod` items; omits `id-store-postgres` from the chapter index. | `pkgs/id/Cargo.toml:23-62` has **38** `workspace.members` entries (**33** crates under `pkgs/id/crates/`, incl. `crates/id-store-postgres` at line `30`, plus `firmware` and 4 `examples/flock-*`) = **39** packages including root `.`; `id-store-postgres/src/lib.rs` declares `0` `pub mod` items (making `9` sub-members with `0` `pub mod` items). Note `architecture.md:7` and `foundations.md:61` already record 39 packages / 33 crates. | **drifted** | Fix doc (`pkgs/id/book/library/crates.md:5` and add `id-store-postgres` crate entry) |
| `NP-02` | `pkgs/id/book/library/crates.md:13,29`; `data-crates.md:17` | Claims `id-core` has `19` production dependents across the workspace, omitting `id-store-postgres`. | `pkgs/id/Cargo.toml:139` (root `id`) plus `19` crates under `pkgs/id/crates/*/Cargo.toml` (including `pkgs/id/crates/id-store-postgres/Cargo.toml:10`) = **20** workspace production dependents on `id-core`. | **drifted** | Fix doc (`crates.md:13,29` and `data-crates.md:17`) |
| `NP-03` | `pkgs/id/book/getting-started/shape.md:13` | Lists workspace non-default members starting with `id-wire, id-pcap, the three shell crates...`, omitting `id-store-postgres`. | `pkgs/id/Cargo.toml:30` includes `crates/id-store-postgres` in `members`, and `default-members` (`69-95`) excludes it. | **drifted** | Fix doc (`pkgs/id/book/getting-started/shape.md:13`) |
| `NP-04` | `pkgs/id/book/library/crates.md:87` | Claims `id-transport-nats` has `Dependents: none; it is a default member`. | `pkgs/id/Cargo.toml:87` confirms it is a default member and has `0` *production* dependents, but `pkgs/id/Cargo.toml:300` lists `id-transport-nats = { path = "crates/id-transport-nats" }` in root `id` `[dev-dependencies]`. | **drifted** | Fix doc (clarify "Production dependents: none; dev-dependency of root `id`") |
| `NP-05` | `pkgs/id/book/concepts/architecture.md:50`; `layout.md:45`; `id-store-postgres/src/lib.rs:1-7` | `id-store-postgres` declares the opt-in `PostgresProfile`, `TXN_MULTI_RECORD`, and `TXN_WHOLE_DATABASE` over `id-core` without a Postgres client dependency. | `pkgs/id/crates/id-store-postgres/Cargo.toml:9-10` depends only on `id-core`; `src/lib.rs:15,17,21` export `TXN_MULTI_RECORD`, `TXN_WHOLE_DATABASE`, and `PostgresProfile`; `src/lib.rs:48-49` sets `durable: false, atomic_commit: true`. | **holds** | None |
| `NP-06` | `pkgs/id/book/library/facade.md:100,115` | Root `id` enables `id-store-postgres` only behind optional feature `postgres-profile = ["dep:id-store-postgres"]`, gating `tests/postgres_conformance.rs`, and does not re-export it at `id::` paths. | `pkgs/id/Cargo.toml:132,148,377` confirm `postgres-profile`, optional `id-store-postgres`, and `required-features = ["postgres-profile"]`. | **holds** | None |
| `NP-07` | `pkgs/id/book/library/crates.md:87`; `research-transports.md:13,103`; `id-transport-nats/src/lib.rs:4-10` | `id-transport-nats` is an in-memory contract proof implementing `MessageStreamPort` with `0` `pub mod` items, linking no NATS client and depending only on `id-core`. | `pkgs/id/crates/id-transport-nats/Cargo.toml:9-10` depends only on `id-core`; `src/lib.rs` declares `0` `pub mod` items and implements `Port` (`349`) and `MessageStreamPort` (`355`) for `NatsStream`. | **holds** | None |
| `NP-08` | `pkgs/id/book/library/crates.md:87` | `id-transport-nats` crate root exports `NatsStream`, `StreamConfig`, and `StorageType`. | `pkgs/id/crates/id-transport-nats/src/lib.rs:79,90,142` export `StorageType`, `StreamConfig`, and `NatsStream` (plus constants `DEFAULT_DUPLICATE_WINDOW_MS = 120_000` at `71` and `DEFAULT_MAX_MSG_SIZE = 1_048_576` at `74`). | **holds** | None |
| `NP-09` | `pkgs/id/crates/id-transport-nats/src/lib.rs:33-40` | Default duplicate window is 2 minutes (`120_000` ms); setting `duplicate_window_ms = 0` stops advertising `CapabilityId::IDEMPOTENT_APPEND`. | `DEFAULT_DUPLICATE_WINDOW_MS = 120_000` at `src/lib.rs:71`; `CapabilityId::IDEMPOTENT_APPEND` is conditionally pushed at `src/lib.rs:165` only when duplicate window is non-zero. | **holds** | None |
| `NP-10` | `pkgs/id/crates/id-transport-nats/src/lib.rs:50-56` | `PortDescriptor` declares `durable` only when `storage == StorageType::File`; `NatsStream::restart` models file vs memory restart semantics. | `durable: config.storage == StorageType::File` at `src/lib.rs:176`; `pub fn restart(&mut self)` at `src/lib.rs:264`. | **holds** | None |
| `NP-11` | `pkgs/id/crates/id-transport-nats/src/lib.rs:57-59` | Default `max_msg_size` is 1 MiB (`1_048_576` bytes); oversized payloads are refused with `PortError::LimitExceeded`. | `DEFAULT_MAX_MSG_SIZE = 1_048_576` at `src/lib.rs:74`; enforced in `MessageStreamPort::append` (`src/lib.rs:356`). | **holds** | None |

## Re-runnable Verification Method

- `grep -c 'crates/' pkgs/id/Cargo.toml`
- `grep -rn 'id-core' pkgs/id/Cargo.toml pkgs/id/crates/*/Cargo.toml`
- `cargo test -p id-transport-nats`
- `cargo test -p id-store-postgres`
- `cargo test -p id --features postgres-profile --test postgres_conformance`
- `python3 scripts/docs-check/check_books.py --book id --strict-no-baseline`
