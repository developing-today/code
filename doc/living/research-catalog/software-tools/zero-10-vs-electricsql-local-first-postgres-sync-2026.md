---
slug: zero-10-vs-electricsql-local-first-postgres-sync-2026
title: "Local-First Postgres Sync in 2026: Rocicorp Zero 1.0 vs. ElectricSQL (Databricks Acquisition) & Post-Realm Trade-Offs"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - tanstack-db-reactive-client-store-sync.md
  - ../crosscutting/latency-ladder.md
---

# Local-First Postgres Sync in 2026: Rocicorp `Zero 1.0` vs. ElectricSQL (Databricks Acquisition) & Post-Realm Trade-Offs

## Summary

The 2025–2026 local-first sync landscape reshaped dramatically: MongoDB shut down Atlas Device Sync (Realm Sync) on **Sep 30, 2025**, **ElectricSQL** announced it was joining **Databricks** on **Aug 11, 2026** (winding down its managed cloud sync service), and **Rocicorp's `Zero`** reached **`1.0`** in **June 2026** (Apache 2.0, self-hostable)—popularizing **server-authoritative, query-driven Postgres sync** (`< 5ms` local reads, transactional server mutators) as a pragmatic alternative to pure CRDTs for SaaS web apps.

## Architecture & Evolution

- **Rocicorp `Zero 1.0` (Jun 2026, Apache 2.0)**:
  - **`zero-cache` Middleware**: Splits into a private single-instance **Replication Manager** (connected directly to Postgres `15+` via logical replication, maintaining a SQLite replica) and horizontally scalable public **View Syncers** serving WebSocket clients.
  - **ZQL & Server-Authoritative Mutators**: Clients query local cache via TypeScript **ZQL** (`< 5ms` cached reads; `50`–`200ms` incremental diffs). Mutations run optimistically in the browser and authoritatively on the server against Postgres with full auth/business-logic access; rejected mutations roll back cleanly.
  - **Client Footprint**: ~232 KB gzipped JS client with zero Wasm dependencies.
- **ElectricSQL (Post-Aug 2026)**:
  - Read-path-only shape-subscription engine streaming Postgres rows out to local PGlite or client caches (such as **[TanStack DB](tanstack-db-reactive-client-store-sync.md)**), leaving writes to the application's own API; hosted cloud sync wound down after joining Databricks.

## Design Trade-Offs & Failure Modes

- **`Zero 1.0` Hard Constraints**: Requires Postgres `15+` with direct logical replication (no connection pooling in front of `zero-cache`), does **not** sync Postgres views, lacks array column and JSON-filtering support, and at `1.0` lacked granular client hooks for reacting to rejected mutations (flagged in InfoQ/Marmelab reviews).
- **Server-Authoritative vs. True Offline P2P**: Zero delivers instant UI reads and clean server-side invariants, but requires a server round-trip for authoritative commit—unlike CRDTs (Automerge/Loro), it is _not_ built for multi-day offline collaborative editing or peer-to-peer sync without a central Postgres instance.

## Cross-Platform, Wasm & Android Implications

- Zero's `1.0` client is TypeScript/Web-first (~232 KB gz, no Wasm), whereas native mobile/Android offline-first apps still lean on Rust CRDT cores (Loro/Automerge) or embedded SQLite/Turso sync.

## Concrete Relevance to `developing-today/code`

- **`launchpad` / `super` / `id` Web Dashboards**: Use server-authoritative query sync (`Zero 1.0` or TanStack DB) when Postgres is already the single source of truth and instant UI reactivity matters more than offline P2P merges; keep CRDTs (Automerge/Loro) + Iroh strictly for truly offline-first, multi-device personal data.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: MongoDB Realm Sync EOL (`2025-09-30`), ElectricSQL joining Databricks (`2026-08-11`), `Zero 1.0` release (`2026-06-08`, Apache 2.0, `zero-cache` Replication Manager + View Syncers, Postgres `15+` logical replication, ~232 KB gz client, no views/arrays/JSON-filtering, limited client rejection hooks) are verified from InfoQ, Kanopy Labs, and Frenchy Digital 2026 analyses.

## Primary Citations

- [InfoQ — Zero Reaches 1.0, Marking the First Stable Release of Rocicorp's Web Sync Engine (Jun 8, 2026)](https://www.infoq.com/news/2026/06/zero-version-1/)
- [Kanopy Labs — TanStack DB vs ElectricSQL vs Zero: Local-First Sync 2026 (Sep 7, 2026)](https://kanopylabs.com/blog/tanstack-db-vs-electricsql-vs-zero-sync)
- [Frenchy Digital — Offline-First Mobile Architecture: 2026 Guide (Sep 14, 2026)](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)
