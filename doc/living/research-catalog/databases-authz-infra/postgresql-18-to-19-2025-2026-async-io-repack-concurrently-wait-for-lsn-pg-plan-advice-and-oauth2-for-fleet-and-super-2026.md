# PostgreSQL (`18`–`19`, 2025–2026): Asynchronous I/O (`worker` vs. `io_uring`), `REPACK (CONCURRENTLY)`, `WAIT FOR LSN`, `pg_plan_advice`, and OAuth 2.0 for `Fleet` and `Super`

- **Status**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
  - [neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md](./neon-serverless-postgres-2025-2026-rust-pageserver-paxos-safekeeper-sharding-grpc-page-api-and-databricks-lakebase-2026.md)
  - [electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md](./kanidm-15-to-112-2025-2026-rust-iam-openssl-removal-aws-lc-rs-rfc8693-oidc-and-tpm-unixd-2026.md)

## 1. Architecture & 2025–2026 Evolution (`18.0` -> `19.0`)

PostgreSQL remains the shared storage substrate beneath `CloudNativePG`, `Neon`, `ElectricSQL`, `Multigres`/`OrioleDB`, `SpiceDB`, and `OpenFGA`. Across **PostgreSQL 18** (released September 25, 2025; [PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html), [Announcement](https://www.postgresql.org/about/news/postgresql-18-released-3142/)) and **PostgreSQL 19** (released November 19, 2026; [PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/release/19.0/), [Announcement](https://www.postgresql.org/about/news/postgresql-19-released-3449/)), core PostgreSQL absorbed six operational capabilities that teams previously stitched together with third-party extensions, restarts, or application-layer workarounds:

1. **Asynchronous I/O (`AIO`) Subsystem (`18` -> `19`)**:
   - **PG 18** replaced strictly synchronous OS readahead with an explicit AIO subsystem controlled by `io_method` (`worker` default, `io_uring` on Linux, or legacy `sync`), accelerating sequential scans, bitmap heap scans, and `VACUUM`, with live inspection via `pg_aios` ([PostgreSQL 18 Announcement](https://www.postgresql.org/about/news/postgresql-18-released-3142/), [Aiven AIO Analysis](https://aiven.io/blog/exploring-why-postgresql-18-put-asynchronous-io-in-your-database)).
   - **PG 19** added **automatic scaling of `io_method = worker` background processes** (reducing manual `io_workers` tuning regressions), improved AIO read-ahead scheduling for large requests, added streaming reads for hash-index bulk deletion and GIN vacuuming, and exposed AIO metrics directly in `EXPLAIN (ANALYZE, IO)` and `auto_explain` ([PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/release/19.0/), [PG 19 Announcement](https://www.postgresql.org/about/news/postgresql-19-released-3449/)).
2. **Online Table Reorganization (`REPACK (CONCURRENTLY)`, `19`)**:
   - Replaces the long-standing `pg_repack` external extension and lock-heavy `VACUUM FULL` / `CLUSTER` maintenance windows with a core SQL command (`REPACK (CONCURRENTLY) <table_name>`) backed by logical replication slots (`max_repack_replication_slots`) so bloated tables can reclaim disk space and cluster by index without blocking concurrent reads or writes ([PostgreSQL 19 Release Notes](https://www.postgresql.org/docs/current/release-19.html), [Google Cloud SQL PG 19 Blog](https://cloud.google.com/blog/products/databases/postgresql-19-now-available-on-cloud-sql)).
3. **In-Core Plan Stability (`pg_plan_advice` & `pg_stash_advice`, `19`)**:
   - Introduces a core planner-advisor framework (`EXPLAIN (PLAN_ADVICE)`, `SET pg_plan_advice.advice`) and a shared-memory + disk-persisted stash extension (`pg_stash_advice`, keyed by query ID and stash name) to lock or adjust regressed query plans without touching application SQL or maintaining out-of-tree `pg_hint_plan` ([PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/release/19.0/), [Bytebase PG 19 Deep Dive](https://www.bytebase.com/blog/postgres-19-features-im-excited-about/)).
4. **Read-Your-Writes on Standbys (`WAIT FOR LSN`, `19`) & Zero-Restart Logical Replication (`19`)**:
   - Standbys can now execute `WAIT FOR LSN '<lsn>'` (waiting until a WAL position is written, flushed, or replayed), eliminating sticky-to-primary routing hacks for read-after-write consistency ([PostgreSQL 19 Release Notes](https://www.postgresql.org/docs/current/release-19.html), [Google Cloud SQL PG 19 Blog](https://cloud.google.com/blog/products/databases/postgresql-19-now-available-on-cloud-sql)).
   - Logical replication can now be enabled **automatically without a server restart** when `wal_level = replica`, and logical replication now synchronizes **sequence values** (`ALTER SUBSCRIPTION ... REFRESH SEQUENCES`) and supports `postgres_fdw` server definitions (`CREATE SUBSCRIPTION ... SERVER`) ([PostgreSQL 19 Release Notes](https://www.postgresql.org/docs/current/release-19.html)).
5. **Developer & Indexing Primitives (`18` -> `19`)**:
   - **PG 18**: Native `uuidv7()` (RFC 9562 timestamp-ordered UUIDs with `uuid_extract_timestamp()`), B-tree **skip scans** for multicolumn indexes without leading equality predicates, **virtual generated columns** as the default, parallel GIN index builds, `NOT NULL ... NOT VALID` two-phase constraint rollouts, `RETURNING OLD / NEW`, and `pg_upgrade` preserving optimizer statistics plus `--swap` ([PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html), [Xata PG 18 Deep Dive](https://xata.io/blog/going-down-the-rabbit-hole-of-postgres-18-features)).
   - **PG 19**: `INSERT ... ON CONFLICT DO SELECT ... RETURNING` (single-round-trip get-or-create without fake updates/bloat), `IGNORE NULLS` / `RESPECT NULLS` window functions, parallel autovacuum of table indexes with priority scoring, `postgres_fdw` `import_stats`, multi-channel `LISTEN`/`NOTIFY` scalability, **JIT disabled by default**, **TOAST default compression changed to `lz4`** (when compiled with LZ4), and `log_lock_waits = on` by default ([PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/release/19.0/), [PG 19 Announcement](https://www.postgresql.org/about/news/postgresql-19-released-3449/)).
6. **Authentication & Storage Integrity Defaults (`18` -> `19`)**:
   - **PG 18** enabled `initdb` **data checksums by default**, deprecated MD5 passwords (`md5_password_warnings`), and added native **OAuth 2.0 (`SASL OAUTHBEARER`, RFC 7628)** via `pg_hba.conf` `method=oauth` and pluggable `oauth_validator_libraries` (with `libpq` implementing RFC 8628 device authorization flow) ([PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html), [EDB OAuth2 Overview](https://www.enterprisedb.com/blog/preview-postgresql-18s-oauth2-authentication-1-explore-how-it-works)).

## 2. Design Trade-Offs, Failure Modes & Benchmarks

- **`io_method = worker` vs. `io_uring` in Hardened Containers (Talos / Kubernetes)**:
  - Upstream and community benchmarks report **2x–3x faster sequential scans, bitmap heap scans, and `VACUUM`** under AIO on high-latency cloud or network-attached block storage, while index scans see minimal change and PG 18 AIO applies only to reads (writes remain synchronous) ([PostgreSQL 18 Announcement](https://www.postgresql.org/about/news/postgresql-18-released-3142/), [Xata PG 18 Deep Dive](https://xata.io/blog/going-down-the-rabbit-hole-of-postgres-18-features)).
  - **Security & Seccomp Failure Mode**: Container runtimes (containerd/Docker `RuntimeDefault` seccomp) frequently block `io_uring` syscalls due to Linux kernel privilege-escalation history; loosening seccomp (`seccomp=unconfined`) widens container-escape blast radius if a Postgres role is compromised ([docker-library/postgres#1365](https://github.com/docker-library/postgres/issues/1365)). With **PG 19's auto-scaling `io_method = worker`**, hardened Talos/Kubernetes clusters get most of the AIO throughput win without exposing `io_uring` syscalls.
- **B-Tree Skip Scan Cardinality Cliff**:
  - Skip scans shine only when skipped leading columns have **low cardinality** (e.g., `tenant_tier`, `region`, `status`). On high-cardinality leading columns, skip scans degenerate toward full index scans and still require dedicated secondary indexes ([Xata PG 18 Deep Dive](https://xata.io/blog/going-down-the-rabbit-hole-of-postgres-18-features)).
- **OAuth 2.0 Role Lifecycle & Validator Coupling**:
  - PG 18 OAuth 2.0 handles **authentication only**, not RBAC/role provisioning, and requires a compiled server-side validator shared library (`oauth_validator_libraries`) plus `pg_ident.conf` or `delegate_ident_mapping=1` ([EDB OAuth2 Overview](https://www.enterprisedb.com/blog/preview-postgresql-18s-oauth2-authentication-1-explore-how-it-works)). Enabling `delegate_ident_mapping=1` without strict token-to-role binding inside the validator creates a privilege-escalation hazard.
- **`pg_stash_advice` Overuse & `REPACK` Locking**:
  - `pg_plan_advice` carries planning overhead even when the plan is unchanged—treat it as a surgical incident-mitigation scalpel for regressed query IDs rather than a blanket hinting layer ([Bytebase PG 19 Deep Dive](https://www.bytebase.com/blog/postgres-19-features-im-excited-about/)).
  - Default `REPACK` (without `CONCURRENTLY`) still acquires `ACCESS EXCLUSIVE`; always enforce `REPACK (CONCURRENTLY)` in automation and budget `max_repack_replication_slots` + transient disk headroom for the rewritten table copy.
- **Upgrade & Compatibility Gotchas (`17` -> `18` -> `19`)**:
  - PG 18's default `initdb` checksums mean `pg_upgrade` from older non-checksum clusters requires matching checksum settings (`--no-data-checksums` or enabling checksums beforehand). PG 18 also disallows unlogged partitioned tables and changes `AFTER` trigger execution role semantics to queue-time role ([PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html)).
  - PG 19 disables JIT by default—analytical workloads that previously benefited from LLVM JIT must opt back in explicitly (`jit = on`), while OLTP clusters stop suffering surprise JIT compilation spikes ([PG 19 Announcement](https://www.postgresql.org/about/news/postgresql-19-released-3449/)).

## 3. Standards, Cross-Platform, Wasm & Android Implications

- **Standards**: `uuidv7()` aligns with **RFC 9562**; OAuth 2.0 authentication implements **RFC 7628** (`SASL OAUTHBEARER`) with `libpq` device authorization (**RFC 8628**); `IGNORE NULLS` / `RESPECT NULLS` aligns with SQL standard window-function semantics.
- **Wasm (`PGlite`) & Android**:
  - Browser/Wasm Postgres builds such as **PGlite** run PostgreSQL in **single-user mode** compiled to Wasm ([electric-sql/pglite](https://github.com/electric-sql/pglite/blob/main/README.md)), so server-only multi-process features (`io_method = worker`, `io_uring`, parallel autovacuum, `REPACK (CONCURRENTLY)` replication slots, and `WAIT FOR LSN` standbys) do not apply inside single-process Wasm runtimes—whereas SQL/schema primitives (`uuidv7()`, virtual generated columns, `ON CONFLICT DO SELECT`, skip scans) carry over cleanly once PGlite tracks PG 18/19.
  - For **Android (`id` / `Launchpad`)**, PostgreSQL remains a server-side datastore (paired with local SQLite/Turso or sync engines like ElectricSQL), where PG 19's zero-restart logical replication + `WAIT FOR LSN` simplifies edge-to-cloud sync topologies and read-replica fan-out.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: All PG 18 (Sep 25, 2025) and PG 19 (Nov 19, 2026) features, default changes (data checksums in 18; `jit = off`, `lz4` TOAST, `log_lock_waits = on` in 19), `REPACK (CONCURRENTLY)`, `WAIT FOR LSN`, `pg_plan_advice`/`pg_stash_advice`, auto-scaling `io_method = worker`, and online logical replication from `wal_level = replica` are verified directly against official PostgreSQL 18/19 release notes and announcements.
- **Vendor / Community Benchmark Claims**: The 2x–3x AIO scan/vacuum speedups and low-cardinality skip-scan order-of-magnitude gains are upstream/community benchmark figures; actual gains depend heavily on NVMe vs. network-attached storage latency (e.g., local NVMe vs. LINSTOR/DRBD vs. cloud EBS/PD).
- **Speculation / Forward-Looking**: Exact release timelines for CloudNativePG image catalogs shipping PG 19.x with pre-packaged Rust OAuth2 validators and PGlite rebasing onto PG 18/19 are not yet pinned; validate against live CNPG release notes before bumping production clusters.

## 5. Concrete Relevance & Recommendations for `Fleet`, `Super`, `id`, and Homelab

1. **Standardize `Fleet` & `Super` CloudNativePG Clusters on PG 19 with `io_method = worker`**:
   - On Talos Linux + Kubernetes (`CloudNativePG >= 1.30`), keep `io_method = worker` (auto-scaling in PG 19) under strict `RuntimeDefault` seccomp—do **not** weaken seccomp for `io_uring` unless an isolated single-tenant benchmark proves a bottleneck on NVMe/LINSTOR.
2. **Retire `pg_repack` & Sticky-Primary Read Hacks**:
   - Adopt core `REPACK (CONCURRENTLY)` for high-churn `Fleet`/`Super` tables and use `WAIT FOR LSN` on CNPG read replicas to keep read-after-write traffic off the primary (and complement `SpiceDB`/`OpenFGA` Postgres datastores).
3. **Adopt `uuidv7()` + `ON CONFLICT DO SELECT` in New Schemas**:
   - Use native `uuidv7()` for distributed primary keys across `Super`/`Fleet` services to eliminate random UUIDv4 B-tree page splits, and replace `ON CONFLICT DO UPDATE` no-op workarounds with `ON CONFLICT DO SELECT ... RETURNING` to stop unnecessary tuple bloat and trigger churn.
4. **Enable Zero-Restart Logical Replication for CDC / Sync Engines**:
   - Keeping `wal_level = replica` while dynamically enabling logical replication in PG 19 removes a major operational hurdle for attaching `ElectricSQL` or CDC consumers to existing `Fleet` databases without downtime.
5. **Evaluate Kanidm OIDC -> PG 18/19 OAuth 2.0 via Rust Validator**:
   - Pair `Kanidm` OIDC tokens with a minimal Rust `oauth_validator_libraries` module (keeping explicit `pg_ident.conf` role mapping rather than permissive `delegate_ident_mapping=1`) for passwordless DBA and service-account access once CNPG exposes declarative validator packaging.

## 6. Primary Citations

- [PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html)
- [PostgreSQL 18 Released! (Sep 25, 2025)](https://www.postgresql.org/about/news/postgresql-18-released-3142/)
- [PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/release/19.0/)
- [PostgreSQL 19 Current Release Notes (`E.1`)](https://www.postgresql.org/docs/current/release-19.html)
- [PostgreSQL 19 Released! (Nov 19, 2026)](https://www.postgresql.org/about/news/postgresql-19-released-3449/)
- [Google Cloud Blog: PostgreSQL 19 now available on Cloud SQL (Dec 17, 2026)](https://cloud.google.com/blog/products/databases/postgresql-19-now-available-on-cloud-sql)
- [Bytebase: PostgreSQL 19 features (`pg_plan_advice`, `pg_stash_advice`, parallel autovacuum)](https://www.bytebase.com/blog/postgres-19-features-im-excited-about/)
- [EDB: PostgreSQL 18 OAuth2 Authentication Overview](https://www.enterprisedb.com/blog/preview-postgresql-18s-oauth2-authentication-1-explore-how-it-works)
- [Aiven: Exploring why PostgreSQL 18 put asynchronous I/O in your database](https://aiven.io/blog/exploring-why-postgresql-18-put-asynchronous-io-in-your-database)
- [Xata: Going down the rabbit hole of Postgres 18 features](https://xata.io/blog/going-down-the-rabbit-hole-of-postgres-18-features)
- [docker-library/postgres#1365: `io_method = io_uring` and seccomp security trade-offs](https://github.com/docker-library/postgres/issues/1365)
- [electric-sql/pglite README (Single-User Mode Wasm Postgres)](https://github.com/electric-sql/pglite/blob/main/README.md)
