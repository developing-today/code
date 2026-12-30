# Litestream v0.5 (LTX & Object-Storage VFS) and Supabase's Turso Acquisition vs. Cloudflare D1 for `id`, `launchpad`, and `fleet` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch**: `research-library-lane4-b087-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in Litestream `v0.5.21` released Dec 2026, Supabase's acquisition of Turso on Oct 2, 2026, and late-2026 production SQLite replication benchmarks/pricing)
- **Primary Sources**:
  - [Litestream GitHub Repository (`benbjohnson/litestream`)](https://github.com/benbjohnson/litestream)
  - [Litestream Releases (`v0.5.0` → `v0.5.21`)](https://github.com/benbjohnson/litestream/releases)
  - [Litestream Architecture: Read Replicas with VFS](https://litestream.io/how-it-works/vfs/)
  - [Litestream VFS Hydration Guide](https://litestream.io/guides/vfs-hydration/)
  - [Fly.io Engineering: Litestream VFS (Dec 11, 2025)](https://fly.io/blog/litestream-vfs/)
  - [Fly.io Engineering: Litestream Writable VFS (Jan 29, 2026)](https://fly.io/blog/litestream-writable-vfs/)
  - [Turso Blog: Turso is joining Supabase to give every agent its own database (Oct 2, 2026)](https://turso.tech/blog/turso-is-joining-supabase)
  - [Supabase PR: $150M New Funding and Turso Acquisition (Oct 2, 2026)](https://www.prnewswire.com/news-releases/supabase-announces-150m-in-new-funding-and-turso-acquisition-302896752.html)
  - [Supabase Blog: Scale without limits — Multigres, OrioleDB, and dbarena (Oct 2, 2026)](https://supabase.com/blog/select-2026-scale-without-limits)
  - [What is Turso? (Updated Dec 17, 2026)](https://turso.tech/what-is-turso)
  - [SQLite for Production: Turso vs LiteFS vs Cloudflare D1 in 2026 (Dec 4, 2026)](https://kanopylabs.com/blog/sqlite-for-production-turso-litefs-d1)

---

## Executive Summary

The production SQLite landscape shifted decisively between late 2025 and December 2026 across two major axes:

1. **Litestream `v0.5.x` (`v0.5.0` → `v0.5.21`, Dec 2026) evolved from backup-only WAL shipping into a serverless object-storage VFS replica engine.** By replacing raw SQLite page uploads with the **LTX** changeset format (hierarchical compaction + ~1% trailer page indexes), Litestream now ships an experimental loadable SQLite **VFS extension** (`litestream-vfs`) that serves read replicas directly over HTTP byte-range requests from S3, **Cloudflare R2**, Tigris, or self-hosted **Garage**—plus **background hydration** (`LITESTREAM_HYDRATION_ENABLED=true`) that transitions a cold replica to `< 1 ms` local disk reads with bounded streaming memory, and an optimistic single-writer **Writable VFS** mode powering Fly.io Sprites.
2. **Supabase acquired Turso on October 2, 2026** (alongside a \$150M round, citing 1M+ new users and 4M databases/month with 70% created by AI agents; followed by a \$500M round at \$10.5B). Turso founders Glauber Costa (now Head of Agentic Services) and Pekka Enberg joined Supabase to position Turso's per-agent, file-based SQLite architecture as the entry rung of a three-tier ladder: **Turso (millions of lightweight per-agent DBs, Cloud or BYOC) → Supabase Postgres (OrioleDB) → Multigres (private-alpha sharded Postgres)**. Meanwhile, **LiteFS Cloud** is sunset (LiteFS remains FUSE-based beta), and **Cloudflare D1** offers global read replication via its Sessions API at zero extra replica cost.

For `developing-today/code`, this creates a clear architectural split: **Litestream `v0.5.21` + R2/Garage** is now the cleanest zero-lock-in, zero-server-overhead replication and cold-start read-replica pattern for homelab/`fleet` SQLite services; **Cloudflare D1** remains the lowest-friction edge store for `launchpad` Workers (watching out for unindexed full-table scan billing); and **post-acquisition Turso** warrants watching for pricing/roadmap evolution while `Turso Database` (Rust rewrite) matures toward 1.0 and Turso Cloud still serves most production workloads on `libsql`.

---

## Deep Dive 1: Litestream `v0.5.x` Architecture (LTX, VFS & Hydration)

### LTX File Format & Hierarchical Compaction

Litestream `v0.5.0` (Oct 2025) through `v0.5.21` (Dec 2026) replaced legacy raw-page WAL snapshots with **LTX** (Litestream Transaction) files:

- **Ordered page changesets**: Each LTX file stores deduplicated, transaction-ordered SQLite pages with a small **index trailer** (~1% of file size) mapping page numbers to byte offsets.
- **Compaction hierarchy**: `L0` segments upload every ~1 second and compact upward through timed levels (`L1` at 30s up to hourly levels), while `v0.5.21` (`#1514`) uploads full snapshots directly to `L9` to cut intermediate compaction overhead. Point-in-time recovery (PITR) selects the nearest snapshot plus the minimal LTX chain to the target timestamp, reading backwards and skipping superseded pages; `v0.5.20` (`#1568`) also opens restore-plan files concurrently.
- **Source DB side effects & lifecycle**: Litestream creates an internal `_litestream_lock` table in the source SQLite database to coordinate WAL checkpoints via rolled-back write-lock transactions (so replicated DBs are not byte-identical to pre-Litestream files, and `_litestream_lock` must not be dropped while running). Graceful shutdown (`SIGINT`/`SIGTERM`) is bounded by `shutdown-timeout` (default `30s`) with per-DB `shutdown-sync-timeout` retries.
- **Late-2026 operational tooling (`v0.5.21`)**: Adds `litestream doctor -check-s3 / -fix` for the AWS SDK v2 S3 region-precedence migration (`#1708`; custom S3 endpoints like R2, Tigris, and Garage are unaffected), a standalone `litestream mcp` subcommand (`#1693`), Unix-socket replication monitoring (`#1299`), local/replica LTX metrics (`#1011`), and per-artifact SBOMs alongside `litestream/litestream:0.5-scratch` images.

### Object-Storage VFS Read Replicas, Hydration & Writable VFS

Instead of running a FUSE daemon (like LiteFS) or downloading a multi-GB database before serving the first query, **Litestream VFS** (`litestream-vfs-v0.5.21`, distributed as native shared libraries for Linux x86_64/ARM64 and macOS Intel/Apple Silicon, plus `pip`/`npm`/`gem install litestream-vfs`) implements SQLite's C VFS interface directly against object storage:

1. **Cold-start page reads via HTTP range requests**: On open, the VFS computes a contiguous LTX restore plan (failing fast on gaps), reads only the ~1% index trailers, rewrites page 1 in memory to `DELETE` journal mode so SQLite treats the replica as a read-only rollback-journal database, and fetches individual pages on demand into an LRU cache (default `10 MB`).
2. **Two-index snapshot isolation**: A `main` page index serves active read transactions while a `pending` index buffers newly polled `L0`/`L1` LTX frames, preventing background polling from blocking readers.
3. **Background Hydration (`LITESTREAM_HYDRATION_ENABLED=true`)**: Streams compacted LTX pages to a local file in bounded memory (a 10 GB database hydrates with only index + cache RAM) while immediately serving queries from cache/remote storage. Once complete (`PRAGMA litestream_hydration_progress` reaches `100.0`), reads switch transparently to `< 1 ms` local disk I/O and stay current via incremental LTX polling. Since `v0.5.9`, setting `LITESTREAM_HYDRATION_PATH` persists the hydrated file and a companion `.meta` TXID file across restarts (auto-rehydrating if remote TXID regresses). Time-travel queries pause hydration and read directly from remote LTX files.
4. **Writable VFS (Single-Writer Optimistic Concurrency)**: Introduced in early 2026 (driving Fly.io's sub-second **Sprites** 100 GB storage stack), writable mode buffers dirty pages locally, checks whether the remote TXID has advanced unexpectedly before syncing (aborting on conflict), packages a new LTX file, and uploads it—combinable with background hydration for fast cold-start single-writer containers.

---

## Deep Dive 2: Supabase's Acquisition of Turso (Oct 2026) & Late-2026 Reality

On **October 2, 2026**, Supabase announced a **\$150M funding round** alongside its **acquisition of Turso** (later followed by a \$500M round at a \$10.5B valuation). Key verified facts vs. vendor roadmap positioning:

- **Strategic rationale**: Supabase reported adding >1M users and 4M databases/month, with **70% created by AI agents or coding tools**. Traditional Postgres-per-agent provisioning is too heavyweight; Turso's file-based, multi-tenant SQLite architecture provides instant copy-on-write branching, 11-nines S3 durability, and BYOC deployment at per-agent unit economics (citing customers such as Superhuman, Sauna.ai, CTO.new, and Mastra).
- **The three-tier graduation ladder**:
  1. **Turso** — Instant per-agent / per-tenant file databases (Cloud or BYOC).
  2. **Supabase Postgres** — Standard Postgres (with **OrioleDB** storage engine in its 18th beta).
  3. **Multigres** — Private-alpha, invite-only horizontally sharded Postgres (not yet production-ready) targeting petabyte scale without application rewrites.
- **What is production vs. still maturing (Dec 2026)**:
  - **Turso Cloud runs on `libsql`** for most production workloads today; **Turso Database** (the Rust ground-up rewrite of SQLite formerly called Limbo—adding `BEGIN CONCURRENT` MVCC, native vector search, native page encryption/BYOK, Wasm/browser execution, Tantivy FTS, and experimental DBSP incremental view maintenance) has **not yet reached 1.0** and marks several features experimental.
  - **Replication shift**: Turso dropped geographic edge replicas for new accounts (noting 70% of users never created one) in favor of **embedded replicas** (production) and **Turso Sync** (local reads/writes with explicit push/pull; offline writes remain labeled beta).
  - **Governance watchpoint**: Supabase committed to keeping Turso open source and running unchanged, though post-acquisition pricing and tier integration over 2027 remain an active risk to monitor.

---

## Production SQLite Comparison Matrix (December 2026)

| Dimension                      | Litestream `v0.5.21` (LTX + VFS)                                                              | Turso (Post-Supabase Acquisition)                                                                                | Cloudflare D1 (Sessions API)                                                                  | LiteFS (Fly.io)                                                  |
| :----------------------------- | :-------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- |
| **Replication Model**          | Async WAL → LTX files on S3/R2/Tigris/Garage (~1s `L0` + compaction)                          | Frame-level `libsql` sync (Embedded Replicas / Turso Sync)                                                       | Managed global read replicas via Sessions API                                                 | FUSE filesystem intercepting SQLite transactions                 |
| **Server / Infrastructure**    | Zero DB server; single Go binary + object storage                                             | Managed Turso Cloud (or BYOC / self-hosted `sqld`)                                                               | Fully serverless inside Cloudflare Workers                                                    | Self-managed cluster + FUSE mount (LiteFS Cloud sunset)          |
| **Read Replicas & Cold Start** | VFS extension reads straight from R2/S3; optional background hydration to `< 1 ms` local disk | Local embedded replica file (zero-latency reads after sync)                                                      | Automatic edge read replicas at zero extra replica cost                                       | Local read-only FUSE nodes                                       |
| **Write Model**                | Single writer (local file or optimistic Writable VFS)                                         | Primary in Cloud (Embedded Replicas) or local-first push/pull (Offline Writes beta); MVCC in pre-1.0 Rust engine | Single primary per DB (serialized writes)                                                     | Single primary with lease handoff                                |
| **Dec 2026 Pricing / Cost**    | OSS (Apache-2.0); pay only object storage (R2 zero egress) + compute                          | Free (100 DBs, 5 GB, 500M reads/10M writes); Dev \$4.99/mo; Scaler \$24.92/mo (annual); Pro \$416.58/mo          | Free (5M reads/100k writes/day); Workers Paid \$5/mo (25B reads, 50M writes/mo; \$0.75/GB-mo) | OSS (beta); pay host VMs + volumes + separate Litestream backups |
| **Wasm / Android / Mobile**    | Native C/Go VFS extension (Linux/macOS); not a browser/Android APK VFS                        | Native mobile SDKs + Wasm/browser build in Rust Turso Database                                                   | HTTP/Workers binding only (no embedded Android/Wasm engine)                                   | Linux FUSE only (no mobile/Wasm)                                 |

### Key Failure Modes & Gotchas

1. **Litestream VFS & Writable VFS**:
   - VFS is still explicitly tagged **Experimental** (`v0.5.21`). Gaps in contiguous LTX history cause fast open failures; always verify retention/compaction windows and run `litestream doctor` on S3 upgrades.
   - Writable VFS assumes a **strict single writer**—it aborts on remote TXID conflict rather than merging concurrent writers. Pair with an external lease/lock (or single-owner container) for write safety.
   - High-frequency time-travel queries bypass local hydration and hit remote object storage directly.
2. **Turso / `libsql` vs. Turso Database (Rust)**:
   - Do not conflate `libsql` (production Turso Cloud backend) with pre-1.0 Rust `Turso Database` (`BEGIN CONCURRENT` MVCC, DBSP IVM, Tantivy FTS). Verify exact engine maturity before betting production multi-writer workloads on it.
   - Offline writes synchronize whole-database WAL frames, which simplifies per-tenant apps but breaks down if a single shared DB grows large or has heavy multi-device write contention.
3. **Cloudflare D1**:
   - Row-billed pricing makes unindexed full-table scans unexpectedly expensive; enforce `EXPLAIN QUERY PLAN` checks in CI for every D1 query.

---

## Relevance & Concrete Recommendations for `developing-today/code`

1. **`fleet` & Homelab (Talos + Garage / Cloudflare R2)**: Adopt **Litestream `v0.5.21`** backed by **Cloudflare R2** (zero egress) or self-hosted **Garage S3** for stateful single-writer SQLite services that do not justify a full CloudNativePG or Raft (`rqlite`) cluster. Use `litestream-vfs` with `LITESTREAM_HYDRATION_ENABLED=true` for stateless read-only analytics/reporting replicas that need sub-second startup and `< 1 ms` steady-state reads.
2. **`launchpad` (Cloudflare Workers)**: Keep **Cloudflare D1** (with Sessions API read replication) or Durable Objects SQLite as the default serverless relational store inside Workers—avoiding cross-cloud egress to Turso Cloud unless a workload specifically needs per-agent isolated database files or offline mobile sync.
3. **`id` (Local-First / Mobile / Wasm)**: Track **Turso Database (Rust)** and **Turso Sync** (now backed by Supabase's balance sheet) for on-device encrypted SQLite + vector RAG on Android/Wasm, while keeping an exit path (standard SQLite files + Litestream LTX or PowerSync/ElectricSQL) in case post-acquisition Turso Cloud pricing shifts in 2027.

---

## Related Research Catalog Entries

- [Turso 0.8.4 & Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md) — Deep dive into the Rust Turso Database storage engine that now sits under Supabase's agentic-database strategy.
- [Turso / Limbo Rust SQLite & Cloudflare D1 Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md) — Earlier architectural baseline on Turso's Rust rewrite and Cloudflare D1 Sessions API consistency.
- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md) — Alternative Cloudflare-native per-tenant SQLite pattern when workloads live inside Workers rather than external containers.
- [rqlite v10.10.2 CDC & Raft-SQLite vs. Turso MVCC and etcd for `fleet` & Homelab Control State (2026)](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md) — Contrasts Raft-replicated HA SQLite (`rqlite`) against Litestream's async object-storage replication and Turso's per-tenant sync.
- [Garage v2.6 vs. RustFS, VersityGW, and Cloudflare R2 for Homelab & `fleet` Object Storage (2026)](./garage-v26-vs-rustfs-versitygw-and-cloudflare-r2-for-homelab-and-fleet-object-storage-2026.md) — Guides the S3-compatible storage backend choice underneath Litestream `v0.5.21` LTX and VFS replicas.
