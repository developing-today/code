# ElectricSQL (`v1.0`–`v1.5+`, 2025–Dec 2026): Postgres HTTP Shapes, Chunked Storage Engine, `ORDER BY` SQLi Fix & Databricks Cloud Shutdown

- **Slug**: `electricsql-v10-to-v15-2025-2026`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [ElectricSQL `v1.5` Self-Hosted vs. TinyBase, `rqlite` & RxDB for `id` & `atlas`](./electricsql-v15-self-hosted-vs-tinybase-rqlite-and-rxdb-for-id-and-atlas-2026.md)
  - [Neon Serverless Postgres (`2025`–`2026`) & Databricks Lakebase](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)

## 1. Executive Summary & 2025–2026 Corporate Inflection

**ElectricSQL** ("Electric Next") is an open-source **Elixir/OTP read-path sync engine** that connects to PostgreSQL's logical replication stream and fans out filtered table subsets (**Shapes**) as CDN-cacheable HTTP/JSON logs to web and mobile clients ([Electric 1.1 Blog](https://electric.ax/blog/2025/08/13/electricsql-v1.1-released), [Neon Electric Guide](https://neon.com/guides/electric-sql)).

Its 2025–2026 timeline includes both major technical strides and a pivotal governance shift:

- **Mar 17, 2025**: Electric `1.0` GA (read-path Shapes over HTTP; write path intentionally delegated to app APIs).
- **Aug 13, 2025**: Electric `1.1` replaced CubDB with a custom immutable **chunked shape-log storage engine** (up to 100x faster writes, ~1.63x faster shape creation, zero-downtime Postgres switchover) ([Electric 1.1 Blog](https://electric.ax/blog/2025/08/13/electricsql-v1.1-released)).
- **Apr 2, 2026**: Electric `1.5.0` patched critical **`GHSA-h5rg-pxx7-r2hj`** (`ORDER BY` SQL injection in `/v1/shape`) ([`GHSA-h5rg-pxx7-r2hj`](https://github.com/electric-sql/electric/security/advisories/GHSA-h5rg-pxx7-r2hj)).
- **Aug 11 – Sep 28, 2026**: **Electric joined Databricks** (joining Neon/Lakebase inside Databricks), and **Electric Cloud was shut down** (`PR #4812`); the open-source sync service remains self-hostable, while repo positioning shifted toward Databricks' agent/Lakebase ecosystem ([RxDB ElectricSQL Analysis](https://rxdb.info/articles/alternatives/electricsql-alternative.html), [Neon Electric Guide](https://neon.com/guides/electric-sql)).

## 2. Architecture: Logical Replication → Immutable Shape Logs → HTTP/CDN

- **Read-Path Only**: Electric consumes PostgreSQL WAL via a logical replication slot, matches row mutations against active Shapes, and appends them to fixed-size shape-log chunks. Once full, chunks become **immutable** and can be cached at the HTTP/CDN edge (e.g., Cloudflare) to serve millions of concurrent readers without hitting Postgres.
- **Recovery & Zero-Downtime Deploys**: Shape-log checkpoints tie directly to Postgres logical replication LSNs so crashed nodes replay missed transactions safely, while rolling deploys keep serving shape logs during connection handoff.
- **Client Ecosystem**: Pairs with `@electric-sql/client` (`ShapeStream`/`Shape`), `TanStack DB`, `PGlite` (Postgres-in-Wasm), or Elixir's `Phoenix.Sync` (`:embedded` or `:http` mode) ([`electric-phoenix_sync`](https://github.com/neondatabase/electric-phoenix_sync)).

## 3. Security Advisory (`GHSA-h5rg-pxx7-r2hj`) & Failure Modes

1. **Critical `ORDER BY` SQL Injection (`< 1.5.0`)**: In `/v1/shape`, crafted `order_by` expressions allowed authenticated users to exfiltrate arbitrary data via `CAST((SELECT ...) AS int)` error messages, execute arbitrary `INSERT`/`UPDATE`/`DELETE`/`DROP TABLE`/`CREATE ROLE WITH SUPERUSER` via `dblink_exec()`, or DoS via `pg_sleep()`. Fixed in `1.5.0` (`#4081`) with a deny-by-default 5-node AST allowlist plus full AST reconstruction via `PgQuery.protobuf_to_query/1` ([`GHSA-h5rg-pxx7-r2hj`](https://github.com/electric-sql/electric/security/advisories/GHSA-h5rg-pxx7-r2hj)).
2. **No Built-In Write Path or Offline Conflict Resolution**: Applications must build their own mutation APIs, optimistic updates, and offline write queues — the hardest part of local-first UX.
3. **Stateful Elixir Service & WAL Accumulation**: If the Electric sync service falls behind Postgres write throughput or stalls, PostgreSQL's logical replication slot retains WAL and can fill disk unless monitored and bounded.
4. **Post-Acquisition Roadmap Risk**: With Electric Cloud shut down and the team inside Databricks, self-hosters take on full operational ownership of the Elixir service.

## 4. Concrete Relevance to `developing-today/code`

- **`id` / `atlas` / Cloudflare Edge**: Electric's **immutable HTTP chunked shape-log** architecture is a brilliant blueprint for CDN-accelerated read fan-out over Cloudflare, **but** because Electric omits offline write sync and adds an Elixir operational dependency after Electric Cloud's shutdown, `id` is better served by local-first CRDT/P2P engines (Automerge/Iroh/Willow or TinyBase) for offline-write apps, reserving self-hosted Electric `1.5+` strictly for Postgres-backed read-heavy dashboards.

## 5. Primary Citations

- [Electric `1.1` Release — New Chunked Storage Engine (Aug 13, 2025)](https://electric.ax/blog/2025/08/13/electricsql-v1.1-released)
- [GitHub Security Advisory `GHSA-h5rg-pxx7-r2hj` — `/v1/shape` `ORDER BY` SQLi (`1.5.0`, Apr 2026)](https://github.com/electric-sql/electric/security/advisories/GHSA-h5rg-pxx7-r2hj)
- [RxDB — ElectricSQL Analysis & 2026 Databricks / Cloud Shutdown Timeline](https://rxdb.info/articles/alternatives/electricsql-alternative.html)
- [Neon Guides — Getting Started with Electric & Lakebase Postgres (Nov 7, 2026)](https://neon.com/guides/electric-sql)
- [`neondatabase/electric-phoenix_sync` — Elixir/Phoenix Integration](https://github.com/neondatabase/electric-phoenix_sync)
