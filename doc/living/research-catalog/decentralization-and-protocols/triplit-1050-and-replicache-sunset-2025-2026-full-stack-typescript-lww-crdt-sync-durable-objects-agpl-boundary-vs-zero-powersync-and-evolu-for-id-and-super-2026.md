# Triplit (`1.0.50`) and the Replicache Sunset (2025–2026): Full-Stack TypeScript LWW-CRDT Sync, Cloudflare Durable Objects, AGPL-3.0 Boundaries, and Comparison vs. Zero, PowerSync, ElectricSQL, and Evolu for `id` and `Super`

- **Catalog lane**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Tracking issue**: Refs #20785
- **Last verified**: 2026-12-29
- **Primary targets**: `id` web/mobile local-first sync layer, `Super` reactive client state, and Cloudflare Durable Objects / SQLite edge persistence

## 1. Executive Summary

**Triplit** ([`aspen-cloud/triplit`](https://github.com/aspen-cloud/triplit/blob/main/README.md), ~3.1k GitHub stars, **AGPL-3.0**) represents the **"full-stack syncing database"** branch of local-first web architecture: the same TypeScript queryable database engine (`TriplitDB`) runs on both client and server, pairing IndexedDB/SQLite/Cloudflare Durable Objects storage with WebSocket delta sync, property-level Last-Writer-Wins (LWW) CRDT conflict resolution, optimistic local writes with rollback/retry, and server-enforced read/write authorization ([PkgPulse Mar/Jul 2026](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026), [FAUN 2026](https://faun.dev/toolbox/pouchdb-vs-triplit/)).

In parallel, Rocicorp's **Replicache**—long the reference thin IndexedDB KV + manual push/pull client sync engine—was officially **sunset in favor of Zero** (query-based sync over Postgres) ([Smashing Magazine May 2026](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)). Together, Triplit's trajectory and Replicache's sunset clarify the 2025–2026 local-first landscape for `developing-today/code`:

1. **Triplit's maintenance & licensing reality check (verified)**: `@triplit/client` reached **`1.0.50`** in July 2025 and remained at `1.0.50` through July 2026 with a small founding team and light commit activity into early 2026 ([PkgPulse Jul 2026 check](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026), [FAUN 2026](https://faun.dev/toolbox/pouchdb-vs-triplit/), [Aspen GitHub](https://github.com/aspen-cloud)). Its **AGPL-3.0** license introduces network-use copyleft obligations when self-hosted.
2. **Architectural takeaway**: Triplit's unified client/server schema, durable offline outbox, and property-level LWW convergence offer strong developer ergonomics for TypeScript-only web apps, but its **TypeScript-only core**, **own-storage server model** (cannot bolt onto existing Postgres/SQLite/Iroh stores), **AGPL-3.0 boundary**, and **slowed release cadence** make it unsuitable as a core dependency for our Rust/Roc/Wasm/Android stack (`id`, `Super`).

## 2. Architecture: How Triplit Works vs. Replicache's Push/Pull Model

### 2.1 Triplit's Full-Stack Architecture (`TriplitDB`)

- **Unified client + server engine**: `TriplitDB` runs in browsers, Node, Deno, React Native, and Cloudflare Workers/Durable Objects using pluggable storage adapters (**IndexedDB**, **SQLite**, **LevelDB**, **Cloudflare Durable Objects**, and memory) ([`aspen-cloud/triplit` README](https://github.com/aspen-cloud/triplit/blob/main/README.md)).
- **Relational schema & live queries**: Collections, relationships, and types are defined in TypeScript; queries subscribe live to local state and stream incremental delta patches over WebSockets.
- **Property-level LWW CRDT + durable outbox**: Local mutations apply optimistically and queue in an offline outbox. Concurrent writes to different attributes of the same entity merge cleanly via per-attribute LWW timestamps, while server-rejected writes (e.g., failed authorization rules) trigger rollback and retry handling ([PkgPulse 2026](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026), [FAUN 2026](https://faun.dev/toolbox/pouchdb-vs-triplit/)).
- **Server-enforced AuthZ**: Unlike pure P2P CRDTs, Triplit treats the server as the authorization boundary for both reads and writes via schema-level permission rules.

### 2.2 Why Replicache Was Sunset in Favor of Zero

- **Replicache** was intentionally minimal: a reactive IndexedDB KV cache paired with developer-written `push` (mutator replay on the server) and `pull` (cookie-based delta fetch) HTTP endpoints.
- That design gave teams complete control over backend business logic and existing SQL databases, but forced every application to re-implement server-side delta tracking, cookie versioning, and query-to-KV projection. Rocicorp sunset Replicache to build **Zero**, moving query-based partial replication and delta maintenance directly into the sync engine ([Smashing Magazine May 2026](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)).

## 3. Comparison Across the 2026 Local-First Sync Spectrum

| System                                 | Sync Architecture                                | Server Store Coupling                                   | Conflict Model                                      | E2EE / P2P           | Runtime / Language                         | License           |
| -------------------------------------- | ------------------------------------------------ | ------------------------------------------------------- | --------------------------------------------------- | -------------------- | ------------------------------------------ | ----------------- |
| **Triplit (`1.0.50`)**                 | Full-stack client+server DB over WebSockets      | Owns its own store (SQLite / LevelDB / Durable Objects) | Property-level LWW CRDT + server rejection rollback | Server-trusted AuthZ | TypeScript-only                            | **AGPL-3.0**      |
| **Replicache (sunset) → Zero (`1.0`)** | Query-based sync + custom mutators               | Syncs existing Postgres                                 | Server-authoritative rebase (Zero)                  | Server-trusted       | TypeScript + SQLite                        | Apache-2.0 (Zero) |
| **PowerSync**                          | Postgres-to-SQLite Sync Streams + write-back API | Syncs existing Postgres / MongoDB                       | App-owned write-back + server authority             | Server-trusted       | **Rust SQLite core (`0.5.4`)** + multi-SDK | **Apache-2.0**    |
| **ElectricSQL (`1.6`–`1.7`)**          | Postgres-to-client HTTP Shapes                   | Syncs existing Postgres                                 | App-owned write path                                | Server-trusted       | Elixir sync + TS/PGlite                    | **Apache-2.0**    |
| **TinyBase (`v7`)**                    | Reactive `MergeableStore`                        | Durable Objects / WS relay                              | LWW CRDT (`MergeableStore`)                         | Optional app-layer   | TypeScript                                 | **MIT**           |
| **Evolu / Jazz / Automerge (`3.6`)**   | Relay / P2P CRDT / RBSR sync                     | Relay-agnostic / Durable Objects / Iroh                 | CRDT / HLC / Keyhive causal encryption              | **Native E2EE**      | Rust/Wasm (Automerge) / TS+SQLite (Evolu)  | MIT / Apache-2.0  |

## 4. Failure Modes & Operational Boundaries

1. **Rejected-write UX & domain invariants**: Property-level LWW convergence guarantees eventual consistency of individual fields, **not** cross-field or uniqueness invariants (e.g., inventory counters, unique slugs). Applications must still design explicit UI states for rejected optimistic mutations when an offline client reconnects hours later ([PkgPulse 2026](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026)).
2. **Tandem client/server migrations**: Because Triplit runs the same engine on client and server with a schema-bound sync protocol, schema migrations and major engine upgrades require coordinated client/server rollout planning.
3. **Browser storage & single-writer worker limits**: IndexedDB quotas, background tab throttling, and multi-tab coordination remain browser-level constraints regardless of sync engine; durable outboxes must survive tab reloads without losing queued mutations.
4. **AGPL-3.0 & bus-factor risk**: Self-hosting Triplit in a networked commercial product triggers AGPL-3.0 source-disclosure obligations, and the stall at `@triplit/client` `1.0.50` since July 2025 raises long-term maintenance risk compared to Apache-2.0 / MIT Rust-backed engines.

## 5. Concrete Relevance & Recommendations for `developing-today/code` (`id`, `Super`, Cloudflare)

1. **Do NOT adopt Triplit for `id` or `Super`**: Between AGPL-3.0 copyleft, TypeScript-only runtime (no Rust/Roc/Android native core), own-store lock-in, and stalled releases since `1.0.50`, Triplit does not fit our polyglot Rust/Wasm/Android architecture.
2. **Keep our layered split clear**:
   - For **E2EE, P2P, and offline-first user data (`id`)**: Stick with **Automerge `3.6` + Keyhive** / **Iroh** / **Willow25** (or **Evolu** for E2EE SQLite-over-RBSR) so the sync relay never needs plaintext access.
   - For **server-owned Postgres-backed web/mobile apps (`Super`)**: Prefer **PowerSync** (Apache-2.0, Rust SQLite core `0.5.4`) or **Zero / ElectricSQL** over building a bespoke Replicache-style push/pull protocol from scratch.
   - For **lightweight Cloudflare Durable Objects reactive UI state**: **TinyBase `v7`** (MIT) or **LiveStore** avoids AGPL-3.0 while running cleanly on Workers/Durable Objects.
3. **Borrow Triplit's outbox + rejection contract**: Any local-first web/Android client in `id` should persist pending optimistic mutations in a **durable IndexedDB/SQLite outbox** (never React component state) and surface explicit server/policy rejection states rather than silently discarding offline writes.

## 6. Related Catalog Articles

- [PowerSync (2025–2026): Apache-2.0 Sync Streams GA, Managed Tables, and Rust SQLite Core `0.5.4` vs. ElectricSQL, Zero, LiveStore, and Evolu](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)
- [Zero `1.0` and ElectricSQL `1.6.4` (2026): Postgres Sync, Databricks Cloud Shutdown, and CRDT Boundary](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md)
- [TinyBase (`v5.4`–`v7`, 2025–2026): Reactive Local-First `MergeableStore` LWW-CRDT, Cloudflare Durable Objects, and TinyTick](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md)
- [LiveStore: Event-Sourced SQLite Local-First on Cloudflare](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
- [Evolu: Local-First E2EE SQLite, RBSR Multi-Relay, and Symmetric PQC Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
- [Jazz CoValues / CoJSON: E2EE Local-First CRDT](./jazz-covalues-cojson-e2ee-local-first-crdt-2026.md)
- [Automerge `3.6`, Repo `3.0` GA, Keyhive Padme Zeroization, Keyline, Subduction, Hyper/Iroh `1.0`, and Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

## 7. Primary Sources

- `aspen-cloud/triplit` repository & README — [github.com/aspen-cloud/triplit](https://github.com/aspen-cloud/triplit/blob/main/README.md) and [github.com/aspen-cloud](https://github.com/aspen-cloud)
- PkgPulse (Mar 9, 2026; package state verified Jul 24, 2026) — [PGlite vs Electric SQL vs Triplit for Local-First Apps (2026)](https://www.pkgpulse.com/guides/pglite-vs-electric-sql-vs-triplit-local-first-databases-2026)
- FAUN Toolbox (2026) — [PouchDB vs Triplit: Local-First Databases Comparison (2026)](https://faun.dev/toolbox/pouchdb-vs-triplit/)
- Smashing Magazine (May 6, 2026) — [The Architecture Of Local-First Web Development](https://www.smashingmagazine.com/2026/05/architecture-local-first-web-development/)
- Matthew Weidner — [Architectures for Central Server Collaboration](https://mattweidner.com/2024/06/04/server-architectures.html)
