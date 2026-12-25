# Dolt `2.0`, DoltgreSQL (`Doltgres`) `1.0` GA, and `DoltLite` Beta: Prolly-Tree Versioned SQL, Archive GC, Extension Emulation, and Decentralized Branch/Merge (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b080`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`
- **Primary targets**: `id` (local-first / BLAKE3 content-addressed state), `atlas` (multi-agent data curation & 3-way merges), `fleet` & `launchpad` (database branching, agent scratchpads, and Postgres compatibility evaluation)
- **Related catalog notes**:
  - [Neon Serverless Postgres (2025–2026): Rust Pageserver, Paxos Safekeeper, Sharding, gRPC Page API, and Databricks Lakebase](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)
  - [Turso `0.8.4` and Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
  - [rqlite `v9` to `v10.10.2` (2025–2026): Raft-Replicated SQLite, CDC, Non-Blocking Snapshots, Deterministic Seeding, and Security Hardening](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [CloudNativePG `1.28` to `1.30` (2025–2026): Lease Failover, Image Catalog Extensions, DatabaseRole CRD, and CVE-2026-44477](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [PowerSync (2025–2026): SQLite-First Sync Streams, OPFS, Rust Client, and Encryption vs. Zero and ElectricSQL](./powersync-2025-2026-sqlite-first-sync-streams-opfs-rust-client-and-encryption-vs-zero-and-electricsql-2026.md)

## Executive Summary

Across 2026, DoltHub expanded its Prolly-tree version-controlled database line from a single MySQL-compatible server into **four distinct engines** (*"Dolt in Four Flavors"* — [DoltHub Blog, Jul 16, 2026](https://www.dolthub.com/blog/2026-07-16-dolt-in-4-flavors/); [Landing Pages Update, Dec 14, 2026](https://www.dolthub.com/blog/2026-12-14-designing-our-new-database-landing-pages/)):

1. **Dolt `2.0` (GA, May 11, 2026)** — Apache-2.0, Go + CGO MySQL-compatible server (`dolthub/dolt`). Turned **automatic garbage collection** and **dictionary-compressed archive storage** (vendor-reported 30–50% disk reduction) on by default, added **adaptive out-of-band/inline storage** for `TEXT`/`BLOB`/`GEOMETRY`/`JSON`, shipped **beta version-controlled vector indexes** (adopting MariaDB's `VECTOR` type), and claimed **8% faster overall sysbench latency than MySQL** (13% faster writes, 5% faster reads) with zero storage migration from Dolt `1.0` ([Dolt 2.0 Announcement](https://www.dolthub.com/blog/2026-05-11-dolt-2-dot-0/); [InfoQ](https://www.infoq.com/news/2026/07/dolt-version-control/)).
2. **DoltgreSQL (`Doltgres`) `1.0` GA (Aug 6, 2026; `1.3.0+` Sep–Nov 2026)** — Apache-2.0 (`dolthub/doltgresql`), translating PostgreSQL SQL ASTs onto Dolt's shared Go/Prolly-tree engine. Reached **>99% compliance** on a 5.6M-query `sqllogictest` suite ([Doltgres 1.0 Announcement](https://www.dolthub.com/blog/2026-08-06-doltgres-1-0/); [99% SLT Report](https://www.dolthub.com/blog/2026-07-10-doltgres-99-percent-sql-logic-tests/)), pivoted on Sep 3, 2026 from loading native PostgreSQL `.so` libraries to **emulating extensions** ([Extensions Update](https://www.dolthub.com/blog/2026-09-03-doltgres-extensions-update/)), and disclosed a **critical Beta-to-`1.0` upgrade data-loss post-mortem** on Sep 4, 2026 involving out-of-band adaptive columns and automatic GC/`dolt_backup()` (fixed with mandatory startup integrity checks in **`1.3.0`**; [Post-Mortem](https://www.dolthub.com/blog/2026-09-04-postgres-data-loss-post-mortem/)).
3. **`DoltLite` (Beta, Mar–Dec 2026)** — Apache-2.0 C fork of SQLite (`dolthub/doltlite`; upstream SQLite remains Public Domain) replacing SQLite's `btree.h` layer with a **single-file BLAKE3 content-addressed Prolly-tree chunk store** (storage format v12 frozen for Beta). Unlike Go-based Dolt/Doltgres, `DoltLite` compiles to a ~5 MB CLI, `libdoltlite.{a,so,dylib}`, **Android/iOS/Rust/Node/Python FFI**, and **SQLite's WebAssembly target** for OPFS-backed local-first browser SQL with Git-style branch/merge/push/pull ([Why DoltLite?](https://www.dolthub.com/blog/2026-04-27-why-doltlite/); [DoltLite By The Numbers, Dec 8, 2026](https://www.dolthub.com/blog/2026-12-08-doltlite-by-the-numbers/); [`dolthub/doltlite`](https://github.com/dolthub/doltlite)).
4. **`DumboDB` (Pre-Beta, Jul–Dec 2026)** — MongoDB-flavored version-controlled document database, agent-built alongside `DoltLite`, with DoltHub remote push/pull/clone landed Dec 7, 2026 ([DoltHub Blog](https://www.dolthub.com/blog/?q=doltgres)).

## 1. Architecture: Prolly Trees, Content Addressing, and the Go vs. C Split

### Prolly-Tree Storage & Three-Way Data Merge
Unlike standard mutable B-trees (PostgreSQL, MySQL, SQLite) or filesystem/pageserver copy-on-write snapshots (Neon, PostgreSQL 18 CoW clones), Dolt's storage layer uses **Prolly trees** (probabilistic B-trees whose chunk boundaries are content-defined via rolling hashes, descended from Noms; [LWN.net, May 1, 2026](https://lwn.net/Articles/1068864/)). Because identical key-value ranges hash to identical immutable chunks regardless of insertion history:

- **Structural sharing & O(diff) comparisons**: Two divergent branches share unchanged subtrees; computing diffs or 3-way merges skips identical subtree hashes in logarithmic time rather than scanning full tables.
- **True schema + cell-level 3-way merge**: Concurrent edits to distinct rows or distinct columns of the same row merge cleanly without clobbering, and conflicts are surfaced explicitly for resolution rather than silently overwritten by LWW or discarded as throwaway CoW branches ([AgentsCamp Branching DB Comparison, Dec 4, 2026](https://agentscamp.com/guides/comparisons/best-branching-databases-for-ai-agents-2026)).
- **Shared engine vs. independent C engine**: `Dolt` and `Doltgres` share the same Go + CGO Noms-derived chunk store (**SHA-512** content hashes, dictionary-compressed archives, adaptive out-of-band storage, Linux WAL using `fdatasync` as of Oct 2026). `DoltLite` shares the mathematical blueprint but is a completely independent **C** implementation grafted under SQLite's `btree.h` interface (**BLAKE3** content hashes, single-file chunk store, no WAL/journal sidecars, symbolic zero-tail compression only; [Dolt vs DoltLite Storage Comparison, Jul 8, 2026](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)).

## 2. Comparison Matrix: Dolt Family vs. Neon, Turso, and rqlite (Late 2026)

| Dimension | Dolt `2.0` (MySQL) | Doltgres `1.0`+ (Postgres) | `DoltLite` Beta (SQLite) | Neon Pageserver / Turso `0.8.4` / `rqlite` |
| --- | --- | --- | --- | --- |
| **License & Runtime** | Apache-2.0; Go + CGO server ([`dolthub/dolt`](https://github.com/dolthub/dolt)) | Apache-2.0; Go + CGO server ([`dolthub/doltgresql`](https://github.com/dolthub/doltgresql)) | Apache-2.0 (DoltLite C) + Public Domain (SQLite) ([`dolthub/doltlite`](https://github.com/dolthub/doltlite)) | Neon: Apache-2.0 Rust; Turso: MIT Rust; `rqlite`: MIT Go |
| **Storage & Hashing** | Prolly-tree chunk store (**SHA-512**), auto-GC, archive dict compression (30–50% smaller) | Shared with Dolt `2.0`; forward storage compat promised for `1.x` | Single-file Prolly-tree chunk store (**BLAKE3**), format v12 frozen for Beta, no compression | Neon: CoW Postgres pages; Turso: MVCC B-tree; `rqlite`: Raft-replicated SQLite |
| **Branch & Merge** | Zero-copy branches + true 3-way schema & cell/JSON merge | Zero-copy branches + true 3-way merge (SQL-only interface; no Git CLI) | Per-connection branch on shared `BtShared`; 3-way merge; conflicts non-durable until committed | Neon: instant CoW branches (no 3-way data merge); Turso: branchable/ephemeral SQLite; `rqlite`: single linear Raft log |
| **Performance (Vendor Claims vs. Baseline)** | **Vendor claim**: 8% faster than MySQL on sysbench (13% writes, 5% reads) | **Vendor claim**: ~2.7× slower than PostgreSQL on sysbench (~0.5 ms vs. ~0.2 ms) | **Vendor claim (`0.51`, Dec 2026)**: 0.85× SQLite in-memory reads, 1.73× writes; ~5 MB CLI | Native PG (`Neon`) and Rust SQLite MVCC (`Turso`: 4× SQLite under 8-thread 1 ms compute writes) |
| **Wasm / Android Embedding** | Poor (large Go+CGO server binary) | Poor (large Go+CGO server binary) | **Strong**: C library (`libdoltlite`), compiles to SQLite Wasm (OPFS), Android/iOS/Rust FFI | Turso/SQLite strong on mobile/edge; Neon server-only; `rqlite` Go server |
| **Decentralized Sync** | Push/pull/clone to DoltHub, DoltLab, self-hosted remotes | DoltHub remote landed Oct 19, 2026 | `doltlite-remotesrv` + DoltHub remote landed Nov 2, 2026 (no Hosted Dolt) | Turso Cloud / libSQL sync; Neon centralized; `rqlite` Raft cluster |

## 3. Verified Failure Modes, Compatibility Gaps & Operational Guardrails

### 3.1 Doltgres Beta-to-`1.0` Data-Loss Post-Mortem (Verified, Sep 4, 2026)
In August 2026, a Hosted Doltgres customer upgrading from Beta `0.57.3` to `1.2.0` suffered **unrecoverable data loss** (DoltHub's first reported unrecoverable data-loss incident in 8 years; [Post-Mortem](https://www.dolthub.com/blog/2026-09-04-postgres-data-loss-post-mortem/)):

- **Root cause**: Large `TEXT`, `JSON`, and adaptively encoded key columns stored out-of-band had references missed by **automatic garbage collection** — and the same references were also missing from **`dolt_backup()`**, rendering both downgrade and logical backup restore unable to recover lost cells (repaired as `NULL`).
- **Mitigation & hard operational rule**: Fixed in **Doltgres `1.3.0+`**, which runs a mandatory startup integrity scan refusing to boot affected stores, ships a row-rewrite admin tool, and prompted DoltHub to add volume-level (EBS) snapshot backstops. **Never rely solely on `dolt_backup()` for pre-upgrade disaster recovery**; always take an independent filesystem/LINSTOR/ZFS/EBS snapshot before major Dolt or Doltgres upgrades.

### 3.2 Doltgres `1.0`+ PostgreSQL Compatibility Boundaries (Verified, Aug–Nov 2026)
- **Extension emulation pivot (Sep 3, 2026)**: After experimenting with loading native PostgreSQL `.so` shared libraries, Doltgres switched to **emulating extensions** inside its Go engine ([Extensions Update](https://www.dolthub.com/blog/2026-09-03-doltgres-extensions-update/)). **PostGIS** and **`pgcrypto`** were missing at `1.0` launch and targeted for late 2026 ([Q4 Roadmap Update, Oct 7, 2026](https://www.dolthub.com/blog/2026-10-07-roadmap-update/)).
- **Locking, security & SQL surface**: Row-level exclusive locks (`SELECT ... FOR UPDATE`) were **not yet implemented** in Dolt/Doltgres as of Oct 2026 (targeted early 2027); Row-Level Security (RLS), full collation support, and GSSAPI were also absent at `1.0` ([Doltgres 1.0](https://www.dolthub.com/blog/2026-08-06-doltgres-1-0/); [`dolthub/doltgresql`](https://github.com/dolthub/doltgresql)). Implicit multi-statement transactions were fixed post-`1.0` (Aug 26, 2026; [Implicit Transactions](https://www.dolthub.com/blog/2026-08-26-postgres-implicit-transactions/)), multi-dimensional arrays landed Sep 24, 2026, and server-side cursors (`DECLARE`/`FETCH`/`MOVE`/`CLOSE`) landed Nov 4, 2026 ([Cursors](https://www.dolthub.com/blog/2026-11-04-doltgres-cursors/)).

### 3.3 `DoltLite` Beta Caveats (Verified, Jul–Dec 2026)
- **Single-writer lock & stop-the-world GC**: Inherits SQLite's exclusive write lock (`SQLITE_BUSY` for concurrent writers; no MVCC `BEGIN CONCURRENT` like Turso `0.8.4`). Garbage collection (`VACUUM` / `SELECT dolt_gc()`) rewrites live chunks to a fresh file and atomically renames it — stop-the-world, though fast on local disks ([Storage Comparison](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)).
- **Workload regressions & cache sensitivity**: Slower than stock SQLite on `ADD COLUMN ... DEFAULT`, wide rows, uncached reads (because on-disk reads verify **BLAKE3** content addresses on every cache miss), primary-key index rewrites, and text-key fetches. Tuning `PRAGMA cache_size` (default 64 MB / ~16,000 4 KB chunks) strongly impacts read throughput ([DoltLite Gets Better, Oct 12, 2026](https://www.dolthub.com/blog/2026-10-12-doltlite-gets-better/)).
- **Agent-engineered provenance**: `DoltLite` was built rapidly via agentic engineering (257k lines of C; ~2,000 lines changed in inherited SQLite files; 99.69% pass rate on 1,300 runnable inherited SQLite test files with 4,857 catalogued storage-coupled divergences; [DoltLite By The Numbers, Dec 8, 2026](https://www.dolthub.com/blog/2026-12-08-doltlite-by-the-numbers/)). Treat Beta as suitable for local-first prototypes and auditable agent workspaces, **not** yet for sole-source mission-critical production state without independent backups.

## 4. Fact vs. Vendor Claim vs. Speculation

- **Verified facts**: Apache-2.0 licensing of Dolt, Doltgres, and DoltLite C additions; Dolt `2.0` (May 11, 2026) and Doltgres `1.0` (Aug 6, 2026) releases; Doltgres `0.57.3`->`1.2.0` out-of-band GC/`dolt_backup()` data-loss incident and `1.3.0` startup integrity check; Doltgres pivot to extension emulation and absence of RLS/GSSAPI/row-level exclusive locks at `1.0`; DoltLite's C `btree.h` replacement, BLAKE3 chunk store, format v12 Beta freeze, and `SQLITE_BUSY` single-writer semantics.
- **Vendor claims (unverified independently)**: Dolt `2.0` 8% faster than MySQL on sysbench and 30–50% archive disk savings; Doltgres `1.0` ~2.7× slower than PostgreSQL on sysbench and 24-hour bug-fix SLA; DoltLite `0.51` 0.85× SQLite in-memory reads and 1.73× writes after Dec 2026 optimization.
- **Speculation / open questions**: Whether `DoltLite`'s Wasm/OPFS bundle size and BLAKE3 chunk-verification overhead hold up under mobile Android WebView / Rust FFI workloads in `id`, and whether Doltgres's emulated PostGIS/`pgcrypto` and 2027 row-level locks will match CloudNativePG/Neon reliability under concurrent multi-tenant OLTP traffic.

## 5. Concrete Relevance to `developing-today/code`

1. **`id` (Local-First & Content-Addressed State)**: `DoltLite` is the closest embedded SQL match to `id`'s BLAKE3 content-addressed philosophy — delivering full SQLite SQL, per-connection branches, 3-way merges, and Wasm/Android/Rust FFI embedding without a Go runtime. Evaluate `DoltLite` (Beta, single-writer, Git-style push/pull via `doltlite-remotesrv`) directly against **Turso `0.8.4`** (Rust SQLite + MVCC `BEGIN CONCURRENT`, no 3-way data merge) and **Evolu** (E2EE local-first SQLite relay) before choosing a local-first tabular store.
2. **`atlas` & Multi-Agent Data Curation**: Whenever multiple agents concurrently enrich structured catalog or knowledge tables and must **merge rows/cells back into `main` with auditable diffs**, Dolt `2.0` / Doltgres `1.3+` provide native 3-way data merges that Neon's CoW branches and PostgreSQL 18 clones cannot perform. Conversely, for throwaway schema-migration test scratchpads or RLS/extension-heavy Postgres workloads in `fleet` and `launchpad`, **CloudNativePG `1.30` on Talos/LINSTOR** or **Neon** remain safer defaults until Doltgres ships row-level exclusive locks and RLS.
3. **Operational Safeguard for Any Dolt/Doltgres Trial**: Pin **Doltgres `>= 1.3.0`**, pair `dolt_backup()` with block-level snapshots (LINSTOR/ZFS/EBS), and explicitly test `SELECT ... FOR UPDATE` and extension requirements before migrating any existing Postgres workload.

## References

1. [DoltHub Blog — *Dolt 2.0* (May 11, 2026)](https://www.dolthub.com/blog/2026-05-11-dolt-2-dot-0/)
2. [InfoQ — *Version Controlled SQL Database Dolt Releases 2.0 with Automatic Storage Cleanup and Compression* (Jul 18, 2026)](https://www.infoq.com/news/2026/07/dolt-version-control/)
3. [LWN.net — *Version-controlled databases using Prolly trees* (May 1, 2026)](https://lwn.net/Articles/1068864/)
4. [DoltHub Blog — *Doltgres 1.0* (Aug 6, 2026)](https://www.dolthub.com/blog/2026-08-06-doltgres-1-0/)
5. [DoltHub Blog — *Doltgres Reaches 99% Compliance on SQL Logic Tests* (Jul 10, 2026)](https://www.dolthub.com/blog/2026-07-10-doltgres-99-percent-sql-logic-tests/)
6. [DoltHub Blog — *Doltgres Now Emulates Extensions* (Sep 3, 2026)](https://www.dolthub.com/blog/2026-09-03-doltgres-extensions-update/)
7. [DoltHub Blog — *Post-mortem: early Beta releases of Doltgres could trigger data loss on upgrade to 1.0* (Sep 4, 2026)](https://www.dolthub.com/blog/2026-09-04-postgres-data-loss-post-mortem/)
8. [DoltHub Blog — *Q4 Roadmap Update: What's Coming Next for Dolt and Doltgres* (Oct 7, 2026)](https://www.dolthub.com/blog/2026-10-07-roadmap-update/)
9. [DoltHub Blog — *Postgres's implicit transactions* (Aug 26, 2026)](https://www.dolthub.com/blog/2026-08-26-postgres-implicit-transactions/)
10. [DoltHub Blog — *Doltgres Now Supports Cursors* (Nov 4, 2026)](https://www.dolthub.com/blog/2026-11-04-doltgres-cursors/)
11. [DoltHub Blog — *Dolt in Four Flavors* (Jul 16, 2026)](https://www.dolthub.com/blog/2026-07-16-dolt-in-4-flavors/)
12. [DoltHub Blog — *Why DoltLite?* (Apr 27, 2026)](https://www.dolthub.com/blog/2026-04-27-why-doltlite/)
13. [DoltHub Blog — *Dolt vs DoltLite Storage Comparison* (Jul 8, 2026)](https://www.dolthub.com/blog/2026-07-08-dolt-doltlite-storage-comp/)
14. [DoltHub Blog — *DoltLite Gets Better* (Oct 12, 2026)](https://www.dolthub.com/blog/2026-10-12-doltlite-gets-better/)
15. [DoltHub Blog — *DoltLite By The Numbers* (Dec 8, 2026)](https://www.dolthub.com/blog/2026-12-08-doltlite-by-the-numbers/)
16. [DoltHub Blog — *Designing Our New Database Landing Pages* (Dec 14, 2026)](https://www.dolthub.com/blog/2026-12-14-designing-our-new-database-landing-pages/)
17. [GitHub — `dolthub/dolt`, `dolthub/doltgresql`, and `dolthub/doltlite`](https://github.com/dolthub/doltlite)
18. [AgentsCamp — *Best Branching Databases for AI Agents (2026): Neon vs Dolt vs Turso vs PlanetScale* (Dec 4, 2026)](https://agentscamp.com/guides/comparisons/best-branching-databases-for-ai-agents-2026)
