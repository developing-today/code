# PowerSync (`2025`–`2026`): SQLite-First Sync Streams, OPFS Web VFS, Rust Sync Client, and Mobile Encryption vs. Zero & ElectricSQL

- **Tier**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [PowerSync SQLite Sync Streams and OPFS Offline-First Architecture](./starter-powersync-sqlite-sync-streams-and-opfs-offline-first-architecture-2026.md)
- **Related Catalog Entries**:
  - [Rocicorp Zero v1.0 ZQL & `zero-cache`](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
  - [ElectricSQL v1.0–v1.5 Postgres Shapes](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [Neon Pageserver vs. CloudNativePG & LINSTOR](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)

## Executive Summary

**PowerSync** is a SQLite-centric offline-first and real-time sync engine sitting between server databases (PostgreSQL — including Supabase and Neon — plus MongoDB, MySQL, SQL Server, and Azure DocumentDB) and a standard **client-side SQLite** database ([PowerSync 2025 Roadmap Update — Jan 5, 2026](https://powersync.com/blog/2025-powersync-roadmap-update); [PowerSync Changelog Jan 2026 — Feb 9, 2026](https://powersync.com/blog/powersync-changelog-january-2026)). Unlike Zero's custom ZQL layer, PowerSync exposes standard SQLite directly to application code (using one-way server-to-client replication plus an explicit developer-controlled write-back path for mutations) — keeping client lock-in low and scaling to millions of synced rows per client ([Smashing Magazine — May 6, 2026](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/); [PowerSync + Supabase Blog](https://powersync.com/blog/offline-first-apps-made-simple-supabase-powersync)).

## 2025–2026 Architectural Evolution

1. **From Upfront Sync Rules to Sync Streams (On-Demand Web Sync)**:
   - Historically, PowerSync's **Sync Rules** partitioned data into server-authorized **buckets** (scaling to thousands of buckets per user and millions overall) synced upfront on connect — ideal for offline mobile apps, but awkward for multi-tab always-online web apps where merging/evicting client parameters across tabs grew complex.
   - Across 2025–early 2026, PowerSync introduced **Sync Streams** (evolving its On-Demand Buckets design) so web apps can stream contextual data just-in-time per route/UI view, cache it with TTL/LRU eviction, and run hybrid queries across pre-synced offline buckets and on-demand online streams ([PowerSync 2025 Roadmap](https://powersync.com/blog/powersync-2025-roadmap-sqlite-web-speed-and-versatility); [PowerSync Jan 2026 Update](https://powersync.com/blog/2025-powersync-roadmap-update)).
2. **Web & Mobile SQLite Performance (`OPFS`, Rust Sync Client, Encryption)**:
   - **OPFS VFS (Jan 2025)**: Origin Private File System backend substantially accelerated browser SQLite persistence.
   - **Rust-Based Sync Client Consolidation (2026)**: PowerSync is migrating SDKs onto a shared **Rust-based sync client** (phasing out legacy per-language native sync implementations) for uniform performance and correctness across platforms.
   - **Mobile & Native Ergonomics (Jan–Feb 2026)**: Added **SQLite3MultipleCiphers** built-in encryption (`v1.10.0`) and **GRDB** type-safe query integration (`v1.9.0`) on Swift, custom SQLite extensions via OP-SQLite on React Native, pre-seeded SQLite bootstrap files for large initial syncs, custom sync-log connection metadata, and a roadmap for **raw SQLite tables** bypassing PowerSync's JSON-based view layer ([PowerSync Changelog Jan 2026](https://powersync.com/blog/powersync-changelog-january-2026)).
3. **Security Model**:
   - The client is never a trust boundary: authorization is enforced strictly at the sync layer via Sync Rules / Sync Streams (read path) and the application's own backend write API (write-back path) ([Smashing Magazine — May 6, 2026](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)).

## Trade-Offs & Fit for `id` and `atlas`

- **Choose PowerSync over Zero** when you need true **multi-day offline mobile/desktop SQLite** (including SQLite encryption and standard SQL/FTS5/JSON queries), non-TypeScript SDKs (Swift, Flutter/Drift, Kotlin, .NET, Rust core), or multi-DB backends beyond Postgres 15+.
- **Choose Zero over PowerSync** when building a TypeScript-first web app that wants automatic server-authoritative optimistic mutators and zero SQLite/Wasm client bundle overhead.
- **Watchlist**: Incrementally materialized views on the sync server remain pending as of early 2026 ([PowerSync Jan 2026 Update](https://powersync.com/blog/2025-powersync-roadmap-update)).

## Primary Sources

- [PowerSync — 2025 Roadmap Update & Sync Streams (Jan 5, 2026)](https://powersync.com/blog/2025-powersync-roadmap-update)
- [PowerSync Changelog: January 2026 (Feb 9, 2026)](https://powersync.com/blog/powersync-changelog-january-2026)
- [PowerSync 2025 Roadmap: SQLite, Web, OPFS & Versatility (Feb 6, 2025)](https://powersync.com/blog/powersync-2025-roadmap-sqlite-web-speed-and-versatility)
- [PowerSync + Supabase — Offline-First Apps Made Simple (Oct 7, 2025)](https://powersync.com/blog/offline-first-apps-made-simple-supabase-powersync)
- [Smashing Magazine — The Architecture of Local-First Web Development (May 6, 2026)](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)
