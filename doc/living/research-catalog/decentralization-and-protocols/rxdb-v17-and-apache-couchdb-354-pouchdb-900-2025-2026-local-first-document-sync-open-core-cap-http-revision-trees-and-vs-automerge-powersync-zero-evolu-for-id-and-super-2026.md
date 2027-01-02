# RxDB (`v17`, 2026) & Apache CouchDB (`3.5.4`) / Apache PouchDB (`9.0.0`, Incubating): Open-Core vs. Pure-OSS Local-First Document Sync, HTTP Revision-Tree Replication & Comparison vs. Automerge, Loro, PowerSync, Zero, and Evolu

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b199-v1`
- **Status**: `r2` deep-dive reference (verified against 2025–2026 Apache Software Foundation records, RxDB documentation, and independent sync-engine analyses as of December 2026)
- **Scope**: **RxDB `v17`** (March 2026, Apache-2.0 open-core reactive JS/TS database) and **Apache CouchDB `3.5.4` + Apache PouchDB `9.0.0`** (entered Apache Incubator April 15, 2025) in the post-2025 local-first landscape—following the **September 30, 2025 shutdown of MongoDB Atlas Device Sync (Realm)** and the **August 11, 2026 Databricks acquisition of ElectricSQL**—contrasted against [Automerge / Loro / Yjs](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md), [PowerSync](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md), [Zero & ElectricSQL](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md), [Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), and [TinyBase](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md) for **`id`** and **`super`**.

---

## 1. Executive Summary & Architectural Verdict

Between late 2025 and late 2026, the commercial local-first sync market saw major churn: **MongoDB shut down Atlas Device Sync (Realm) on September 30, 2025** (leaving Realm SDK v20+ local-only), **ElectricSQL joined Databricks on August 11, 2026** and wound down Electric Cloud, and **Replicache moved to maintenance mode** in favor of Zero ([Frenchy Digital, Sep 14, 2026](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026); [RxDB ElectricSQL Analysis, May 2026](https://rxdb.info/articles/alternatives/electricsql-alternative.html)). Against that backdrop, the oldest open-protocol document-sync lineage (**Apache CouchDB + Apache PouchDB**) and its modern reactive TypeScript descendant (**RxDB `v17`**) remain battle-tested, backend-agnostic workhorses.

For **`id`**, **`super`**, and **`developing-today/code`**:

1. **Treat CouchDB/PouchDB as the canonical reference for HTTP-native, resumable document replication—not as our primary E2EE P2P engine**: CouchDB `3.5.4` + PouchDB `9.0.0` (now under Apache Incubator governance since April 15, 2025) are 100% Apache-2.0 with zero commercial paywalls, deterministic revision-tree conflict retention, and plain-HTTP/JSON sync that traverses every proxy and CDN. However, CouchDB is server-mediated (not native P2P/NAT-traversed), lacks built-in zero-knowledge E2EE, and requires Erlang cluster operations.
2. **Watch RxDB `v17`'s open-core commercial boundary carefully**: RxDB offers best-in-class reactive TypeScript ergonomics (RxJS Observables, Event-Reduce incremental queries, SharedWorker multi-tab leader election, and pluggable HTTP/GraphQL/CouchDB/WebRTC/**NATS** replication), but its **Apache-2.0 core caps collections at 13** and places premium storage/optimization features behind paid Pro/Pro Plus tiers (~€1,300–€2,000/yr) ([Frenchy Digital, Sep 14, 2026](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)).
3. **Keep our core `id` sync plane on Rust/Wasm-native E2EE CRDTs (`Automerge 3.6` / `Loro` / `Evolu` + `Iroh`)**, while borrowing **RxDB's Event-Reduce & SharedWorker leader-election patterns** for browser multi-tab UX and **CouchDB's checkpointed HTTP pull/push protocol** where a simple REST/Cloudflare fallback sync path is needed.

---

## 2. RxDB (`v17`, March 2026): Reactive Local-First JS/TS Database

### 2.1 Architecture & Capabilities

Created in 2016 and reaching **`v17` in March 2026** (23,449 GitHub stars as of December 10, 2026), **RxDB** is a client-side reactive NoSQL document database targeting browsers, Node.js, Electron, React Native, Capacitor, Deno, and Bun ([RxDB ElectricSQL Analysis](https://rxdb.info/articles/alternatives/electricsql-alternative.html); [Frenchy Digital](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)):

- **Pluggable Storage Backends**: Decouples the query/reactivity engine from storage, supporting **IndexedDB**, **OPFS**, **SQLite** (native in React Native / desktop / Wasm), in-memory, and **SharedWorker** storage.
- **Event-Reduce Incremental Reactivity**: Queries return RxJS Observables; instead of re-executing full storage scans on every write, RxDB's **Event-Reduce** engine computes updated query result sets incrementally from the change-event stream ([RxDB Meteor Comparison, Dec 17, 2026](https://rxdb.info/articles/alternatives/meteor-alternative.html)).
- **Multi-Tab Coordination & Leader Election**: Built-in browser leader election ensures that background replication runs in **exactly one tab per origin**, while SharedWorker/broadcast channels keep all open tabs instantaneously consistent ([RxDB Offline Database Guide, Dec 16, 2026](https://rxdb.info/articles/offline-database.html)).
- **Backend-Agnostic Bidirectional Replication**: Ships a minimal checkpoint-based pull/push protocol with plugins for **HTTP/REST, GraphQL, CouchDB, WebRTC, Firestore, Supabase, and NATS**, plus custom conflict handler functions and an optional CRDT plugin for deterministic counters/sets.

### 2.2 Open-Core License Boundary & Trade-Offs

- **Apache-2.0 Core vs. Commercial Tiers**: While RxDB's core is Apache-2.0, the free open-source tier is **capped at 13 collections**, and advanced production plugins/storages are monetized via RxDB Premium / Pro / Pro Plus (~€1,300–€2,000/year) ([Frenchy Digital, Sep 14, 2026](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026)).
- **JS/TS-Centric Runtime**: Unlike `Automerge`, `Loro`, or `PowerSync`'s Rust SQLite core, RxDB is a JavaScript/TypeScript engine—meaning native Rust/Roc/Android (non-React-Native) apps cannot share the same local database binary without embedding a JS runtime.

---

## 3. Apache CouchDB (`3.5.4`) & Apache PouchDB (`9.0.0`, Incubating)

### 3.1 Governance & 2025–2026 Status

- **Apache CouchDB (`3.5.4`)**: Mature Erlang-based, append-only crash-resistant document database under Apache-2.0 (single-node to multi-node cluster with identical HTTP/JSON APIs). Note: legacy `show` and `list` design functions have been deprecated since 3.0 and are slated for removal in CouchDB 4.0 ([php[architect], Dec 22, 2026](https://phparch.com/blog/couchdb-the-database-you-talk-to-over-http-and-why-we-use-it-for-mobile)).
- **Apache PouchDB (`9.0.0`, Apache Incubator)**: PouchDB formally entered the **Apache Incubator on April 15, 2025**, bringing the browser/Node/mobile JavaScript implementation under the same ASF umbrella as CouchDB ([ASF Board Minutes, Jun 17, 2026](https://www.apache.org/foundation/board/minutes/2026/board_minutes_2026_06_17.html)).

### 3.2 The CouchDB HTTP Replication Protocol & Revision-Tree Conflict Model

- **Zero-Driver HTTP/JSON Protocol**: Clients talk plain HTTP (`_changes`, `_revs_diff`, `_bulk_docs`) using the same `_id` / `_rev` document contract and Mango declarative `find()` queries on both PouchDB and CouchDB ([Apache CouchDB](https://couchdb.apache.org/); [php[architect], Dec 22, 2026](https://phparch.com/blog/couchdb-the-database-you-talk-to-over-http-and-why-we-use-it-for-mobile)).
- **Multi-Primary, Resumable & Non-Destructive**: Any replica can accept offline writes and resume incrementally from the last checkpoint on flaky mobile links. When two offline devices edit the same document, CouchDB's revision tree deterministically selects the **identical winning `_rev` on every replica** while retaining losing conflict revisions (`_conflicts`) so applications never silently drop data.
- **Failure Modes**: Unbounded revision-tree growth if conflicts are never compacted/resolved; document-level granularity (not fine-grained character/field CRDT merging); and plaintext server visibility unless payloads are encrypted client-side before replication (which disables server-side Mango indexing).

---

## 4. Comparison Matrix: 2026 Local-First Sync Landscape

| Engine                                       | License / Commercial Model                                                | Local Storage                                          | Sync / Conflict Model                                                                                                                                                          | E2EE & P2P                              | Fit for `id` / `super`                                                                                                                                                                                                     |
| :------------------------------------------- | :------------------------------------------------------------------------ | :----------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RxDB (`v17`)**                             | Apache-2.0 open-core (**13-collection cap**; Pro ~€1.3k–€2k/yr)           | IndexedDB, OPFS, SQLite, SharedWorker                  | Checkpoint pull/push (HTTP, GraphQL, CouchDB, WebRTC, **NATS**); custom handler / optional CRDT                                                                                | App-level encryption; WebRTC P2P plugin | Strong JS/TS web reference; avoid open-core lock-in for `id` core                                                                                                                                                          |
| **Apache CouchDB `3.5.4` + PouchDB `9.0.0`** | **100% Apache-2.0** (ASF + Incubator)                                     | IndexedDB / SQLite (PouchDB) ↔ Erlang B-tree (CouchDB) | Plain HTTP multi-primary checkpoint sync + deterministic revision-tree conflicts                                                                                               | No native E2EE or NAT-traversed P2P     | Clean pure-OSS HTTP sync reference; heavy Erlang ops for `fleet`                                                                                                                                                           |
| **Automerge `3.5`–`3.6` / Loro `1.20`**      | MIT / Apache-2.0 (Rust + Wasm)                                            | `redb` / SQLite / OPFS                                 | Fine-grained CRDTs + Keyhive E2EE + Iroh P2P ([sibling](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)) | Native E2EE & P2P                       | **Primary fit for `id`**                                                                                                                                                                                                   |
| **PowerSync / Zero / ElectricSQL**           | FSL/Apache-2.0 (PowerSync); OSS (Zero/Electric; Electric Cloud shut down) | Embedded SQLite / PGlite / cache                       | Relational Postgres sync streams / shapes (Electric = read-path only)                                                                                                          | Server-trusted                          | Strong fit for server-backed relational `super` apps ([sibling](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)) |
| **Evolu**                                    | MIT (TypeScript + SQLite)                                                 | OPFS / SQLite                                          | RBSR multi-relay + E2EE + PQC symmetric sync ([sibling](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md))                                      | Native E2EE                             | Strong lightweight E2EE SQLite reference                                                                                                                                                                                   |

---

## 5. Concrete Takeaways for `id` & `super`

1. **Adopt Browser Leader Election + SharedWorker Replication**: RxDB's single-leader-tab replication architecture prevents duplicate WebSocket/Iroh/HTTP sync loops when users open multiple `id` or `super` web tabs against the same OPFS/IndexedDB store.
2. **Adopt Incremental Event-Reduce Subscriptions**: Computing reactive UI query deltas directly from local commit/change streams avoids expensive full SQLite/CRDT re-queries on every keystroke or incoming sync frame.
3. **Avoid Open-Core Collection Caps & Hosted-Only Sync Lock-In**: The 2025–2026 shutdowns of MongoDB Atlas Device Sync and Electric Cloud reinforce why `id` and `super` must build on **100% open-source, self-hostable Rust/Wasm protocols** (`Automerge`, `Iroh`, `Evolu` RBSR, or plain-HTTP checkpoint sync) with zero proprietary server dependencies.

---

## 6. Sources & References

1. [Frenchy Digital — Offline-First Mobile Architecture: The 2026 Guide (Sep 14, 2026)](https://frenchydigital.com/blog/offline-first-mobile-architecture-2026) — Verified RxDB `v17` (Mar 2026), 13-collection Apache-2.0 cap & €1,300–€2,000/yr Pro tiers, MongoDB Atlas Device Sync Sep 30, 2025 shutdown, ElectricSQL Aug 11, 2026 Databricks acquisition, and Replicache maintenance-mode status.
2. [RxDB — ElectricSQL Alternative Analysis (May 2026 / Updated Dec 2026)](https://rxdb.info/articles/alternatives/electricsql-alternative.html) — Verified RxDB pluggable storages (IndexedDB, OPFS, SQLite), NATS/WebRTC/CouchDB/GraphQL/HTTP replication handlers, and Dec 10, 2026 GitHub star count (23,449).
3. [RxDB — Offline Database & Multi-Tab Leader Election Guide (Updated Dec 16, 2026)](https://rxdb.info/articles/offline-database.html) — Verified multi-tab consistency and single-tab leader-elected replication.
4. [RxDB — Meteor Alternative & Event-Reduce Architecture (Updated Dec 17, 2026)](https://rxdb.info/articles/alternatives/meteor-alternative.html) — Verified Event-Reduce incremental query updates, SharedWorker storage, and optional CRDT plugin.
5. [php[architect] — Apache CouchDB `3.5.4` & PouchDB `9.0.0` for Mobile (Dec 22, 2026)](https://phparch.com/blog/couchdb-the-database-you-talk-to-over-http-and-why-we-use-it-for-mobile) — Verified CouchDB `3.5.4`, PouchDB `9.0.0`, deterministic revision-tree conflict retention, Mango `find()`, and `show`/`list` deprecation ahead of CouchDB 4.0.
6. [Apache Software Foundation — Board Minutes (Jun 17, 2026)](https://www.apache.org/foundation/board/minutes/2026/board_minutes_2026_06_17.html) — Verified PouchDB entry into the Apache Incubator on April 15, 2025.
7. [Apache CouchDB Official Site](https://couchdb.apache.org/) — Verified HTTP/JSON API, append-only crash-resistant storage, and cluster replication architecture.

### Related Sibling Catalog References

- [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6` CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
- [Automerge `3.6` / Repo `3.0` GA, Keyhive, Subduction & Iroh `1.0` (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [PowerSync (2025–2026): Sync Streams GA & Rust SQLite Core vs. ElectricSQL, Zero & Evolu](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)
- [Zero `1.0` & ElectricSQL `1.6.4` (2026): Postgres Sync, Databricks Cloud Shutdown & CRDT Boundary](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md)
- [Evolu: Local-First E2EE SQLite, RBSR Multi-Relay & Symmetric PQC Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
- [TinyBase `v5.4`–`v7` (2025–2026): Reactive `MergeableStore`, LWW CRDT & Cloudflare Durable Objects](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md)
