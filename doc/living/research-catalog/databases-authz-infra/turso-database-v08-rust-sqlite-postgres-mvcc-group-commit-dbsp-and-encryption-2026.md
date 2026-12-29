---
title: "Turso Database v0.8 (2026): Rust SQLite + Experimental Postgres, MVCC Group Commit, DBSP, Tantivy FTS & Encryption"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "turso"
  - "sqlite"
  - "postgres"
  - "mvcc"
  - "dbsp"
  - "rust"
  - "wasm"
---

# Turso Database v0.8 (2026): Rust SQLite + Experimental Postgres, MVCC Group Commit, DBSP, Tantivy FTS & Encryption

## Executive Summary

**Turso Database** (`tursodatabase/turso`, formerly Limbo) has matured into a production-deployed, in-process Rust SQL database and virtual machine (VDBE) that tracks **SQLite `3.50.4`** compatibility (SQL dialect, file format, and C API) while adding **experimental PostgreSQL SQL dialect and wire-protocol compatibility**, **`BEGIN CONCURRENT` MVCC with `v0.8` group commit**, **DBSP incremental view maintenance**, **Tantivy full-text search**, dense vectors (`vector32`/`vector64`), **`.tshm` multi-process WAL coordination**, **`io_uring`** async I/O on Linux, built-in **MCP server mode (`tursodb --mcp`)**, and **encryption at rest** ([tursodatabase/turso](https://github.com/tursodatabase/turso), [Turso Manual](https://github.com/tursodatabase/turso/blob/main/docs/manual.md), [Sauna 2M Databases Case Study, Nov 2026](https://turso.tech/blog/2-million-databases-and-counting-the-architecture-behind-saunas-ai-teammate)).

On the managed cloud side, Turso **removed active database limits on every paid plan in May 2026**, unlocking database-per-tenant/agent architectures at multi-million-database scale (e.g., Sauna running 2M+ databases) ([Sauna Case Study](https://turso.tech/blog/2-million-databases-and-counting-the-architecture-behind-saunas-ai-teammate)). This note extends our earlier [Turso/Limbo & Cloudflare D1 Read Replication](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md) and [`rqlite` v10.10.2 vs. Turso MVCC](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md) notes.

## Architecture & Feature Matrix (Late 2026)

| Capability                     | Implementation in `tursodatabase/turso`                                                                                                                                                                                                                              | Status & Caveats                                                                                                                                               |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Multi-Dialect VDBE**         | Compiles SQLite (`3.50.4`) and experimental **Postgres** dialect/wire protocol onto one Rust bytecode VM ([tursodatabase/turso](https://github.com/tursodatabase/turso))                                                                                             | Positions Turso as an embeddable "LLVM of databases" across Rust, Go, JS (`@tursodatabase/database`), Python (`pyturso`), Java/JDBC, .NET, and **WebAssembly** |
| **MVCC & `v0.8` Group Commit** | `BEGIN CONCURRENT` assigns logical timestamps + read/write sets without upfront locks; `v0.8` amortizes one `fsync` across batched commits ([Sauna Case Study](https://turso.tech/blog/2-million-databases-and-counting-the-architecture-behind-saunas-ai-teammate)) | Default mode remains single-writer (`SQLITE_BUSY` on concurrent writes); MVCC unlocks multi-writer throughput                                                  |
| **Incremental Views & Search** | **DBSP** incremental view maintenance & query subscriptions; **Tantivy** FTS; **`vector32`** (4B/dim) & **`vector64`** (8B/dim) exact vector search                                                                                                                  | Unifies relational, reactive query subscriptions, FTS, and embeddings inside one embedded file                                                                 |
| **Encryption at Rest**         | `experimental-encryption` flag with 32-byte hex key protecting DB storage, WAL, and MVCC logical logs ([Turso Manual](https://github.com/tursodatabase/turso/blob/main/docs/manual.md))                                                                              | **Caveats**: sync encryption not yet supported; external restore hooks reject built-in encrypted DBs; zero-byte initialization must be serialized              |
| **SQLite Compatibility Gaps**  | Documented in [Turso Manual](https://github.com/tursodatabase/turso/blob/main/docs/manual.md)                                                                                                                                                                        | **Not yet supported** in core manual: triggers, views, savepoints, `VACUUM`, non-UTF-8 encodings (`#5164`), and guaranteed identical query ordering (`#2964`)  |

## Failure Modes & Operational Guardrails

- **Encryption + Sync Mismatch**: Built-in local encryption (`experimental-encryption`) does **not** currently cover Turso remote sync; apps needing end-to-end encrypted cloud sync must encrypt payload columns at the application layer or pair with Willow/Subduction.
- **SQLite Drop-In Audit**: Migrating an existing SQLite schema that relies on `TRIGGER`s, `SAVEPOINT`s, or `VACUUM` will fail until those features land; check `docs/manual.md` before swapping `rusqlite` for `turso`.

## Concrete Relevance to `id`, `Launchpad`, `Super`, and `Fleet`

- **`id` & `Launchpad` Local-First Storage**: `cargo add turso` (plus Wasm support) gives Rust + browser clients a single pure-Rust SQLite-compatible engine with `BEGIN CONCURRENT` MVCC, Tantivy FTS, and DBSP reactive views—without C SQLite FFI headaches (see [Turso v0.8 MVCC, DBSP & Encryption Eval Starter](./turso-v08-mvcc-dbsp-and-encryption-eval-for-id-and-launchpad-starter.md)).
- **Database-Per-Tenant Agent State**: With Turso's May 2026 removal of per-database limits, spinning up isolated per-workspace or per-agent SQLite DBs becomes economically viable alongside Cloudflare Durable Objects SQLite.

## References

- [tursodatabase/turso Repository on GitHub](https://github.com/tursodatabase/turso)
- [Turso Database Manual (`docs/manual.md`)](https://github.com/tursodatabase/turso/blob/main/docs/manual.md)
- [2 Million Databases and Counting: Sauna's Architecture on Turso (Nov 2, 2026)](https://turso.tech/blog/2-million-databases-and-counting-the-architecture-behind-saunas-ai-teammate)
