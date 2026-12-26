# PowerSync (2025–2026): Apache 2.0 Relicensing, Sync Streams GA, Managed/Raw Tables, and Rust `powersync-sqlite-core` `0.5.4` vs. ElectricSQL `1.6`, Zero `1.0`, LiveStore, and Evolu for `id` and `Super`

- **Category:** Decentralization & Protocols (`Research Library Lane 2`)
- **Status:** Deep-dive reference (verified December 2026)
- **Tracking:** `Refs #20785`
- **Target Systems:** `id` (local-first Rust/Android/Web app sync boundary), `Super` (Postgres-backed multi-device client state), `Launchpad` (offline-capable client tooling)
- **Related Catalog Entries:**
  - [Zero `1.0` and ElectricSQL `1.6.4` (2026): Postgres Sync, Databricks Cloud Shutdown, and CRDT Boundary for `id` and `Super`](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md)
  - [LiveStore: Event-Sourced SQLite Local-First Sync & Cloudflare Architecture (2026)](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
  - [Evolu: Local-First E2EE SQLite, RBSR Multi-Relay, and Symmetric PQC Sync (2026)](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
  - [TinyBase `v5.4`–`v7` (2025–2026): Reactive Local-First `MergeableStore`, LWW CRDT, and Cloudflare Durable Objects](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md)
  - [Automerge `3.6`, Repo `3.0` GA, Keyhive, Subduction, and Iroh `1.0` (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
  - [Iroh `1.0` (June 2026): Wire/API Stability, QNT NAT Traversal, and Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)

## 1. Executive Summary

Between January 2025 and December 2026, **PowerSync** transitioned from a source-available (FSL), Sync-Rules-driven mobile offline engine into a fully **Apache 2.0 open-source** (as of **November 3, 2026**), Rust-accelerated, SQLite-native sync platform spanning mobile, desktop, and OPFS-backed web apps. That licensing shift lands at an inflection point in the local-first SQLite ecosystem: with ElectricSQL joining Databricks and winding down its hosted cloud ([Kanopy Labs, Dec 7, 2026](https://kanopylabs.com/blog/electric-sql-vs-powersync-vs-livestore-local-first)), PowerSync Open Edition now stands out as the most mature, permissively licensed, bidirectional SQLite-to-Postgres/MongoDB sync service for self-hosted deployments.

Four concrete 2025–2026 milestones define PowerSync's current architecture:

1. **Apache 2.0 relicensing of `PowerSync Service` (Nov 3, 2026):** Core server features moved from the Functional Source License (FSL) to Apache 2.0, matching the Apache 2.0 client SDKs while keeping only Cloud/Enterprise dashboard and premium features commercial ([PowerSync FSL Notice](https://powersync.com/legal/fsl); [PowerSync Licensing & Terms](https://powersync.com/legal/licensing-terms)).
2. **Sync Streams GA (May 14, 2026):** Replaced rigid upfront Sync Rules with plain-SQL partial-sync streams supporting on-demand client subscriptions, `auto_subscribe: true` offline parity, multi-tab lifecycle isolation, per-subscription caching TTLs, `JOIN`s, subqueries, and Global CTEs ([Sync Streams GA](https://releases.powersync.com/announcements/sync-streams-are-now-generally-available)).
3. **Managed Tables Beta (Dec 7, 2026) & Raw Tables:** Eliminated the historical JSON-view read penalty by syncing directly into native SQLite tables—delivering **2x to 9x faster** local aggregate and large-list queries in PowerSync's simulated benchmarks and real-app reports ([Managed Tables Beta](https://releases.powersync.com/announcements/managed-tables-for-faster-local-queries-beta)).
4. **Rust `powersync-sqlite-core` `0.4.x` -> `0.5.4` (Dec 7, 2026):** Consolidated cross-platform SQLite sync logic into a Rust core extension (MSRV Rust `1.96.0`, SBOM + artifact attestations, `UPSERT`-based row updates preserving `rowid` and `UPDATE` triggers) and drove a wave of native SDK upgrades—including Chromium `OPFSWriteAheadVFS` concurrent WAL reads on web and a pure-Swift SDK rewrite ([powersync-sqlite-core Releases](https://github.com/powersync-ja/powersync-sqlite-core/releases); [May 2026 Changelog](https://powersync.com/blog/powersync-changelog-may-2026)).

For `developing-today/code`, PowerSync is a strong candidate for **`Super`** (and any Postgres-authoritative client apps needing offline SQLite + server-validated writes), while **`id`** should retain its **Iroh + Willow/Automerge/Keyhive** stack because PowerSync is strictly client-server and requires the sync service to read plaintext WAL/database rows to compute Sync Streams.

## 2. Architecture & Evolution (2024–2026)

### 2.1 End-to-End Bidirectional Sync Topology

PowerSync splits the read (download) and write (upload) paths cleanly ([PowerSync Open Edition Release](https://powersync.com/blog/powersync-open-edition-release); [Kanopy Labs, Dec 2026](https://kanopylabs.com/blog/electric-sql-vs-powersync-vs-livestore-local-first)):

- **Download path (authoritative DB -> client SQLite):** `PowerSync Service` (Node.js) tails the source database's change stream (e.g., Postgres logical replication WAL via a `pgwire` fork; production support for Postgres and MongoDB, with MySQL and SQL Server in beta), evaluates Sync Streams/Rules to partition rows into logical **sync buckets**, persists buckets in internal storage, and streams incremental deltas to clients over **RSocket/WebSockets** or **HTTP streaming** (including NDJSON-HTTP on native platforms).
- **Self-hosted bucket storage without MongoDB:** Historically, self-hosting `PowerSync Service` required running a MongoDB instance solely to store sync buckets. On **January 15, 2025** (`PowerSync Service v1.3.8`), PowerSync introduced **Postgres for sync bucket storage**, allowing self-hosted stacks to run entirely on Postgres without operating a separate MongoDB cluster ([Postgres Bucket Storage Announcement](https://releases.powersync.com/announcements/introducing-postgres-for-sync-bucket-storage)).
- **Upload path (local SQLite -> app backend -> authoritative DB):** Local client writes commit immediately into embedded SQLite and enqueue CRUD operations in a local upload queue. The SDK invokes a developer-supplied uploader callback (split into `Authenticator` and `MutationUploader` protocols in newer SDKs like `powersync-swift 1.17.0` to support download-only or upload-only modes) that sends mutations to the application's own backend API. The backend validates authorization/business rules and writes to Postgres; the resulting WAL change flows back down through `PowerSync Service` with a **write checkpoint** so the client knows its local mutation is durable upstream.

### 2.2 Sync Streams GA (May 14, 2026)

Legacy Sync Rules pre-synced a user's entire dataset on connect, which worked for small mobile offline workloads but broke down for multi-tab web apps needing contextual, just-in-time subsets ([2025 Roadmap Update, Jan 5, 2026](https://powersync.com/blog/2025-powersync-roadmap-update)). **Sync Streams**, promoted to **GA on May 14, 2026** ([Sync Streams GA](https://releases.powersync.com/announcements/sync-streams-are-now-generally-available)), redesigned partial sync around five primitives:

- **On-demand & offline-first unification:** Define streams once on the server and subscribe from client UI components with dynamic parameters, or set `auto_subscribe: true` to preserve upfront offline-first syncing on connect.
- **Multi-tab lifecycle isolation:** Two browser tabs viewing the same list subscribe independently; closing one tab does not evict data needed by the other.
- **Per-subscription caching TTL:** Subscriptions retain synced rows in local SQLite for a configurable TTL after unsubscribing so back-navigation renders instantaneously.
- **Plain-SQL expressiveness:** Supports `JOIN`s, CTEs, **Global CTEs** reusable across all streams (`#567`), inline parameter subqueries, and multiple queries per stream—plus type-safe generated client wrappers and source-offset compiler diagnostics.
- **UI bindings:** First-party integrations for React, Vue/Nuxt, **Kotlin Compose**, and TanStack React Query (`useQuery` / `useQueries`).

### 2.3 From JSON Views to Raw Tables & Managed Tables (Dec 2026)

Historically, PowerSync stored synced rows as JSON blobs inside internal tables (`ps_data__*` and `ps_untyped`) exposed through generated SQLite views. While flexible for schemaless evolution, JSON extraction imposed significant CPU overhead on large scans and aggregations.

- **Raw Tables:** Allow developers to sync directly into user-defined native SQLite tables (`RawTable`) with full control over SQLite column types, foreign-key constraints, and secondary indexes. As of May 2026, `put` and `delete` statements are inferred automatically from `tableName`, and local-only columns are supported ([May 2026 Changelog](https://powersync.com/blog/powersync-changelog-may-2026); [.NET SDK GA, Nov 23, 2026](https://releases.powersync.com/announcements/net-client-sdk-is-generally-available)).
- **Managed Tables (Beta, Dec 7, 2026):** Store synced rows in native SQLite tables while PowerSync handles `CREATE TABLE` and schema migrations automatically. PowerSync reports **2x to 9x faster** query execution on large lists and aggregates across simulated benchmarks and real production app reports ([Managed Tables Beta](https://releases.powersync.com/announcements/managed-tables-for-faster-local-queries-beta)). _(Note: vendor-reported range; validate on `Super`/`id` schemas before adopting.)_

## 3. Rust `powersync-sqlite-core` (`0.4.10`–`0.5.4`) & Cross-Platform Implications

PowerSync's client architecture has converged on **`powersync-sqlite-core`**, a shared Rust SQLite loadable/static extension that owns checkpoint application, diffing, and local state management ([powersync-sqlite-core Releases](https://github.com/powersync-ja/powersync-sqlite-core/releases)):

| Release      | Date         | Key Changes in `powersync-sqlite-core`                                                                                                                                                                                                                                                                                                                                            | Platform / Engineering Impact                                                                                                                                                |
| :----------- | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.5.1`** | Jul 27, 2026 | Added explicit checkpoint requests for protecting local writes & "wait until synced" (`#198`); required SDK-managed transactions (breaking, `#191`); microsecond sync timestamps (`#183`); removed legacy `powersync_operations` virtual table (`#182`) and `FlushFileSystem` (`#202`); bumped MSRV to **Rust `1.96.0`** (`#184`); separate Android soname for Dart SDK (`#204`). | Cleans out legacy virtual-table overhead and establishes explicit write-checkpoint barriers across all SDKs.                                                                 |
| **`v0.5.3`** | Fall 2026    | Added SBOM generation and artifact attestations (`#212`); surfaced underlying SQL statements in error messages (`#211`); fixed `tx_id` mismatch for insert-only tables (`#214`); audited Rust dependencies (`#213`).                                                                                                                                                              | Improves supply-chain verifiability and production SQL debugging.                                                                                                            |
| **`v0.5.4`** | Dec 7, 2026  | Replaced `REPLACE INTO` with SQLite **`UPSERT`** when applying synced rows to `ps_data__*` and `ps_untyped` (`#236`); switched Swift SPM publishing to a GitHub App (`#231`).                                                                                                                                                                                                     | Synced updates now preserve `rowid` and fire SQLite `UPDATE` triggers (instead of `DELETE` + `INSERT`), eliminating spurious trigger churn in reactive UIs and diff engines. |

### Cross-Platform, Android, and Web/Wasm Posture

- **Web / Wasm (OPFS + WAL):** Web SDK `v1.38.0` shipped **`OPFSWriteAheadVFS`**, a synchronous Origin Private File System VFS using SQLite WAL mode so multiple read queries execute in parallel without blocking on writes (currently Chromium-only because it depends on OPFS `readwrite-unsafe` mode; standard OPFS defaults on Chrome and Firefox) ([May 2026 Changelog](https://powersync.com/blog/powersync-changelog-may-2026)).
- **Android / Kotlin & Flutter:** Kotlin Compose bindings integrate directly with Sync Streams; Dart/Flutter SDK `v2.0` consolidated into a single `powersync` package with a Rust-backed connection pool, multi-isolate support, and built-in SQLite encryption.
- **Apple / Swift & .NET:** Swift SDK `v1.14.0`–`v1.17.0` dropped the Kotlin XCFramework wrapper in favor of a pure-Swift implementation backed by `powersync-sqlite-core 0.5.4` ([powersync-swift CHANGELOG](https://github.com/powersync-ja/powersync-swift/blob/main/CHANGELOG.md)). The `.NET` SDK reached GA on November 23, 2026.
- **Native Rust SDK status:** While `powersync-sqlite-core` itself is Rust and powers the cross-language client core, a standalone ergonomic Rust/C/C++ client SDK remains on the roadmap rather than GA ([PowerSync Roadmap](https://roadmap.powersync.com/c/101-postgres-for-bucket-storage)).

## 4. Failure Modes & Architectural Trade-Offs

1. **Consistent-checkpoint head-of-line blocking:** PowerSync prioritizes strict causal consistency: local views update only when a complete checkpoint finishes downloading **and** all pending local writes have been uploaded, acknowledged, and echoed back via write checkpoints. PowerSync explicitly notes two failure modes from this design: (a) large initial syncs (e.g., ~1M rows) can keep data invisible for minutes while downloading, and (b) continuous rapid local mutations (such as collaborative rich-text typing) block incoming remote updates until the local write stream pauses ([PowerSync Roadmap](https://roadmap.powersync.com/c/101-postgres-for-bucket-storage)). Incremental `sync_local` is still an engineering proposal (`Discussion #178`).
2. **No zero-knowledge E2EE or P2P mesh:** Because `PowerSync Service` inspects database rows server-side to evaluate SQL Sync Streams and populate buckets, it cannot operate as a blind zero-knowledge relay. Any true E2EE collaboration requires client-side opaque ciphertext payloads (losing server-side SQL filtering) or a dedicated E2EE sync protocol like Evolu or Automerge + Keyhive.
3. **Custom backend conflict resolution:** PowerSync intentionally delegates write validation and conflict resolution to the developer's backend API. This preserves authoritative server invariants (a win for `Super`), but means offline multi-writer conflicts are last-write-wins or custom-merged unless you layer a CRDT on top.
4. **Attachment memory ceiling:** PowerSync's attachment sync queue currently loads full files into JS memory on web/JS targets (streaming attachments remain an open proposal, `Discussion #968` — [May 2026 Changelog](https://powersync.com/blog/powersync-changelog-may-2026)).
5. **Chromium-only `OPFSWriteAheadVFS`:** Parallel web reads via `OPFSWriteAheadVFS` rely on `readwrite-unsafe` OPFS handles, which are Chromium-only as of late 2026; Firefox and Safari fall back to single-writer serialization.

## 5. Comparative Matrix: Local-First SQLite & Sync Engines (Late 2026)

| Dimension                     | PowerSync (Dec 2026)                                                  | ElectricSQL `1.6.4`                                   | Zero `1.0`                            | LiveStore `0.5`                                | Evolu                                      |
| :---------------------------- | :-------------------------------------------------------------------- | :---------------------------------------------------- | :------------------------------------ | :--------------------------------------------- | :----------------------------------------- |
| **Server License / Hosting**  | **Apache 2.0** (Open Edition as of Nov 3, 2026) + Cloud               | Apache 2.0; hosted cloud winding down post-Databricks | Apache 2.0 / self-hostable            | MIT; Cloudflare DO friendly                    | MIT; self-hostable blind relays            |
| **Sync Direction**            | **Bidirectional** (WAL download + queued backend upload)              | **Read-path only** (shapes); writes via app API       | Bidirectional (custom mutators + ZQL) | Bidirectional event log + SQLite materializers | Bidirectional E2EE CRDT (RBSR multi-relay) |
| **Client Store**              | Embedded SQLite (Managed/Raw Tables, Rust core `0.5.4`)               | TanStack DB / PGlite / TS client                      | IndexedDB / SQLite (ZQL cache)        | Embedded SQLite (event-sourced)                | Embedded SQLite (E2EE)                     |
| **Backend DBs**               | Postgres, MongoDB (+ MySQL, SQL Server beta); Postgres bucket storage | Postgres                                              | Postgres                              | Event store (Cloudflare DO / SQLite)           | Stateless/blind relay (no central SQL DB)  |
| **Zero-Knowledge E2EE / P2P** | No (server evaluates SQL Sync Streams)                                | No (server evaluates Shapes)                          | No (server evaluates queries)         | Optional app-level only                        | **Yes** (client-side E2EE + symmetric PQC) |
| **Best Fit in Repo**          | **`Super`** (Postgres-backed multi-device/mobile offline apps)        | Web-first Postgres read caches                        | Low-latency web apps on Postgres      | Event-sourced Cloudflare DO apps               | **`id`** reference pattern for E2EE SQLite |

## 6. Concrete Relevance to `id`, `Super`, and `Launchpad`

1. **`Super` (strong fit for Postgres-backed client sync):** With `PowerSync Service` relicensed to **Apache 2.0** and supporting **Postgres bucket storage** (eliminating MongoDB), `Super` can self-host a single-DB-family sync tier alongside Postgres—gaining offline Android/iOS/web SQLite via Sync Streams GA and Managed Tables while keeping all write authorization and business invariants in `Super`'s backend API.
2. **`id` (keep on Iroh + Willow / Automerge / Keyhive):** Do **not** adopt PowerSync as `id`'s core sync engine. `id` targets decentralized, peer-to-peer, zero-knowledge E2EE sync across devices without a trusted plaintext Postgres control plane—precisely where PowerSync's server-evaluated Sync Streams and checkpoint-blocking write barrier are misaligned. However, `powersync-sqlite-core`'s **`UPSERT`-instead-of-`REPLACE INTO` pattern (`#236`)** and **Chromium `OPFSWriteAheadVFS`** are directly reusable engineering patterns for `id`'s local SQLite/Wasm persistence layer.
3. **High-frequency collaborative editing boundary:** If `Super` or `Launchpad` ever pairs PowerSync with real-time character-level co-editing, route ephemeral/high-frequency collaborative buffers through a dedicated CRDT channel (Automerge/Loro/Yjs) rather than PowerSync's write-checkpoint queue to avoid checkpoint-blocking stalls.

## 7. Primary Sources

- [PowerSync — Sync Streams Are Now Generally Available (May 14, 2026)](https://releases.powersync.com/announcements/sync-streams-are-now-generally-available)
- [PowerSync — Managed Tables for Faster Local Queries (Beta, Dec 7, 2026)](https://releases.powersync.com/announcements/managed-tables-for-faster-local-queries-beta)
- [PowerSync — Functional Source License Notice (Apache 2.0 relicense effective 2026-11-03)](https://powersync.com/legal/fsl)
- [PowerSync — Licensing & Terms Overview](https://powersync.com/legal/licensing-terms)
- [PowerSync — Changelog: May 2026 (June 9, 2026)](https://powersync.com/blog/powersync-changelog-may-2026)
- [PowerSync — Introducing Postgres for Sync Bucket Storage (Jan 15, 2025)](https://releases.powersync.com/announcements/introducing-postgres-for-sync-bucket-storage)
- [PowerSync — .NET Client SDK Is Generally Available (Nov 23, 2026)](https://releases.powersync.com/announcements/net-client-sdk-is-generally-available)
- [GitHub — `powersync-ja/powersync-sqlite-core` Releases (`v0.4.10`–`v0.5.4`, Dec 7, 2026)](https://github.com/powersync-ja/powersync-sqlite-core/releases)
- [GitHub — `powersync-ja/powersync-swift` `CHANGELOG.md` (`v1.17.0`, Dec 3, 2026)](https://github.com/powersync-ja/powersync-swift/blob/main/CHANGELOG.md)
- [PowerSync — 2025 PowerSync Roadmap Update (Jan 5, 2026)](https://powersync.com/blog/2025-powersync-roadmap-update)
- [PowerSync Roadmap — Postgres for Bucket Storage & Consistency Trade-Offs](https://roadmap.powersync.com/c/101-postgres-for-bucket-storage)
- [Kanopy Labs — Electric SQL vs PowerSync vs LiveStore: Local-First Sync 2026 (Updated Dec 7, 2026)](https://kanopylabs.com/blog/electric-sql-vs-powersync-vs-livestore-local-first)
