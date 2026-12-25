---
slug: turso-database-formerly-limbo-rust-sqlite-rewrite-2025-2026-io-uring-mvcc-begin-concurrent-tantivy-fts-dbsp-and-sync-2026
title: "Turso Database (Formerly Limbo, MIT Rust SQLite Rewrite, 2025–2026): io_uring Async Core, Experimental MVCC (BEGIN CONCURRENT), Built-In Vector/Tantivy FTS, DBSP IVM, DST/Antithesis & @tursodatabase/sync"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - turso-rust-sqlite-mvcc-and-sync-vs-rusqlite-for-id-and-launchpad.md
  - cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md
---

# `Turso` Database (Formerly `Limbo`, MIT Rust SQLite Rewrite, 2025–2026): `io_uring` Async Core, Experimental `MVCC` (`BEGIN CONCURRENT`), Built-In Vector/`Tantivy` FTS, `DBSP` IVM, DST/Antithesis & `@tursodatabase/sync`

## Summary

Originally codenamed **`Limbo`** (Dec 2024) and now developed under **`tursodatabase/turso`** (MIT license), the **`Turso` Database Engine** is a ground-up **pure-Rust, async-first (`io_uring` + Wasm) rewrite of SQLite** compatible with SQLite's file format and SQL dialect—verified continuously with public **Deterministic Simulation Testing (DST)**, **Antithesis** hypervisor testing, and SQLite bytecode-equivalence fuzzing. By mid-2026, it ships built-in approximate vector search, **`tantivy` full-text search**, **CDC**, async page-level local-first sync (**`@tursodatabase/sync`**), and experimental **`MVCC` (`BEGIN CONCURRENT`)**, encryption-at-rest, and **`DBSP` incremental view maintenance**.

## Architecture & Evolution

- **Clearing Up the 3-Way Naming (`libSQL` vs. `Turso` Engine vs. `Turso Cloud`)**:
  - **`libSQL`**: Production C fork of SQLite currently powering managed **Turso Cloud**.
  - **`Turso` (`tursodatabase/turso`, formerly `Limbo`)**: MIT-licensed pure-Rust rewrite designed from day one for non-blocking `sqlite3_step` async I/O (`io_uring` on Linux) and first-class WebAssembly.
  - **`@tursodatabase/sync`**: Newer async page-level sync protocol replacing legacy `libSQL` embedded replicas with faster bootstrap and lower bandwidth for local-first apps.
- **Beyond Classic Single-Writer SQLite**:
  - Experimental **`MVCC` (`BEGIN CONCURRENT`)** lifts SQLite's single-writer lock for non-conflicting transactions.
  - Native vector search, **`tantivy`** FTS, and **CDC** ship without loading external C shared-library extensions; experimental **`DBSP`** enables incremental view maintenance.

## Design Trade-Offs & Failure Modes

- **Genuine Beta Status**: As of mid-2026, `MVCC` still has edge-case limitations, encryption-at-rest and `DBSP` are experimental, and implicit query result ordering may differ from C SQLite—use `ORDER BY` explicitly and keep mission-critical production workloads on battle-tested C `SQLite`/`libSQL` until `Turso` Rust hits GA.

## Cross-Platform, Wasm & Android Implications

- Pure-Rust MIT crate with zero C-amalgamation toolchain headaches—compiles cleanly to Linux (`io_uring`), macOS, Windows, Android, and `wasm32` browsers.

## Concrete Relevance to `developing-today/code`

- **Local-First Embedded SQL Engine**: Benchmark **[`Turso` Rust (`MVCC` + `@tursodatabase/sync`) vs. `rusqlite` for `id` & `Launchpad`](turso-rust-sqlite-mvcc-and-sync-vs-rusqlite-for-id-and-launchpad.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Limbo` -> `tursodatabase/turso` MIT Rust SQLite rewrite, `io_uring` async core, Wasm-first design, public DST + Antithesis hypervisor + SQLite bytecode fuzzing, built-in vector search, `tantivy` FTS, CDC, `@tursodatabase/sync`, and experimental `MVCC` (`BEGIN CONCURRENT`), encryption-at-rest, and `DBSP` IVM are verified directly from `turso.tech/blog` and `dev.to` (Jun 21, 2026).
- **Vendor Benchmark Attribution**: The `506ns` vs. `620ns` (`20%` faster) `SELECT * FROM users LIMIT 1` M2 benchmark is Turso's microbenchmark from Dec 2024; re-benchmark full join/write workloads before migrating.

## Primary Citations

- [Turso Blog — Introducing `Limbo` (`tursodatabase/turso`): Pure-Rust Async `io_uring` SQLite Rewrite (Dec 10, 2024)](https://turso.tech/blog/introducing-limbo-a-complete-rewrite-of-sqlite-in-rust)
- [Turso Blog — Going All-In on the Rust SQLite Rewrite (`DST` & `Antithesis`, Jan 21, 2025)](https://turso.tech/blog/we-will-rewrite-sqlite-and-we-are-going-all-in)
- [DEV Community — `Turso` Rust SQLite Setup, Naming (`libSQL` vs. `Turso`), `MVCC`, `tantivy`, `DBSP` & `@tursodatabase/sync` (Jun 21, 2026)](https://dev.to/arshtechpro/turso-a-rust-rewrite-of-sqlite-setup-guide-and-whether-its-worth-your-time-16lk)
