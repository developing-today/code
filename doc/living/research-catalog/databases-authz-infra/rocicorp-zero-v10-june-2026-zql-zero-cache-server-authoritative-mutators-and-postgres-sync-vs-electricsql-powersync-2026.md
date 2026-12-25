# Rocicorp Zero (`v1.0`, June 2026): ZQL, `zero-cache`, Server-Authoritative Mutators, and Local-First Postgres Sync vs. ElectricSQL & PowerSync

- **Tier**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [Rocicorp Zero v1.0 Self-Hosted `zero-cache` and Server-Authoritative Mutators](./starter-rocicorp-zero-v10-self-hosted-zero-cache-and-server-authoritative-mutators-2026.md)
- **Related Catalog Entries**:
  - [PowerSync 2025–2026 SQLite-First Sync Streams & OPFS](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
  - [ElectricSQL v1.0–v1.5 Postgres Shapes & Databricks Cloud Shutdown](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [ElectricSQL v1.5 Self-Hosted vs. TinyBase, rqlite & RxDB](./electricsql-v15-self-hosted-vs-tinybase-rqlite-and-rxdb-for-id-and-atlas-2026.md)

## Executive Summary

**Zero** (by Rocicorp, Apache 2.0) reached **`v1.0` in June 2026** after roughly two years of development, replacing Replicache's manual push/pull wiring with a batteries-included, query-driven sync engine backed by PostgreSQL 15+ ([TanStack DB vs ElectricSQL vs Zero — Sep 7, 2026](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)). Rather than pre-declaring static sync buckets or read-only HTTP shapes, Zero lets clients subscribe directly via **ZQL (Zero Query Language)** to a stateful **`zero-cache`** tier that maintains a SQLite replica of upstream Postgres over logical replication and streams row-level diffs over WebSockets — delivering **<5 ms cached local reads** and **50–200 ms incremental sync** with **server-authoritative dual-execution mutators**.

## Architecture & Performance Profile (`v1.0`)

1. **`zero-cache` Two-Component Topology (Self-Hostable, Apache 2.0)**:
   - **Replication Manager** (single private instance): Connects directly to PostgreSQL 15+ (no connection pooler) using event triggers and logical replication, maintaining an up-to-date SQLite replica.
   - **View Syncers** (horizontally scalable, publicly accessible): Materialize active ZQL subscriptions for connected clients and push incremental row-level adds/edits/removes over WebSockets.
2. **ZQL & Client Footprint**:
   - ZQL is a TypeScript-native streaming query builder supporting `where`, ordering, limits, joins (related data), compound filters, and relationship existence checks.
   - `useQuery` resolves against the local cache in the next frame (**<5 ms**), then hydrates seamlessly from `zero-cache` (**50–200 ms** on a good connection).
   - Client bundle is **~232 KB gzipped** with **zero Wasm dependencies** ([Kanopy Labs 2026 Comparison](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)).
3. **Server-Authoritative Dual-Execution Mutators**:
   - Mutators are TypeScript functions that execute **optimistically on the client** for instant UI feedback and **authoritatively on the server** against live Postgres state with full authenticated user context.
   - If the server rejects a mutation, the client's optimistic state rolls back automatically — enabling nuanced domain-specific conflict resolution (including large JSONB columns) instead of crude last-write-wins ([The New Stack — Apr 14, 2026](https://thenewstack.io/real-time-sync-engine/)).

## Postgres Sync Engine Comparison (`2026`)

| Dimension                    | Rocicorp Zero `v1.0`                                                        | PowerSync (`2025`–`2026`)                                       | ElectricSQL `v1.5`                                                  |
| :--------------------------- | :-------------------------------------------------------------------------- | :-------------------------------------------------------------- | :------------------------------------------------------------------ |
| **License & Self-Hosting**   | Apache 2.0; Docker (`zero-cache`)                                           | Open-source core + self-hosted CLI                              | Apache 2.0; Elixir service (Electric Cloud shut down Sep 2026)      |
| **Client Store & Query API** | In-memory/local cache + **ZQL** (~232 KB gz, no Wasm)                       | **Standard SQLite** (OPFS on Web, native/Rust client on mobile) | Client-agnostic HTTP **Shapes**                                     |
| **Write & Conflict Model**   | **Server-authoritative** dual-execution TS mutators                         | One-way replication + custom **write-back** API                 | Read-path HTTP Shapes + custom write API / CRDT layer               |
| **Authorization Boundary**   | Query/mutator rules on `zero-cache` + server                                | Server-enforced **Sync Rules / Sync Streams**                   | Server-enforced **Shape** filters                                   |
| **Postgres Limitations**     | Postgres 15+ direct (no pooler); no views, array columns, or JSON filtering | Broad DB support (Postgres, MySQL, MongoDB, SQL Server, Neon)   | Postgres logical replication; watch `ORDER BY` SQLi patch (`1.5.0`) |

_Cross-reference: See [PowerSync 2025–2026](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md) and [ElectricSQL v1.0–v1.5](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)._

## Failure Modes & Relevance to `id` and `atlas`

- **Direct Postgres Connection Requirement**: `zero-cache`'s Replication Manager cannot sit behind PgBouncer/transaction poolers and currently lacks Postgres views, array columns, and JSON-path filtering — verify schema compatibility before adopting.
- **Always-Online Bias vs. Deep Offline**: Because authoritative writes require a server round-trip and Zero focuses on instant web UX, apps needing days-long offline SQLite durability on mobile/desktop still fit [PowerSync](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md) or CRDTs (Automerge/Loro) better.

## Primary Sources

- [Kanopy Labs — TanStack DB vs ElectricSQL vs Zero: Local-First Sync 2026 (Sep 7, 2026)](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)
- [The New Stack — From Clobbered Drafts to Real-Time Sync with Zero (Apr 14, 2026)](https://thenewstack.io/real-time-sync-engine/)
- [MerginIT — Sync Engines Compared: ElectricSQL vs Convex vs Zero (Aug 24, 2025)](https://merginit.com/blog/24082025-sync-engines-guide-electricsql-convex-zero)
