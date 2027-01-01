---
title: "Turso v0.8 MVCC, DBSP Reactive Views & Encryption Evaluation for `id` and `Launchpad` (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# Turso v0.8 MVCC, DBSP Reactive Views & Encryption Evaluation for `id` and `Launchpad` (Starter)

> **Status**: `r1` starter draft seeded from [Turso Database v0.8 (2026)](./turso-database-v08-rust-sqlite-postgres-mvcc-group-commit-dbsp-and-encryption-2026.md).

## Goal

Evaluate replacing or complementing `rusqlite` in `id` and `Launchpad` with pure-Rust **`turso`** (`BEGIN CONCURRENT` MVCC + `v0.8` group commit, Tantivy FTS, DBSP incremental views, and Wasm target), while verifying compatibility against Turso's current SQLite gaps (no triggers, views, savepoints, or `VACUUM`).

## Open Design Questions

- Benchmark `BEGIN CONCURRENT` group commit throughput on Linux `io_uring` vs. WAL-mode SQLite.
- Verify application-layer payload encryption strategy since `experimental-encryption` does not yet cover remote sync.
