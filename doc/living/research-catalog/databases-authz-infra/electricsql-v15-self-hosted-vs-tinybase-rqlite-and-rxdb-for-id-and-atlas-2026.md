# ElectricSQL `v1.5` Self-Hosted vs. TinyBase, `rqlite` & RxDB for `id` & `atlas`

- **Slug**: `electricsql-v15-vs-tinybase-rqlite-rxdb-starter`
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Batch**: `lane4-b049` (`research-library-lane4-b049-v1`)
- **Status**: `r2` (Deep Research & Comparative Architecture Synthesis)
- **Last Researched**: 2026-12-28
- **Next Refresh**: 2027-06-28
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [ElectricSQL (`v1.0`–`v1.5+`, 2025–Dec 2026) Deep Dive](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [rqlite (`v9`–`v10.10.2`, 2025–2026) Deep Dive](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [Cloudflare Workers VPC, Hyperdrive & D1 Sessions Consistency](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
  - [CloudNativePG (`1.28`–`1.30`) with `pgvector` & LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)

## 1. Executive Decision Summary

Choosing a synchronization and replication tier for `developing-today/code` requires separating **three fundamentally different problem classes** that are frequently conflated under the "local-first / distributed SQLite" umbrella:

1. **CDN-cacheable PostgreSQL read fan-out** (**ElectricSQL `v1.5+`**, self-hosted Elixir/OTP): Streams filtered PostgreSQL subsets (**Shapes**) over immutable HTTP log chunks (`GET /v1/shape`), delegating writes and offline conflict handling to application APIs. Following Electric's acquisition by Databricks and the shutdown of Electric Cloud in Aug–Sep 2026, self-hosting is the sole deployment path outside Databricks Lakebase.
2. **Browser/JS client-side reactive local-first sync** (**TinyBase `v9`–`v10.1`** vs. **RxDB**): TinyBase is a zero-dependency in-memory reactive key-value + tabular store (`7.3 kB–16.7 kB` core) with native CRDT `MergeableStore`, bucketed WebSocket sync, server-authorized peer topologies (`v10.1`), and SQLite/IndexedDB/Postgres persisters. RxDB is a schema-enforced NoSQL document database for JS/TS runtimes with deterministic checkpoint-based HTTP/GraphQL/WebSocket pull-push replication, soft-delete tombstones (`_deleted`), revision-height optimistic concurrency (`409 CONFLICT`), and client-side conflict handlers.
3. **Server-side high-availability relational consensus** (**`rqlite` `v10.10+`**): A self-contained Go binary pairing SQLite (`3.55.0` in `v10.10`) with Raft consensus, deterministic WAL seeding for `CURRENT_TIMESTAMP` (`v10.9.0`) and `RANDOM()`/`RANDOMBLOB()` (`v10.10.0`), Raft-logged `ANALYZE`, and server-side CDC. It is **not** a browser offline sync engine; it is a lightweight HA control-plane database for `fleet` and Talos homelab nodes.

**Bottom-line architectural split**: Do not force one engine across all layers. Use **TinyBase `v10.1`** (or `id`'s native Rust/Iroh/Willow CRDT stack) for ultra-lightweight browser/client offline-write state; use **RxDB** only when a JS-heavy app requires document schemas, multi-tab replication coordination, and pluggable arbitrary-backend HTTP pull/push; use **self-hosted ElectricSQL `v1.5+`** strictly for high-fan-out, read-heavy PostgreSQL dashboards fronted by Cloudflare CDN; and deploy **`rqlite` `v10.10+`** for small, fault-tolerant `fleet`/homelab control-plane metadata where full PostgreSQL HA (CloudNativePG) is operational overkill.

## 2. History, Governance & 2025–2026 Evolution

- **ElectricSQL (`v1.0` → `v1.5+`)**: Relaunched as "Electric Next" in July 2024 around HTTP Shapes, reached `1.0` GA in March 2025, replaced CubDB with an immutable chunked shape-log storage engine in `1.1` (Aug 2025), and patched critical `ORDER BY` error-based SQL injection (`CVE-2026-40906` / `GHSA-h5rg-pxx7-r2hj`, affecting `1.1.12` through `< 1.5.0`) in **`1.5.0`** (Apr 2026) using a deny-by-default AST allowlist and full query reconstruction. In Aug–Sep 2026, Electric joined Databricks and shut down hosted Electric Cloud, leaving open-source self-hosting for external teams.
- **TinyBase (`v9.3` → `v10.1`)**: Evolved from a local reactive store into a mature CRDT synchronization engine. `v9.3` added shared WebSocket connections across multiple `MergeableStore` instances; later `v9`/`v10` releases dropped the unmaintained `persister-cr-sqlite-wasm` module (in favor of `SqliteWasmPersister` and `TinyJoinPersister`), introduced `SqliteNodePersister` (`node:sqlite`) and `persister-pg`, added `jsonStringWithUndefined`/`jsonParseWithUndefined` to preserve CRDT deletion tombstones across JSON serialization, and shipped **`v10.1`** with **authorized server-mediated sync** and bucketed row-hash comparison.
- **`rqlite` (`v10.0` → `v10.10.2`)**: Shipped `v10.0` (May 2026) with direct SQLite WAL lifecycle control and cluster management improvements, followed by rapid hardening through late 2026: Antithesis fuzzing/bug-injection audits (Sep 2026), Raft-port backup auth fix, `pprof` disabled by default, `ATTACH`/`VACUUM INTO` filesystem restrictions, `error_v2` numeric SQLite error codes, deterministic `CURRENT_TIMESTAMP` (`v10.9.0`, Dec 2026), and deterministic `RANDOM()`/`RANDOMBLOB()` plus Raft-logged `ANALYZE` (`v10.10.0`, Dec 2026).
- **RxDB (`2025–2026`)**: Standardized its custom replication protocol around deterministic `(updatedAt, id)` checkpoints, `assumedMasterState`/`newDocumentState` push rows, multi-tab leader election (single active replicator per browser origin), partial sync scopes, and tiered `RxStorage` adapters (free Dexie.js IndexedDB adapter vs. commercial premium IndexedDB/OPFS/SQLite adapters).

## 3. Sync Architecture, Protocols & State Models

| Dimension                 | ElectricSQL `v1.5+` (Self-Hosted)       | TinyBase `v10.1` (`MergeableStore`)             | RxDB (HTTP Replication)                             | `rqlite` `v10.10+`                      |
| :------------------------ | :-------------------------------------- | :---------------------------------------------- | :-------------------------------------------------- | :-------------------------------------- |
| **Primary Runtime**       | Elixir/OTP server + TS/Elixir clients   | Zero-dep JS/TS (browser, Node, edge)            | JS/TS client + any backend API                      | Single Go binary + embedded SQLite      |
| **Read Sync Protocol**    | `GET /v1/shape` immutable HTTP chunks   | Bucketed CRDT hash diff over WebSocket          | Checkpoint `pull` batch + `pullStream`              | HTTP/JSON SQL API + Raft read levels    |
| **Offline Write Path**    | App-implemented (external API + queue)  | Native CRDT local writes + auto-merge           | Local `RxStorage` + `push` batch queue              | Server-side Raft leader writes only     |
| **Conflict Model**        | Delegated to Postgres/app mutation API  | Deterministic cell/value HLC CRDT merge         | Client-side `conflictHandler` (master wins default) | Strongly consistent Raft log ordering   |
| **Deletion Semantics**    | Postgres WAL delete events in shape log | `undefined` cell/value tombstones               | Soft-delete `_deleted: true` tombstones             | Standard SQLite `DELETE` via Raft       |
| **Auth / Multi-Tenancy**  | App proxy/middleware + Shape filters    | `v10.1` server-authorized hub peer              | App backend auth on `pull`/`push`                   | Auth file / RBAC + TLS/mTLS             |
| **Best Fit in Our Stack** | Read-heavy Postgres dashboards via CDN  | Lightweight offline client state (`id`/`atlas`) | Schema-heavy JS offline-first web apps              | `fleet` / Talos HA control-plane tables |

### Protocol Mechanics Worth Highlighting

- **ElectricSQL Shape Logs & CDN Fan-Out**: Electric consumes PostgreSQL's logical replication slot, matches row changes against registered Shapes, and appends them to fixed-size log chunks anchored to Postgres LSNs. Once a chunk fills, it is immutable and cacheable at Cloudflare's edge, allowing thousands of clients to poll identical chunks without multiplying Postgres read load.
- **TinyBase `v10.1` Bucketed Hash Reconciliation & Authorized Hub**: In `v10.1`, large tables compare rows in hash buckets before drilling down to individual rows—reducing reconnect payload for a 10,000-row table with 1 modified row from ~620 kB to ~8 kB in TinyBase's test suite. Enabling server authorization switches synchronization from peer-to-peer broadcast to hub-and-spoke against the server's `MergeableStore`, cutting new-client join traffic in a 20-client room from 82 messages to 6 messages because untrusted peers no longer answer each other.
- **RxDB Deterministic Checkpoints & Client-Side Conflict Resolution**: RxDB requires every replicated collection to expose a deterministic total sort order (typically `(updatedAt, primaryKey)`) and never hard-delete rows before tombstones replicate (`_deleted: true`). On push, each change row sends `(assumedMasterState, newDocumentState)`; the server writes non-conflicting rows and returns only conflicting master states, which RxDB resolves locally on the client via `conflictHandler` (defaulting to master-wins) and exposes via `conflict$`.
- **`rqlite` Deterministic State Machine Execution**: Because Raft replicates SQL commands rather than raw disk pages (unlike Litestream/dqlite page replication), non-deterministic SQL functions historically risked replica divergence. `rqlite` `v10.9`–`v10.10` eliminated major divergence classes by shipping leader-recorded timestamps, per-write random seeds, and `ANALYZE` statements directly inside the Raft log rather than brittle regex SQL rewriting.

## 4. Trade-Offs, Failure Modes & Security Boundaries

1. **ElectricSQL (`v1.5+`) Failure Modes**:
   - **Pre-`1.5.0` SQL Injection (`CVE-2026-40906`)**: Any deployment running `1.1.12`–`1.4.x` is critically exposed via `/v1/shape?order_by=...`, allowing arbitrary data exfiltration, `dblink_exec()` writes/privilege escalation, or `pg_sleep()` DoS. Pin strictly to `>= 1.5.0`.
   - **WAL Slot Retention & Disk Exhaustion**: If the Elixir sync daemon crashes or falls behind heavy Postgres write bursts, the logical replication slot pins WAL segments on Postgres primary disk. Always configure `max_slot_wal_keep_size` on CloudNativePG.
   - **Operational Split**: Running an Elixir/OTP service solely for read sync while still building custom write APIs and optimistic queues creates dual-path complexity.
2. **TinyBase (`v10.1`) Failure Modes**:
   - **In-Memory Working Set Ceiling**: Because TinyBase holds the active `Store` in JS heap memory, multi-hundred-MB datasets or analytical SQL joins will pressure browser/mobile RAM; persist to `SqliteWasmPersister` or partition into scoped `MergeableStore`s.
   - **JSON Tombstone Loss**: Naive `JSON.stringify` converts `undefined` deletion markers into `null`, resurrecting deleted cells as `null` values on merge. Always use `jsonStringWithUndefined` / `jsonParseWithUndefined` in custom persisters.
   - **Unmaintained `cr-sqlite` Removal**: Legacy code depending on `persister-cr-sqlite-wasm` breaks on upgrade; migrate to `SqliteWasmPersister` or `TinyJoinPersister`.
3. **RxDB Failure Modes**:
   - **Commercial Storage Licensing Boundary**: While RxDB core and the Dexie.js IndexedDB adapter are free/open-source, higher-throughput browser/SQLite/OPFS storage adapters are gated behind RxDB Premium.
   - **Clock Skew & Nondeterministic Checkpoints**: If backend `updatedAt` timestamps are generated by unsynchronized clients instead of monotonically assigned by the server, `pull` checkpoints silently skip documents. Always run RxDB's replication endpoint tester against custom backends.
   - **Tombstone Bloat**: Soft-deleted `_deleted: true` documents accumulate indefinitely unless periodic compaction/GC windows are coordinated with client offline TTLs.
4. **`rqlite` (`v10.10+`) Failure Modes**:
   - **Not a Client Sync Engine**: Exposing `rqlite` directly to untrusted browsers or intermittent mobile clients violates its Raft cluster trust model and offers zero offline client write support.
   - **Security Hardening Floor**: Older `v10.x` builds had backup access flaws on the Raft port, read-replica auth bugs, and permissive `ATTACH`/`VACUUM INTO` behavior. Deploy `>= v10.10.2` on private WireGuard/Tailscale/Talos meshes with mTLS and explicit auth files.
   - **1 GB Default Request Limit**: Bulk restores or large snapshots exceeding 1 GB require tuning `-node-max-request-size`.

## 5. Benchmarks, Performance & Cross-Platform / Wasm / Android Implications

- **Wasm & Browser Bundle Footprint**:
  - **TinyBase** is dramatically lighter (`7.3 kB–16.7 kB` core, zero dependencies) and runs natively in browser main threads, Web Workers, Cloudflare Workers, and Node.js without mandatory Wasm binary downloads—ideal for instant-boot `atlas` and `launchpad` UIs.
  - **ElectricSQL**'s `@electric-sql/client` is lightweight for HTTP Shape streaming, but pairing it with **PGlite** (Postgres-in-Wasm) adds multi-MB Wasm cold-start overhead on mobile/Android WebViews.
  - **RxDB** with Dexie.js works cleanly in browser IndexedDB and Android WebViews without COOP/COEP headers (unlike OPFS-backed SQLite Wasm), though premium adapters are advertised as faster and up to 36% smaller in bundle size.
- **Android & Native Rust (`id` / `Roc`) Interop**:
  - None of ElectricSQL, TinyBase, or RxDB are native Rust crates. For `id` on Android (Kotlin/UniFFI + Rust core) and desktop/CLI, a Rust-native sync substrate (`id-sync` over Iroh/SQLite) avoids embedding a JS runtime solely for data synchronization.
  - Where `atlas` or `launchpad` exposes web/PWA views alongside Rust services, **TinyBase `v10.1`** provides the cleanest bridge for ephemeral/offline UI state, while **`rqlite` `v10.10+`** or **Cloudflare D1 / Postgres** anchors durable server state.

## 6. Epistemic Classification: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `CVE-2026-40906` (`GHSA-h5rg-pxx7-r2hj`) affected ElectricSQL `1.1.12` through `< 1.5.0` via `/v1/shape` `order_by` SQL injection and was fixed in `1.5.0` (Apr 2026).
  - Electric joined Databricks and shut down Electric Cloud in Aug–Sep 2026, leaving self-hosting for external deployments.
  - TinyBase `v10.1` added server-authorized synchronization, bucketed row comparison, `jsonStringWithUndefined`/`jsonParseWithUndefined`, and removed `persister-cr-sqlite-wasm`.
  - `rqlite` `v10.9.0`–`v10.10.0` (Dec 2026) moved `CURRENT_TIMESTAMP`, `RANDOM()`/`RANDOMBLOB()`, and `ANALYZE` determinism into Raft-logged execution, upgraded SQLite to `3.55.0`, disabled `pprof` by default, and restricted `ATTACH`/`VACUUM INTO`.
  - RxDB's replication protocol uses deterministic checkpointed `pull` batches, `assumedMasterState`/`newDocumentState` `push` rows, `_deleted` tombstones, multi-tab single-replicator coordination, and client-side `conflictHandler` resolution.
- **Vendor Claims** (benchmark numbers from upstream maintainers, unverified on `developing-today/code` hardware):
  - ElectricSQL `1.1` chunked storage engine claims up to 100x faster writes and ~1.63x faster shape creation vs. CubDB.
  - TinyBase `v10.1` test-suite claims: ~8 kB vs. ~620 kB reconnect traffic on a 10,000-row table with 1 changed row, and 6 vs. 82 messages on join in a 20-client authorized room.
  - RxDB claims its commercial premium IndexedDB `RxStorage` reduces build size by up to 36% and substantially outperforms the free Dexie.js adapter.
- **Speculation / Open Questions**:
  - Long-term open-source maintenance velocity of standalone self-hosted ElectricSQL outside Databricks Lakebase remains uncertain through 2027.
  - Whether `atlas` will ever need client-side SQL querying (favoring SQLite Wasm / PGlite) versus reactive key-value/tabular queries (favoring TinyBase) depends on upcoming `atlas` graph-projection query volume.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id`**: Keep `id`'s core local-first identity, capability, and document sync inside Rust (`id-store` / `id-sync` over SQLite + Iroh) so Android, CLI, and desktop clients share one zero-JS engine. Do **not** adopt ElectricSQL or RxDB for `id` core sync; borrow ElectricSQL's **immutable HTTP chunked log** pattern if `id` ever serves public read-only catalog mirrors over Cloudflare R2/CDN.
- **`atlas` & `Launchpad`**: Use **TinyBase `v10.1`** (with `v10.1` server-authorized sync and bucketed diffs) for lightweight, offline-capable web UI state and collaborative workspace caches in `atlas`/`Launchpad` where full Postgres read fan-out is unnecessary. Reserve self-hosted **ElectricSQL `v1.5+`** only for read-heavy PostgreSQL analytics/catalog dashboards where Cloudflare CDN caching of immutable Shape chunks directly offsets Postgres primary load.
- **`Fleet` & `Super`**: Deploy **`rqlite` `v10.10.2+`** as a lightweight, zero-external-dependency Raft SQLite control plane for `fleet` cluster metadata, node leases, or small `super` coordination tables on Talos homelab nodes where standing up a full CloudNativePG cluster is disproportionate. Keep `rqlite` strictly behind private mesh networking (never browser-facing).
- **`Roc`**: ROC Arcade games and Wasm/browser shells that need tiny offline high-score, save-slot, or lobby-state persistence without bloating the JS glue layer fit **TinyBase**'s `7.3 kB–16.7 kB` footprint far better than RxDB or PGlite.

## 8. Primary Citations

1. [Tenable — `CVE-2026-40906` ElectricSQL `/v1/shape` `order_by` SQL Injection (Fixed in `1.5.0`)](https://www.tenable.com/cve/CVE-2026-40906)
2. [GitHub Security Advisory `GHSA-h5rg-pxx7-r2hj` — ElectricSQL `1.5.0` AST Allowlist Fix](https://github.com/electric-sql/electric/security/advisories/GHSA-h5rg-pxx7-r2hj)
3. [ElectricSQL Official Docs — HTTP API (`/v1/shape`)](https://electric-sql.com/docs/api/http)
4. [ElectricSQL Official Docs — Shapes Guide](https://electric-sql.com/docs/guides/shapes)
5. [TinyBase Official Site — Reactive Local-First Data Store & `v10.1` Authorized Sync](https://tinybase.org/)
6. [TinyBase Releases Guide & `tinyplex/tinybase` GitHub Releases (`v9.3`–`v10.1`)](https://tinybase.org/guides/releases/)
7. [`rqlite/rqlite` `CHANGELOG.md` (`v10.0`–`v10.10+`)](https://github.com/rqlite/rqlite/blob/master/CHANGELOG.md)
8. [Philip O'Toole — `rqlite` Engineering Blog (`v10.0` WAL Control, `v10.9` Time, `v10.10` Random Seeding)](https://philipotoole.com/tag/rqlite/)
9. [RxDB Official Docs — Realtime Sync Engine & Replication Protocol](https://rxdb.info/replication.html)
10. [RxDB Official Docs — HTTP Replication (`pull`/`push` Handlers)](https://rxdb.info/replication-http.html)
11. [RxDB Official Docs — Transactions, Conflicts and Revisions](https://rxdb.info/transactions-conflicts-revisions.html)
12. [RxDB Official Docs — Dexie.js `RxStorage` & Storage Tier Comparison](https://rxdb.info/rx-storage-dexie.html)
