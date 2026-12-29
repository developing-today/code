# PGlite (`0.4`–`0.5.15`, 2026): WebAssembly PostgreSQL `18.6`, `pgvector`/PostGIS, OPFS/IndexedDB, Databricks Stewardship, and vs. SQLite, Turso, PowerSync, and Zero for `id` and `Launchpad`

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
  - [rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
  - [postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
  - [turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
  - [neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)

## 1. Executive Summary

**PGlite** (`@electric-sql/pglite`, dual-licensed **Apache-2.0** and **PostgreSQL License**) compiles the real upstream PostgreSQL engine into a single-user embedded **WebAssembly** module (<3 MB gzipped core) that runs directly inside browsers (persisting to **IndexedDB** or **OPFS**) and server-side JS runtimes (**Node.js**, **Bun**, **Deno**) with zero Docker container or separate server process ([Startup Stash](https://startupstash.com/alternatives/sqlite/), [ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency), [Chat2DB Nov 2026](https://chat2db.ai/resources/blog/pglite-vs-sqlite)). Across 2026, PGlite moved rapidly from **`0.4`** (March 2026: refactored `initdb`, official **PostGIS**, connection multiplexing) to **`0.5.0`** (June 2026: **PostgreSQL 18.3**) and **`0.5.15`** (November 3, 2026: **PostgreSQL 18.6** with opt-in npm extension packages like `@electric-sql/pglite-pgvector` for in-browser HNSW vector search) ([Naver D2 Nov 2026](https://d2.naver.com/helloworld/7770448), [Chat2DB Nov 2026](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).

Following ElectricSQL's **August 11, 2026** announcement that it is joining **Databricks** (folding into the Neon/Lakebase team while winding down hosted Electric Cloud), PGlite remains open source alongside Electric Postgres Sync, TanStack DB, and Durable Streams ([Frenchy Digital Sep 2026](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)). For **`id`**, **`Launchpad`**, and **`Fleet`**, PGlite is **not** a drop-in replacement for SQLite/Turso on mobile or short-lived CLIs (~445 ms cold startup, serialized single-connection execution, ~4 GB Wasm32 cap, full Postgres data directory), but it is an **exceptional in-process PostgreSQL 18.6 test/CI harness and browser SQL/vector sandbox** where real Postgres DDL, `jsonb`, strict typing, and `pgvector` HNSW parity matter.

## 2. Architecture & 2026 Release Evolution (`0.4` -> `0.5.15`)

### Single-User Embedded PostgreSQL in WebAssembly

- **Real PostgreSQL, Not a Transpiler**: PGlite compiles upstream PostgreSQL's single-user mode to `wasm32`, speaking the PostgreSQL wire protocol across the JS-to-Wasm boundary rather than emulating Postgres syntax over SQLite ([ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency), [Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).
- **Storage Backends**: Stores a full PostgreSQL data directory (not a single file) backed by **IndexedDB** or **OPFS** in browsers, and the native filesystem in Node.js, Bun, or Deno ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite), [ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)).
- **Modular Opt-In Extensions**: Only `plpgsql` is enabled in the core bundle by default; extensions such as **`pgvector`** (`import { vector } from '@electric-sql/pglite-pgvector'` in `0.5.15`), **`pg_trgm`**, and **PostGIS** (`0.4+`) are loaded opt-in to keep the core bundle lean ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite), [ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)).

### Verified 2026 Milestones

| Milestone                  | Date         | Verified Details                                                                                                                                                                                                                                                                            |
| :------------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`0.4`**                  | Mar 2026     | Refactored `initdb` architecture for faster startup; added official **PostGIS** support and connection multiplexing ([ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)).                                                               |
| **`0.5.0`**                | Jun 2026     | Upgraded embedded engine to **PostgreSQL 18.3** ([Naver D2](https://d2.naver.com/helloworld/7770448)).                                                                                                                                                                                      |
| **Databricks Acquisition** | Aug 11, 2026 | ElectricSQL joined Databricks (folding into Neon/Lakebase); hosted Electric Cloud winding down while PGlite, Postgres Sync, TanStack DB, and Durable Streams stay open source ([Frenchy Digital](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)).                  |
| **`0.5.15`**               | Nov 3, 2026  | Upgraded embedded engine to **PostgreSQL 18.6**; dual-licensed Apache-2.0 / PostgreSQL License; `@electric-sql/pglite-pgvector` split into its own package ([Startup Stash](https://startupstash.com/alternatives/sqlite/), [Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)). |

## 3. Design Trade-Offs, Benchmarks & Failure Modes

1. **Serialized Single-Connection Execution**: Unlike SQLite WAL (many concurrent readers + one writer), PGlite runs one connection at a time with queries executing serially ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)). Heavy read concurrency inside a single browser tab or worker queues behind the active statement.
2. **Cold Startup (~445 ms) & Per-Query JS/Wasm Boundary Overhead**: In Chat2DB's November 2026 Node.js 20 comparison (`PGlite 0.5.15` vs. `SQLite 3.53.2` / `better-sqlite3`), PGlite's ~445 ms startup beats spinning up a Postgres Docker container in tests, but makes it unsuitable for short-lived CLIs; likewise, tight loops of tiny queries are dominated by JS-to-Wasm + Postgres wire-protocol crossing overhead compared to synchronous native SQLite calls ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).
3. **32-Bit Wasm Memory Cap (~4 GB) & Mobile Browser Footprint**: Running inside a 32-bit Wasm address space caps practical local database working memory around ~4 GB ([ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)), and the ~3 MB gzipped bundle + Postgres memory footprint remains heavier than ~400 KB SQLite Wasm on mobile browsers ([Smashing Magazine May 2026](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)).
4. **Data Directory vs. Portable Single File**: Because PGlite persists a PostgreSQL data directory rather than a single file, it cannot serve as a portable single-file document format the way SQLite/Turso files can ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).
5. **Pre-1.0 API & Packaging Churn**: Still on `0.5.x` as of late 2026—extension import paths (such as `@electric-sql/pglite-pgvector`) have moved across minor versions ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).
6. **Sync Layer Separation**: ElectricSQL's read-path shape sync streams Postgres rows into PGlite, but leaves the write-back mutation path to application code—unlike PowerSync (sync streams + write-back) or Rocicorp Zero (server-authoritative mutators) ([Frenchy Digital](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)).

