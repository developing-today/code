---
slug: turso-rust-mvcc-sqlite-concurrent-writes-cmu-2026
title: "Turso (Clean-Room Rust SQLite Rewrite, Nov 2026 CMU Talk): PRAGMA journal_mode = 'mvcc', Async-First Engine & AgentFS"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - turso-rust-mvcc-vs-sqlite-wal-for-id-local-first.md
  - ../crosscutting/latency-ladder.md
---

# `Turso` (Clean-Room Rust SQLite Rewrite, Nov 2026 CMU Talk): `PRAGMA journal_mode = 'mvcc'`, Async-First Engine & `AgentFS`

## Summary

By November 2026, **Turso** shifted `libSQL` (its C SQLite fork) to security-fixes-only and made its clean-room **Rust SQLite rewrite** (`tursodatabase/turso`, formerly **`Limbo`**) the company's primary engine—delivering bidirectional SQLite file-format compatibility, an **async-first non-blocking `step()` API**, **`PRAGMA journal_mode = 'mvcc'`** concurrent writes, push/pull edge sync, **`AgentFS`**, and an active **Postgres compatibility layer** (with RLS, powering Supabase's planned "Supabase Spark").

## Architecture & Evolution

- **How `Turso` MVCC Works on the SQLite File Format (Mikael Francoeur, CMU DB Group, Nov 21, 2026)**:
  - Switching via `PRAGMA journal_mode = 'mvcc'` flips **two version bytes** in the SQLite header so stock SQLite safely refuses the file until checkpointed back (a constant-time header flip after checkpointing returns it to a standard SQLite file).
  - Isolation relaxes from serializable to **snapshot isolation** (concurrent writers succeed unless colliding on the same row).
  - Writers append to a separate logical redo log (`*.db-log`) + in-memory **`MvStore`** (row ID -> vector of full row versions with begin/end timestamps); **`MvccCursor`** decorates the ordinary SQLite B-tree cursor to merge in-memory versions with on-disk pages, and incremental GC runs on the commit path.
- **Async-First Runtime & `AgentFS` (2026)**:
  - `step()` returns a row, `I/O pending`, `lock-busy`, or `yield`—never blocking user threads and compiling cleanly to **Wasm** and embedded mobile/edge runtimes (embedded local replicas achieve **sub-millisecond reads**).
  - **`AgentFS`** (alpha early 2026) sandboxes AI agent filesystem mutations inside a SQLite-backed database instead of touching the host OS filesystem.

## Design Trade-Offs & Failure Modes

- **Three Candid MVCC Limitations (Nov 2026 CMU Talk)**:
  1. **Brief Global Checkpoint Lock**: Checkpointing currently holds a global exclusive lock for a few milliseconds (fuzzy checkpointing is in development).
  2. **No Disk Spill for `MvStore`**: Row versions live purely in memory (as full rows, not deltas, including large BLOBs inline)—straining huge single transactions like indexing million-row tables.
  3. **Production Maturity**: Still maturing compared to battle-tested C SQLite WAL for heavy multi-GB single-transaction writes.

## Cross-Platform, Wasm & Android Implications

- Pure Rust, async-first, and Wasm-native—ideal for embedding in desktop, Android, browser Wasm, Cloudflare Workers, and AI agent sandboxes.

## Concrete Relevance to `developing-today/code`

- **Local-First Storage & Sandboxing (`id`, `super`, Cloudflare)**: Benchmark **[`Turso` Rust MVCC vs. `SQLite WAL` and evaluate `AgentFS`](turso-rust-mvcc-vs-sqlite-wal-for-id-local-first.md)** for concurrent local writes and safe agent sandboxing.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `libSQL` security-fixes-only status, clean-room Rust rewrite (`tursodatabase/turso`, formerly `Limbo`), async-first `step()` design, `PRAGMA journal_mode = 'mvcc'` (snapshot isolation, `*.db-log`, in-memory `MvStore` full row versions, `MvccCursor` decorator, 2-byte header guard, 3 listed limitations: global checkpoint lock, full-row versions, no disk spill), Postgres compatibility layer (RLS + Supabase Spark), `AgentFS` alpha, and 15 agent-written commits speeding `SELECT 1` by 2.4x are verified from `sparsenotes.com` (Nov 21, 2026 CMU talk notes), `javacodegeeks.com` (May 11, 2026), and `medium.com` (Feb 25, 2026).

## Primary Citations

- [CMU Database Group Talk Notes — `Turso`: Concurrent Writes (`MVCC`) on the SQLite File Format (Mikael Francoeur, Nov 21, 2026)](https://sparsenotes.com/posts/2026/11/turso-mvcc-sqlite-compatible-rdbms-mikael-francoeur/)
- [JavaCodeGeeks — SQLite in 2026: `Turso`/`Limbo`, `sqlite-vec`, `LiteFS` & `rqlite` (May 11, 2026)](https://www.javacodegeeks.com/2026/05/sqlite-in-2026-why-serious-apps-are-choosing-it-over-postgres.html)
- [Serverless Databases in 2026 — `Turso` Embedded Replicas, `AgentFS`, `Neon` & `PlanetScale` (Feb 25, 2026)](https://medium.com/better-dev-nextjs-react/serverless-databases-in-2026-neon-vs-turso-vs-planetscale-the-real-story-513d951dcc9e)
