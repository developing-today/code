# Rocicorp Zero `1.0` & ElectricSQL `1.6.4` (2026): Postgres-Backed Sync Engines, Databricks' Electric Cloud Shutdown, and the CRDT/E2EE Boundary for `id` & `Super`

- **Catalog Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch / Series**: `lane2-b073` (`research-library-lane2-b073-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [InfoQ — Zero Reaches 1.0, Marking the First Stable Release of Rocicorp's Web Sync Engine (Jun 8, 2026)](https://www.infoq.com/news/2026/06/zero-version-1/)
  - [Kanopy Labs — TanStack DB vs. ElectricSQL vs. Zero: Local-First Sync 2026 (Sep 7, 2026)](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)
  - [Neon Guides — Getting Started with Zero and Neon (updated Dec 10, 2026)](https://neon.com/guides/zero)
  - [local-first.com — Zero Sync Engine Architecture & ZQL Mechanics (Jun 15, 2026)](https://local-first.com/articles/zero-sync-engine/)
  - [Hex.pm — `electric` `1.6.4` Changelog (Dec 22, 2026 — subquery ETS fix, `wal_sender_timeout` keepalives, CORS `retry-after`)](https://hex.pm/packages/electric/1.6.4/changelog)
  - [RxDB — ElectricSQL Timeline, Databricks Acquisition (Aug 11, 2026) & Electric Cloud Shutdown (Sep 28, 2026)](https://rxdb.info/articles/alternatives/electricsql-alternative.html)
  - [PkgPulse — PGlite vs. ElectricSQL vs. Triplit for Local-First Apps (2026)](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026)

## Executive Summary

In 2026, the "Postgres-backed local-first sync engine" tier matured sharply—and diverged along two clear architectural and operational lines:

1. **Rocicorp Zero `1.0` (June 2026, Apache 2.0)**: Reached stable `1.0` with **`zero-cache`** (a stateful SQLite-backed middleware split into a single private **Replication Manager** + horizontally scalable public **View Syncers** tailing PostgreSQL 15+ logical replication), **ZQL** incremental view maintenance (sub-5 ms local IndexedDB reads, `~232 KB` gzipped JS client with no Wasm deps), and **server-authoritative TypeScript mutators** that run optimistically on the client and authoritatively against Postgres on the server.
2. **ElectricSQL (`v1.0` Mar 2025 → `v1.6.4` Dec 22, 2026)**: Remains an open-source Elixir HTTP sync service streaming read-only **Shapes** (CDN-cacheable JSON subsets from Postgres logical replication) with an application-owned write path—but underwent a major vendor inflection when **Electric joined Databricks on August 11, 2026** and **Electric Cloud shut down by September 28, 2026** (`PR #4812`). Self-hosted operations remain actively patched (`electric 1.6.4` landed critical subquery head-of-line blocking, `wal_sender_timeout` keepalive, and CORS `retry-after` fixes on December 22, 2026).

For `developing-today/code`, this establishes a crisp architectural boundary: **Zero `1.0`** and **ElectricSQL `1.6.4`** excel for **`Super` / `Launchpad` web apps where PostgreSQL is the authoritative system of record**, whereas **`id`** (true offline-first, E2EE, peer-to-peer multi-device sync without a central Postgres) still requires CRDT/RBSR stacks such as [Automerge `3.5` / Loro](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md), [Jazz CoValues](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md), [Evolu E2EE SQLite + RBSR](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [LiveStore](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md), or [p2panda](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md).

## 1. Architecture & Operational Comparison (Late 2026)

| Dimension                      | Rocicorp Zero `1.0` (Jun 2026)                                                                                         | ElectricSQL `1.6.4` (Dec 22, 2026)                                                                                  | True P2P / E2EE CRDTs (`Automerge`, `Evolu`, `Jazz`, `p2panda`)      |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| **Source of Truth**            | **PostgreSQL 15+** (`wal_level = logical`, direct connection, no pooler)                                               | **PostgreSQL** logical replication                                                                                  | **Local device log/CRDT** (no central SQL primary required)          |
| **Read Sync Model**            | Stateful `zero-cache` (SQLite replica) pushing row diffs over **WebSockets** via **ZQL** IVM                           | Elixir service streaming **HTTP Shapes** (filtered table subsets as JSON; CDN-cacheable)                            | Range-based set reconciliation (RBSR), Merkle/Sedimentree, or gossip |
| **Write & Conflict Model**     | **Server-authoritative** TypeScript mutators (optimistic client apply → server validation → silent rollback on reject) | **No built-in write path** (app chooses online API, ephemeral/persistent optimistic state, or PGlite change log)    | **Offline-first deterministic merge** (CRDTs / signed causal ops)    |
| **Client Footprint & Latency** | `~232 KB` gzipped (no Wasm); `< 5 ms` cached ZQL reads; `50–200 ms` incremental sync                                   | Thin HTTP client; requires pairing with PGlite or TanStack DB for local querying                                    | Varies (Wasm CRDTs or native Rust/SQLite)                            |
| **E2EE Support**               | None (middleware inspects rows/queries)                                                                                | None (middleware filters shapes)                                                                                    | **First-class E2EE** (`Evolu`, `Jazz`, `p2panda`, `Keyhive`)         |
| **Hosting & Vendor Status**    | Apache 2.0 self-hosted (Replication Manager + View Syncers Docker) or managed ($30 / $300 / $1,000+ mo)                | Open-source Elixir self-hosted only (**Electric Cloud shut down Sep 28, 2026** after Aug 11 Databricks acquisition) | Self-hosted relays or serverless/Cloudflare Workers                  |

## 2. Verified Limitations & Production Failure Modes (2026)

1. **Zero `1.0` Schema & Client-API Limits**: Per [InfoQ](https://www.infoq.com/news/2026/06/zero-version-1/) and [Kanopy Labs](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync), Zero `1.0` supports **Postgres only** (no views, no array column types, no JSON-based filtering), requires a direct unpooled Postgres connection, and its client API does not yet expose granular hooks to react to rejected optimistic updates (rolling back silently).
2. **ElectricSQL Self-Hosting & `1.6.4` Real-World Failure Modes**: Running Electric now requires self-hosting an Elixir stateful tier in front of Postgres. The [December 22, 2026 `electric 1.6.4` changelog](https://hex.pm/packages/electric/1.6.4/changelog) highlights the exact production failure modes operators must guard against:
   - **Subquery Head-of-Line Blocking**: Shapes using `IN (SELECT ...)` previously caused `6–14 s` `ShapeLogCollector` stalls via serialized `O(N×D)` GenServer calls (fixed in `1.6.4` via concurrent ETS reads and an inverted filter index).
   - **Replication Drops Under Backpressure**: PostgreSQL's `wal_sender_timeout` killed stalled replication clients until `1.6.4` added periodic keepalives while event processing is paused.
   - **Browser `503` Retry Storms**: Missing `retry-after` in `access-control-expose-headers` caused browsers to ignore server backoff directives and hammer overloaded sync nodes every `0–100 ms` (fixed in `1.6.4`).
   - **Restart Shape-Creation Storms**: Admission control in `1.6.4` now classifies requests by actual shape existence rather than offset value.

## 3. Concrete Decision Matrix for `developing-today/code`

1. **`Super` & `Launchpad` (Postgres-Backed Interactive Web Apps)**: Prefer **Rocicorp Zero `1.0`** when you want batteries-included sub-5 ms reactive reads + server-authoritative business-rule validation over CloudNativePG/Neon without maintaining an Elixir runtime or hand-rolling write sync. Consider **ElectricSQL `1.6.4+`** only when HTTP/CDN shape caching for massive read-fanout tables outweighs operating an Elixir sync service and custom write API.
2. **`id` (Personal Identity, Offline-First & E2EE)**: **Do not use Zero or ElectricSQL** for `id` user data—both require a trusted central Postgres + plaintext server-side query/shape evaluation. Stay on CRDT/E2EE primitives ([Automerge `3.5`](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md), [Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [Jazz](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md), [p2panda](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md)) or Cloudflare-native [LiveStore](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md) where appropriate.
3. **Self-Hosting Guardrail**: Never build a critical `Fleet`/`Super` architecture around a vendor-only managed sync cloud—Electric Cloud's 6-week wind-down after acquisition reinforces keeping an Apache 2.0 self-hosted path (`zero-cache` or `electric >= 1.6.4`) validated in Docker/Kubernetes from day one.