## 4. Comparison: PGlite `0.5.15` vs. SQLite/Turso vs. PowerSync vs. Rocicorp Zero

| Dimension                     | PGlite `0.5.15` (Wasm PG 18.6)                         | SQLite `3.53` / Turso (`0.8.x`)          | PowerSync (SQLite Sync)               | Rocicorp Zero `v1.0`         |
| :---------------------------- | :----------------------------------------------------- | :--------------------------------------- | :------------------------------------ | :--------------------------- |
| **Client Engine**             | Real PostgreSQL `18.6` (Wasm32)                        | Native C / Rust SQLite (or ~400 KB Wasm) | Embedded SQLite (native/OPFS)         | Client-side ZQL query cache  |
| **SQL Parity with Server PG** | 100% (same dialect, `jsonb`, strict types, `pgvector`) | SQLite dialect (diverges from PG)        | SQLite dialect on client              | ZQL (not arbitrary SQL)      |
| **Concurrency**               | Single connection, serialized                          | Multi-reader WAL / Turso MVCC            | SQLite WAL                            | In-memory reactive cache     |
| **Startup & Bundle**          | ~445 ms startup; <3 MB gz core                         | Sub-ms native; ~400 KB Wasm              | Native/Wasm SQLite                    | JS client + `zero-cache`     |
| **Built-In Sync**             | None (pairs with Electric read-only shapes)            | Turso Sync (CDC push/pull)               | Incremental sync streams + write-back | Query-driven sync + mutators |
| **License / Governance**      | Apache-2.0 / PG License (Databricks/Electric)          | Public Domain / MIT (Turso)              | FSL server / Apache-2.0-MIT clients   | Open source (Rocicorp)       |

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Launchpad Web**: PGlite excels in desktop-browser interactive tools, SQL playgrounds, and local-first prototypes where sharing exact PostgreSQL 18 migrations and `pgvector` HNSW indexes between server and browser eliminates dialect translation.
- **Android / Mobile**: Avoid PGlite inside Android WebViews or mobile-web critical paths where ~3 MB Wasm download, ~445 ms cold boot, and Wasm32 heap pressure hurt UX—stick to native **SQLite / Turso** (via Rust/UniFFI) on Android.
- **CI & Nix Testing**: Running PGlite in Node/Bun/Deno test suites avoids Docker daemon dependencies inside sandboxed CI or Nix build environments while catching real Postgres type, `jsonb`, and constraint errors that SQLite mocks miss ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).

