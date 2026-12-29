# Evolu vs. Triplit (2026): Post-Quantum Symmetric E2EE Relays, Range-Based Set Reconciliation, and Local-First SQLite for `id` and `atlas`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b082`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id` (local-first personal/device state, host-blind E2EE sync), `atlas` (structured local-first sync vs. backend-coupled engines), Turso/SQLite alignment, and Cloudflare Durable Objects / self-hosted relay economics
- **Related catalog notes**:
  - [PowerSync (2025–2026): SQLite-First Sync Streams, OPFS, Rust Client, and Encryption vs. Zero and ElectricSQL](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)
  - [Rocicorp Zero `v1.0` (June 2026): ZQL, `zero-cache`, Server-Authoritative Mutators, and Postgres Sync vs. ElectricSQL & PowerSync](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
  - [ElectricSQL `v1.5` Self-Hosted vs. TinyBase, rqlite, and RxDB for `id` and `atlas` (2026)](./electricsql-v15-self-hosted-vs-tinybase-rqlite-and-rxdb-for-id-and-atlas-2026.md)
  - [Turso `0.8.4` and Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
  - [Dolt `2.0` and Doltgres `1.0` GA: Prolly-Tree Versioned SQL, Archive GC, and Decentralized Branch/Merge (2026)](./dolt-20-and-doltgres-10-ga-prolly-tree-versioned-sql-archive-gc-and-decentralized-branch-merge-2026.md)

## Executive Summary

Among TypeScript-native local-first databases evaluated in late 2026, **Evolu** (`evoluhq/evolu`, MIT) and **Triplit** (`aspen-cloud/triplit`, AGPL-3.0) represent opposite architectural and operational trajectories:

1. **Evolu (`evolu.dev`) — True Local-First SQLite + Always-On Post-Quantum Symmetric E2EE**: Stores primary state in on-device **SQLite** (Wasm in browsers, native SQLite in React Native), queries via **Kysely** typed SQL, merges concurrent edits per-column with full-history LWW timestamps, and syncs ciphertext across **multiple interchangeable MIT-licensed relays** using **range-based set reconciliation**. Crucially, Evolu uses **256-bit symmetric keys never sent over public-key cryptography and zero signatures**, making its encryption and sync protocol post-quantum by construction. It is battle-tested in production by **Trezor Suite** ([Evolu Comparison](https://www.evolu.dev/docs/comparison); [FAUN.dev Evolu vs. Triplit](https://faun.dev/toolbox/evolu-vs-triplit/)).
2. **Triplit (`aspen-cloud/triplit`) — Full-Stack Syncing DB Now Facing Post-Acquihire Lifecycle Risk**: Runs a custom relational/tuple database on client (IndexedDB / memory) and server (SQLite, LMDB, Durable Objects, or memory) with live queries, per-attribute LWW conflict resolution, and JWT schema permission filters. However, Triplit **joined Supabase**, upstream commits slowed after **January 19, 2026**, and `triplit.dev` (docs and Cloud dashboard) **stopped resolving** in 2026 — turning Triplit into a high-risk dependency for greenfield adoption ([Aspen GitHub](https://github.com/aspen-cloud); [WhichDB Triplit](https://whichdb.com/triplit); [Evolu Comparison](https://www.evolu.dev/docs/comparison); [Kizuna Sync Compare](https://kizunasync.com/compare)).

## Architecture & Feature Comparison (2026)

| Dimension                       | Evolu (`evoluhq/evolu`)                                                                                                      | Triplit (`aspen-cloud/triplit`)                                                                                           | SQLite-Sync (Reference Contrast)                                                               |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| **License & Governance**        | **MIT** (client + Evolu Relay); single lead maintainer; ~1.9k stars (Oct 2026); production in **Trezor Suite**               | **AGPL-3.0**; ~3.1k stars; joined Supabase; last repo update Jan 19, 2026; `triplit.dev` stopped resolving                | **Apache-2.0** extension + Postgres side, but sync routes through **SQLite Cloud (CloudSync)** |
| **Client Storage & Query**      | **SQLite** (Wasm / React Native) + **Kysely** typed SQL                                                                      | IndexedDB / memory + custom TypeScript relational live query API                                                          | Ordinary **SQLite** tables (Swift, Android, Flutter, Expo, RN, Wasm)                           |
| **Server / Relay Architecture** | Stateless/opaque **Evolu Relay** (multi-relay; clients bridge changes between relays; zero server authority)                 | Full-stack **Triplit server** (SQLite, LMDB, Durable Objects, or memory) outside Postgres/Supabase RLS                    | CloudSync service bridging SQLite Cloud or self-hosted Postgres 15/17/18                       |
| **Sync & Conflict Model**       | **Range-based set reconciliation**; full history kept; **per-column LWW** timestamps                                         | WebSocket sync; **per-attribute LWW** register (not configurable per collection)                                          | CRDT merge extension; sync cost scales with delta                                              |
| **Encryption & Identity**       | **Always-on 256-bit symmetric E2EE** (post-quantum; no public-key exchange, no signatures); **keys/mnemonics, not accounts** | No built-in E2EE; server-enforced **JWT + per-collection schema filters** (e.g., `EXTERNAL_JWT_SECRET` for Supabase Auth) | Server-enforced partial sync & permissions; no host-blind E2EE                                 |
| **Backend DB Connector**        | **None** (device SQLite is primary)                                                                                          | **None** (data stays in Triplit server, not Postgres)                                                                     | **Yes** (PostgreSQL 15/17/18, Supabase, SQLite Cloud)                                          |

_Sources: [Evolu Comparison](https://www.evolu.dev/docs/comparison), [FAUN.dev Evolu vs. Triplit](https://faun.dev/toolbox/evolu-vs-triplit/), [FAUN.dev Evolu vs. SQLite-Sync](https://faun.dev/toolbox/evolu-vs-sqlite-sync/), [Aspen GitHub](https://github.com/aspen-cloud), [Kizuna Sync Compare](https://kizunasync.com/compare)._

## Design Trade-Offs & Failure Modes

- **Evolu's Post-Quantum Symmetric E2EE vs. Multi-User Authorization**: Avoiding asymmetric key exchange and signatures completely eliminates harvest-now-decrypt-later quantum decryption and backdated signature-forgery risks for single-owner multi-device sync. The direct trade-off is that **multi-user sharing and fine-grained per-row AuthZ/ReBAC are sharply limited** compared to server-authoritative engines (PowerSync, Zero) or capability-graph E2EE systems (Keyhive).
- **Evolu's Write Amplification & API Churn**: Every write to a synced table appends **one metadata row per changed column** and retains full history; neither Evolu nor Triplit publishes large-dataset or high-client-count throughput benchmarks. Evolu has also undergone multiple breaking major-version API changes since 2022 under a single lead maintainer ([FAUN.dev](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)).
- **Triplit's Vendor-Outage & AGPL-3.0 Trap**: Even though Triplit is self-hostable via Docker and supports pluggable Durable Objects/SQLite/LMDB storage, its Supabase acquihire, stalled commits, vanished `triplit.dev` docs/Cloud dashboard, and AGPL-3.0 license make adopting its bespoke query model a dead end when compared against MIT-licensed Evolu or actively maintained Postgres-backed engines (PowerSync, ElectricSQL `v1.5`, Zero `v1.0`).
- **Sync-Service Lock-In Warning (`SQLite-Sync`)**: While `SQLite-Sync` offers broad mobile/native SDKs (Swift, Android, Flutter, Wasm) and Apache-2.0 extensions, routing every sync path through SQLite Cloud's CloudSync dashboard reintroduces single-vendor operational lock-in that Evolu's multi-relay protocol explicitly avoids.

## Cross-Platform, Wasm & Android Implications

- **TypeScript-only bottleneck**: Both Evolu and Triplit are **TypeScript-only** (React, React Native, Svelte, Vue; Triplit also Angular). Neither ships a native Rust, Zig, or Kotlin/Swift SDK — meaning a Rust-core Android/desktop/Wasm app like `id` cannot directly link Evolu without either embedding a JS runtime or re-implementing Evolu's open wire/range-reconciliation protocol in Rust on top of `rusqlite`/Turso.
- **Browser SQLite Wasm + OPFS**: Evolu runs SQLite in the browser via Wasm and on mobile via React Native SQLite, aligning closely with our existing PowerSync/Turso OPFS notes while keeping local data portable as standard SQLite files.

## Concrete Relevance to `developing-today/code` (`id`, `atlas`, Cloudflare)

1. **Skip Triplit for All New Work**: Between its AGPL-3.0 license, stalled upstream maintenance after joining Supabase, and `triplit.dev` outage, Triplit should be formally marked **do-not-adopt** in `developing-today/code`.
2. **Adopt Evolu's Multi-Relay + Post-Quantum Symmetric Pattern as a Design Benchmark for `id`**: For `id`'s single-owner personal/device vaults (keys/mnemonics rather than central accounts, multi-relay range-based set reconciliation so users can switch relays or self-host a Cloudflare/homelab relay with zero data loss), Evolu's protocol design is directly instructive — even if `id` implements the sync core in Rust rather than adopting Evolu's TypeScript SDK.
3. **Keep Backend-Coupled Collaborative Data on PowerSync / ElectricSQL / Zero / Turso**: For `atlas` and multi-user relational data requiring ReBAC/SpiceDB enforcement or Postgres integration, Evolu's lack of a backend DB connector and limited multi-user sharing means it complements — rather than replaces — our server-backed SQLite/Postgres sync stack.

## Verification & Source Classification

- **Verified facts**: Evolu is MIT-licensed (client + Evolu Relay), TypeScript-based with SQLite (Wasm/React Native) and Kysely, uses always-on 256-bit symmetric E2EE with no public-key key exchange and no signatures, syncs via multi-relay range-based set reconciliation, keeps full history with per-column LWW, and runs in production in Trezor Suite; Triplit is AGPL-3.0 (~3.1k stars, last updated Jan 19, 2026), joined Supabase, uses client IndexedDB/memory and server SQLite/LMDB/Durable Objects/memory with per-attribute LWW and JWT schema filters outside Postgres RLS, and `triplit.dev` stopped resolving in 2026; SQLite-Sync is Apache-2.0 with CloudSync dependency.
- **Unverified / absent benchmarks**: Neither Evolu nor Triplit publishes audited throughput/latency benchmarks for large datasets or high concurrent client counts (explicitly noted by FAUN.dev Oct 2026 reviews).
- **Speculation / synthesis**: Re-implementing Evolu-style multi-relay range reconciliation with 256-bit symmetric E2EE in Rust on top of SQLite/Turso for `id`.

## Primary Sources

- [Evolu Docs — Local-First Comparison (Post-Quantum Symmetric E2EE, Multi-Relay Range Reconciliation, Triplit Outage)](https://www.evolu.dev/docs/comparison)
- [FAUN.dev — Evolu vs. Triplit: Local-First Databases Comparison (2026)](https://faun.dev/toolbox/evolu-vs-triplit/)
- [FAUN.dev — Evolu vs. SQLite-Sync: Comparison (2026)](https://faun.dev/toolbox/evolu-vs-sqlite-sync/)
- [Aspen (`aspen-cloud`) GitHub Organization — `triplit` Repository Metadata](https://github.com/aspen-cloud)
- [WhichDB — Triplit Overview & Supabase Acquisition Reference](https://whichdb.com/triplit)
- [Kizuna Sync — Local-First Sync Engines Comparison (Triplit Auth/Storage/RLS Analysis, Oct 8, 2026)](https://kizunasync.com/compare)
