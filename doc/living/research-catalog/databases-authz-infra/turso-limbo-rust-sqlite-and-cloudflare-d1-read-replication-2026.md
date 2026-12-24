# Turso Database (ex-Limbo, Rust SQLite) & Cloudflare D1 Global Read Replication (2026)

- **Slug**: `turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [rqlite v9 to v10.10.2 (2025-2026): Raft-Replicated SQLite, CDC & Non-Blocking Snapshots](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [PowerSync (2025-2026): SQLite-First Sync Streams, OPFS & Rust Client](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
  - [Starter: Turso Rust SQLite vs. Cloudflare D1 for id, Launchpad & Fleet Edge State](./turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter.md)

## Executive Summary

Two SQLite-compatible architectures now anchor opposite ends of the **local-first / edge-database** spectrum for `developing-today/code` (`id`, Launchpad, Fleet):

1. **Turso Database (`tursodatabase/turso`, formerly Project Limbo)** — A ground-up **in-process SQLite rewrite in Rust** (tracking SQLite `3.50.4` dialect, file format, and C API) that adds **`BEGIN CONCURRENT` MVCC snapshot isolation**, native Linux **`io_uring`** async I/O, built-in **CDC**, **DBSP incremental view maintenance**, **Tantivy FTS**, **`vector32`/`vector64`** embeddings, encryption at rest, **WebAssembly** + Rust/JS/Python/Go/Java/.NET bindings, and a built-in `tursodb --mcp` server ([Turso GitHub](https://github.com/tursodatabase/turso), [Turso Manual](https://github.com/tursodatabase/turso/blob/main/docs/manual.md), [Turso Alpha Announcement](https://turso.tech/blog/turso-the-next-evolution-of-sqlite)).
2. **Cloudflare D1 with Global Read Replication** — Cloudflare's managed serverless SQLite backed by Durable Objects now supports **global read replicas** across all 6 regions (`ENAM`, `WNAM`, `WEUR`, `EEUR`, `APAC`, `OC`) at **zero additional compute or storage cost** (same `rows_read` / `rows_written` billing), paired with **Sessions API bookmarks** for logical sequential consistency across replicas and horizontal scale-out to **100,000 included databases per Workers Paid account** (up to 1,000,000) ([Cloudflare D1 Read Replication Docs](https://developers.cloudflare.com/d1/best-practices/read-replication/), [Cloudflare D1 Limits](https://developers.cloudflare.com/d1/platform/limits/)).

## Architecture & Trade-Off Comparison (Verified)

| Dimension | Turso Database (`tursodatabase/turso`, Rust) | Cloudflare D1 (Global Read Replication) |
| --- | --- | --- |
| **Execution Model** | In-process Rust VDBE virtual machine (Linux, macOS, Windows, **Wasm**); Linux `io_uring` async I/O | Managed serverless SQLite; each primary and read replica is a separate **Durable Object** |
| **Write Concurrency** | `BEGIN CONCURRENT` MVCC snapshot isolation (logical clock, read/write set validation); schema changes upgrade to exclusive | Single-threaded per primary Durable Object (writes forward from replicas to primary); 1 ms avg query -> <= ~1,000 QPS, 100 ms -> <= ~10 QPS |
| **Read Scaling & Consistency** | Local zero-network reads; DBSP incremental view maintenance | Global read replicas in `ENAM`/`WNAM`/`WEUR`/`EEUR`/`APAC`/`OC`; **bookmark-based Sessions API** guarantees sequential consistency |
| **Storage & Scale Ceiling** | Local disk / embedded file | **Hard 10 GB max per DB (cannot be increased)**; 100,000 DBs included on Workers Paid (1 TB account cap; \$0.10/DB/mo above 100k up to 1M) |
| **Rich Features** | `vector32`/`vector64` vectors, Tantivy FTS, CDC, encryption at rest, Postgres wire/dialect compat, `tursodb --mcp` | 30-day Time Travel PITR (Paid; 7 days Free), `meta.served_by_region` & `meta.served_by_primary` observability |
| **Current Limitations (Verified)** | **No multi-process access**, **no multi-threading**, **no savepoints, triggers, views, or `VACUUM`** yet; UTF-8 only; MVCC `wal_checkpoint(TRUNCATE)` blocks readers/writers (passive checkpoint behind `--experimental-mvcc-passive-checkpoint`); no MVCC indexes on `WITHOUT ROWID` or incremental blob I/O | **10 GB immutable DB cap**; 30 s max query duration; 50 MB max query result; 2 MB max row/BLOB; 6 simultaneous connections per Worker invocation |

## Failure Modes & Gotchas (Verified)

1. **Turso Database Compatibility Gaps**: Before replacing `rusqlite` or C SQLite in production Rust binaries, verify that your schema does **not** rely on **triggers, SQL views, savepoints, `VACUUM`, or multi-process file access** — all explicitly listed as unsupported in `docs/manual.md` ([Turso Manual](https://github.com/tursodatabase/turso/blob/main/docs/manual.md)). Additionally, writes made in MVCC mode are invisible if the file is reopened without MVCC unless checkpointed first.
2. **Cloudflare D1 Single-DO Bottleneck**: Because each D1 primary is a single Durable Object, a single slow 100 ms analytical query caps that database at ~10 QPS and can trigger `"overloaded"` errors when the queue fills ([Cloudflare D1 Limits](https://developers.cloudflare.com/d1/platform/limits/)). D1 works best with **per-tenant / per-workspace sharding** (leveraging the 100,000 included DBs) plus read replication (`cf d1 edit <ID> --read-replication-mode auto`) and chunked writes (~1,000 rows/batch).

## Relevance to `developing-today/code` (`id`, Launchpad, Fleet, Cloudflare/Nix)

- **Cloudflare D1 for Launchpad & Per-Tenant Metadata**: D1's **zero-extra-cost global read replication** + bookmark Sessions API + 100,000 included DBs makes it a natural zero-ops edge metadata store for Launchpad public catalogs, per-user settings, or read-heavy control indexes — as long as each logical shard stays comfortably under 10 GB and heavy batch writes are chunked.
- **Turso Database (`cargo add turso`) for Local-First `id` & Wasm**: Turso's pure-Rust VDBE, `io_uring` async I/O, built-in Tantivy FTS + `vector32` embeddings, DBSP incremental views, and Wasm target align directly with **id**'s local-first Rust/Wasm stack — worth prototyping for embedded workspace indexing while tracking when triggers, views, and multi-process WAL coordination land.

## Primary Citations

1. [tursodatabase/turso (GitHub README)](https://github.com/tursodatabase/turso) — Rust SQLite rewrite (`3.50.4`), `BEGIN CONCURRENT` MVCC, `io_uring`, CDC, DBSP, Tantivy FTS, vectors, Wasm, `tursodb --mcp`.
2. [Turso Database Manual (`docs/manual.md`, GitHub)](https://github.com/tursodatabase/turso/blob/main/docs/manual.md) — Verified compatibility limitations (no multi-process/multi-threading/savepoints/triggers/views/vacuum), MVCC checkpoint caveats, `vector32`/`vector64`.
3. [Introducing the First Alpha of Turso (Turso Blog, July 1, 2025)](https://turso.tech/blog/turso-the-next-evolution-of-sqlite) — Project Limbo -> Turso rename, deterministic simulation testing rationale.
4. [Global Read Replication · Cloudflare D1 Docs (updated Dec 8, 2026)](https://developers.cloudflare.com/d1/best-practices/read-replication/) — 6 replica regions (`ENAM`/`WNAM`/`WEUR`/`EEUR`/`APAC`/`OC`), bookmark Sessions API, `cf d1 edit --read-replication-mode auto`, zero extra replica pricing, `served_by_region`/`served_by_primary`.
5. [Limits · Cloudflare D1 Docs](https://developers.cloudflare.com/d1/platform/limits/) & [FAQs · Cloudflare D1 Docs (Apr 21, 2026)](https://developers.cloudflare.com/d1/reference/faq/) — 10 GB hard per-DB limit, 100,000 included DBs (1M max), 30-day Time Travel, Durable Object QPS scaling, 6 simultaneous connections/Worker.