## 6. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**:
  - `@electric-sql/pglite` reached `0.5.15` on November 3, 2026 (PostgreSQL `18.6`, dual Apache-2.0 / PostgreSQL License), following `0.4` (Mar 2026: PostGIS, refactored `initdb`, connection multiplexing) and `0.5.0` (Jun 2026: PostgreSQL `18.3`) ([Startup Stash](https://startupstash.com/alternatives/sqlite/), [Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite), [Naver D2](https://d2.naver.com/helloworld/7770448), [ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)).
  - ElectricSQL announced joining Databricks on August 11, 2026, winding down hosted Electric Cloud while keeping PGlite open source ([Frenchy Digital](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)).
  - Single-connection serialized execution, ~445 ms startup in Node.js 20, Postgres data-directory persistence (IndexedDB/OPFS/FS), and `@electric-sql/pglite-pgvector` opt-in packaging ([Chat2DB](https://chat2db.ai/resources/blog/pglite-vs-sqlite)).
- **Vendor / Community Claims**:
  - ZenrioTech reports 100 local CRUD ops in ~45 ms vs. ~2,300 ms over a cloud API round-trip ("51x gain")—a network-latency illustration rather than an embedded-engine benchmark ([ZenrioTech](https://zenriotech.com/blog/pglite-embedded-postgres-vs-client-server-round-trip-latency)).
- **Speculation / Open Questions**:
  - When PGlite will cut a `1.0.0` API-stable release and upgrade to **PostgreSQL 19** (which would bring native **`SQL/PGQ`** property graph queries into browser Wasm!).

## 7. Concrete Relevance to `id`, `Launchpad`, `Fleet`, and `Super`

- **Docker-Free PostgreSQL 18 CI for `Fleet` & `Super`**: Use **`@electric-sql/pglite` `0.5.15`** for fast, isolated TypeScript/Node integration tests against real PostgreSQL `18.6` migrations, `jsonb` queries, and `pgvector` HNSW indexes without requiring Docker-in-Docker.
- **Keep `id` Mobile & Edge on Native SQLite / Turso**: Do not replace native SQLite/Turso in `id` Android/desktop apps with PGlite; PGlite's ~445 ms boot, single-connection serialization, and directory-based storage are mismatched for mobile/CLI local-first apps.
- **Watch PostgreSQL 19 + PGlite (`SQL/PGQ` in Browser)**: Once PGlite tracks PostgreSQL 19, `Launchpad` and `Atlas` web tools could run ISO `SQL/PGQ` property-graph queries directly in-browser with zero backend round-trips.
- **Follow-Up Queue & Research Links**:
  - Dedicated Lane 4 deep dive on **Permify `1.7.6`** (May 2025 AGPL-3.0 relicensing, Nov 2025 FusionAuth acquisition, PostgreSQL MVCC Snap Tokens) vs. SpiceDB and OpenFGA.
  - Benchmark PGlite `0.5.15` (`pgvector` HNSW) vs. DuckDB-Wasm / SQLite-Wasm in desktop Chrome/Firefox for `Launchpad` local semantic search.
