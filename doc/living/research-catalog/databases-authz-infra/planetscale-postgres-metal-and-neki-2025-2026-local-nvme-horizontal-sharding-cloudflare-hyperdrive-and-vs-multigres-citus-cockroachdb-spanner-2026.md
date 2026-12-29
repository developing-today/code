# PlanetScale for Postgres, PlanetScale Metal, and Neki (2025–2026): Local NVMe Architecture, Horizontal Sharding, Cloudflare Hyperdrive, and Trade-Offs vs. Multigres, Citus, CockroachDB, and Spanner

- **Category:** `databases-authz-infra` (Research Library Lane 4)
- **Status:** Researched (`2026-12-29`)
- **Next Refresh:** `2027-03-29` (track Neki GA / cross-shard transaction support, Postgres 19.1 GA rollout, and Multigres sharding milestones)
- **Program Relevance:** `Super`, `Fleet`, `Launchpad`, `id`, `Cloudflare/Nix`, Talos/LINSTOR homelab comparison
- **Related Catalog Articles:**
  - [Multigres 0.1, OrioleDB, and PgDog (2026)](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
  - [Citus 13 to 15.0 (2025–2026)](./citus-13-to-150-2025-2026-pg17-pg19-mx-safe-restore-points-sorted-merge-repack-security-hardening-and-vs-cockroachdb-spanner-multigres-for-fleet-and-super-2026.md)
  - [Vitess 23 to 25 (2026)](./vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md)
  - [CockroachDB and Pebble Sep 2026 Closed-Source Transition](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
  - [PostgreSQL Connection Poolers (2025–2026): PgBouncer, Supavisor, PgDog, and Cloudflare Hyperdrive](./postgresql-connection-poolers-2025-2026-pgbouncer-124-to-1262-cves-supavisor-pgdog-and-cloudflare-hyperdrive-for-fleet-launchpad-and-super-2026.md)
  - [Neon Pageserver vs. CloudNativePG and LINSTOR on Talos and R2](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
  - [Google Cloud Spanner Late-2026 Update](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)

## 1. Executive Summary

Between March 2025 and December 2026, PlanetScale expanded from a Vitess-only managed MySQL vendor into a full PostgreSQL platform anchored on three architectural bets:

1. **PlanetScale Metal (March 2025):** Replacing cloud network-attached storage (EBS/PD) with **direct-attached local NVMe SSDs** on shared-nothing compute nodes, relying on synchronous 3-AZ replication and automated failovers for durability rather than storage-layer replication.
2. **PlanetScale for Postgres (Preview July 2025, GA September 2025):** Running unmodified upstream PostgreSQL (`17.12` and `18.7` default as of December 2026; `19.0` in preview pending `19.1` validation in Q1 2027) managed by a proprietary Kubernetes operator, paired with custom closed-source operational extensions (**Database Traffic Control** and **TIN** full-text search) and native **Cloudflare Workers + Hyperdrive** provisioning.
3. **Neki (Platform Preview September 10, 2026):** A clean-room horizontal PostgreSQL sharding layer built by the Vitess team—explicitly **not** a Vitess fork—that places a Postgres-wire-protocol router, dual-ended connection pooling sidecars, a JSON data topology, and online resharding workflows in front of unmodified PostgreSQL shards.

**Bottom line for `developing-today/code`:** PlanetScale Metal validates the shared-nothing local-NVMe thesis we already favor for bare-metal Talos + CloudNativePG + LINSTOR/NVMe clusters, and PlanetScale + Cloudflare Hyperdrive is a pragmatic managed Postgres option for **Launchpad** edge apps when zero-ops low latency matters more than FOSS self-hostability. However, **Neki is closed-source, managed-only, still in non-production platform preview, and lacks atomic cross-shard commits as of December 2026**, making it unsuitable as a sovereign or self-hosted core for **Fleet** or **Super** compared to **Citus 15**, **CloudNativePG**, or **Google Cloud Spanner** (where true distributed transactions are required).

## 2. History & Evolution (2025–2026)

| Date | Milestone | Verification Status |
| :--- | :--- | :--- |
| **Apr 8, 2024** | Hobby free tier deprecated; PlanetScale shifts to paid-only clusters | Verified ([PostgresHosts](https://postgreshosts.com/providers/planetscale/)) |
| **Mar 11, 2025** | **PlanetScale Metal** announced (local NVMe shared-nothing storage) | Verified ([PlanetScale Blog](https://planetscale.com/blog/planetscale-metal-theres-no-replacement-for-displacement)) |
| **Jul 1, 2025** | **PlanetScale for Postgres** private preview + initial Metal benchmarks | Verified ([PlanetScale Blog](https://planetscale.com/blog/benchmarking-postgres)) |
| **Sep 22, 2025** | **PlanetScale for Postgres** GA + Cloudflare Workers partnership announced | Verified ([InfoQ](https://www.infoq.com/news/2025/10/planetscale-metal-postgres/), [PostgresHosts](https://postgreshosts.com/providers/planetscale/)) |
| **Jan 29, 2026** | Official hosted OAuth **MCP Server** (20 tools, per-DB read-only/full RBAC) | Verified ([PostgresHosts](https://postgreshosts.com/providers/planetscale/)) |
| **Feb 19, 2026** | Cloudflare Hyperdrive + Workers + Durable Objects reference architecture | Verified ([PlanetScale Blog](https://planetscale.com/blog/cloudflare-hyperdrive-real-time)) |
| **Mar 23, 2026** | **Database Traffic Control** reverse leaky-bucket admission controller detailed | Verified ([PlanetScale Blog](https://planetscale.com/blog/behind-the-scenes-how-traffic-control-works)) |
| **Sep 10–11, 2026** | **Neki** sharded Postgres platform preview + 118M QPS 512-shard benchmark | Verified ([Introducing Neki](https://planetscale.com/blog/introducing-neki), [118M QPS](https://planetscale.com/blog/118-million-queries-per-second-on-neki)) |
| **Sep 16–17, 2026** | **TIN** BM25 full-text search extension + **Lead** slow open-source CI twin | Verified ([TIN Changelog](https://planetscale.com/changelog/tin-text-search), [Introducing Lead](https://planetscale.com/blog/introducing-lead)) |
| **Nov 18, 2026** | Cloudflare Startup Program unified billing for Hyperdrive-linked PlanetScale | Verified ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-11-18-hyperdrive-planetscale-startup-program/)) |
| **Dec 9, 2026** | PostgreSQL `19.0` preview (held back from GA until `19.1` in Q1 2027) | Verified ([PlanetScale Blog](https://planetscale.com/blog/whats-the-rush-postgres-19-0-at-planetscale)) |
| **Dec 18, 2026** | **Neki External Shards**: online import from RDS/Aurora/Cloud SQL/AlloyDB/Supabase | Verified ([DBDraft](https://dbdraft.dev/blog/postgres-sharding-2026-neki-multigres-pgdog-citus)) |

## 3. Architecture Deep Dive

### 3.1 PlanetScale Metal & Fault Tolerance

Traditional managed cloud Postgres (RDS, Aurora, Cloud SQL, Neon) separates compute from network-attached block or page storage, trading sub-millisecond I/O for independent storage scaling and fast instance replacement. PlanetScale Metal inverts this trade-off ([PlanetScale Metal](https://planetscale.com/blog/planetscale-metal-theres-no-replacement-for-displacement), [Principles of Extreme Fault Tolerance](https://planetscale.com/blog/the-principles-of-extreme-fault-tolerance)):

- **Shared-Nothing Local NVMe:** Compute instances (e.g., AWS `i4i` / `i8g` NVMe instances) attach directly to local NVMe SSDs, eliminating the network hop and EBS/io2 IOPS ceilings. An `i4i.4xlarge` delivers `220,000` random write / `400,000` random read IOPS vs. `40,000` EBS IOPS on `r6i.4xlarge` (vendor-cited AWS specs).
- **Control Plane / Data Plane Isolation:** The data plane (query routing layer + database clusters) has zero runtime dependency on the control plane (billing, provisioning, dashboard). Each HA cluster deploys **1 primary + at least 2 replicas across 3 availability zones**.
- **Durability via Synchronous Replication:** PostgreSQL `synchronous_commit` ensures commits are durable on at least one replica before acknowledging the client. Because local NVMe is ephemeral on host death, PlanetScale pairs 3-AZ replication with automated continuous backups and weekly planned failover drills ("Always be Failing Over"), claiming typical automatic failover completion in under 30 seconds via its custom Kubernetes operator ([PlanetScale Postgres](https://planetscale.com/postgres)).
- **Network-Attached Fallback:** For cost-sensitive or non-HA workloads, PlanetScale still offers network-attached EBS (`gp3`: 3,000 IOPS / 125 MiB/s included, scaling up to 80,000 IOPS / 2,000 MiB/s and 64 TB max). Single-node non-HA (`PS-5`, `$5/mo`) is restricted to EBS; Metal requires HA (`$50/mo` minimum).

### 3.2 Neki Sharded PostgreSQL Architecture

Rather than forking Vitess or rewriting PostgreSQL's storage engine, Neki keeps **stock PostgreSQL** on every shard and splits responsibilities across four subsystems ([Introducing Neki](https://planetscale.com/blog/introducing-neki)):

1. **Neki Routers:** Stateless, horizontally/vertically scalable proxy nodes speaking the standard PostgreSQL wire protocol. Each router embeds a full PostgreSQL query parser, a distributed query planner, and query buffering, routing single-shard queries directly and scattering/gathering multi-shard reads back into a single result stream.
2. **Shards & Shard Groups:** Each shard is a full 3-AZ HA PostgreSQL cluster (1 primary + >=2 replicas) with unmodified storage and extensions. Tables are assigned to **shard groups**, each with its own configuration profile (instance size, storage type, replica count, GUCs, and extensions).
3. **Dual-Ended Connection Pooling:** Sidecars co-located beside every PostgreSQL instance coordinate directly with Neki routers. Because Neki controls both ends of the wire, it sizes connection pools dynamically to actual backend capacity rather than relying on static external PgBouncer limits.
4. **Control Plane, JSON Data Topology & Online Workflows:** A JSON data topology defines **shard indexes** (routing column + hash function) and shard group mappings, cached by every router. Schema changes, major upgrades, failovers, imports (including Dec 18, 2026 **External Shards** from RDS/Aurora/Cloud SQL/AlloyDB/Supabase with optional reverse replication for rollback), and online resharding run as workflows controlled via `__neki` metafunctions over a standard `psql` connection. Users can start unsharded on a single primary and reshard later without rewriting the application connection string.

### 3.3 Proprietary Operational Extensions: Database Traffic Control & TIN/Lead

PlanetScale differentiates its managed Postgres runtime with closed-source extensions that highlight an increasingly sharp **open-core / closed-engine** boundary:

- **Database Traffic Control (March 2026):** Hooks into PostgreSQL query execution to enforce concurrency caps, per-query estimated cost ceilings, and cumulative resource budgets modeled as a **reverse leaky bucket** (debt accumulates per query and drains at a configured server-share rate; queries that would overflow burst capacity are rejected *before* execution rather than burning CPU until `statement_timeout`). Rules serialize to `traffic_control.rules` and `traffic_control.budgets` JSON GUCs and propagate to all replicas in 1–2 seconds without restarts ([How Traffic Control Works](https://planetscale.com/blog/behind-the-scenes-how-traffic-control-works)). Static-analysis query blocking lives separately in `pg_strict`.
- **TIN & Lead (September 2026):** **TIN** is a proprietary BM25 full-text search index extension (`WHERE col ==> 'terms'`, vendor-claimed 3–30× faster than competing Postgres FTS indexes, `10,260 QPS` at `2 ms p99` on an 8.0 GB Wikipedia corpus). To let customers run CI without exposing TIN's engine, PlanetScale released **Lead**, an open-source drop-in twin with identical SQL/TINQL/ACID/BM25/highlighting semantics that intentionally executes every query as a full table scan (taking ~4 minutes on the same 8 GB corpus; `170 ms` on 3.4 MB *War and Peace*) ([TIN Changelog](https://planetscale.com/changelog/tin-text-search), [Introducing Lead](https://planetscale.com/blog/introducing-lead)).

## 4. Benchmarks, Pricing & Claim Audit

Distinguishing **verified platform facts** from **vendor-published benchmarks**:

| Metric / Claim | Reported Figure | Classification & Caveats |
| :--- | :--- | :--- |
| **Neki 512-shard throughput** | `118,538,803 QPS` sustained 16 min (peak `118.75M QPS`), `1.22 PiB` data, `6.06 ms` router p99 / `13.95 ms` client p99, `15.8M` read IOPS, `>2 Tb/s` network, `67` errors/sec (1 in 1.8M) | **Vendor benchmark** ([118M QPS on Neki](https://planetscale.com/blog/118-million-queries-per-second-on-neki)). **Major caveat:** Single-shard primary-key point `SELECT` only—zero writes, zero joins, zero cross-shard queries. Runs on `512 × r8g.16xlarge` primaries + `480 × 8xlarge` routers. |
| **PlanetScale Metal latency** | Real 1M QPS workload migrated from NAS (`~1 ms` I/O) to Metal (`µs` I/O) dropped p99 query latency from `9 ms` to `4 ms` | **Vendor case study** ([PlanetScale Metal](https://planetscale.com/blog/planetscale-metal-theres-no-replacement-for-displacement)). Physically plausible given NVMe vs. network hop, but workload-specific. |
| **Postgres Metal vs. Aurora/AlloyDB/Neon/Supabase** | Outperforms rivals on Percona 500 GB TPCC + sysbench read-only on `i8g` M-320 (4 vCPU, 32 GiB RAM, 937 GB NVMe) | **Vendor benchmark** ([Benchmarking Postgres](https://planetscale.com/blog/benchmarking-postgres)). Methodology published, but compares PlanetScale Metal defaults against single-instance network-storage tiers of competitors. |
| **Neki post-launch DML speedups** | Distributed `INSERT ... SELECT` ~76× faster; `COPY` ingest ~5× faster | **Unverified vendor claim** noted by [DBDraft](https://dbdraft.dev/blog/postgres-sharding-2026-neki-multigres-pgdog-citus). |
| **Pricing & Limits (Dec 2026)** | No free tier. Single-node EBS PS-5: `$5/mo`; 3-node HA EBS PS-5: `$15/mo`; Metal HA: from `$50/mo`. 10 GB EBS included (max 64 TB); 100 GB/mo prod egress (10 GB/mo PS-5/dev). 57 extensions (34 native, 19 community, 4 PlanetScale). 22 regions (AWS/GCP/Azure). | **Verified** via independent audit ([PostgresHosts](https://postgreshosts.com/providers/planetscale/)). Note: branches run on dedicated clusters (billed per branch, not copy-on-write), and no in-place major version upgrades (online migration required). |

## 5. Failure Modes, Operational Caveats & Licensing Risks

1. **No Atomic Cross-Shard Commits in Neki (Dec 2026):** As documented in [DBDraft's Dec 2026 audit](https://dbdraft.dev/blog/postgres-sharding-2026-neki-multigres-pgdog-citus), Neki's platform preview lacks atomic cross-shard commits and explicitly warns against production use due to expected breaking changes. Any multi-shard invariant (e.g., cross-tenant transfers or global uniqueness outside the shard key) must be redesigned or handled in application logic.
2. **Closed-Source Vendor Lock-In:** Unlike Apache-2.0 Vitess, PlanetScale has published **no source code or open-source license for Neki**, Database Traffic Control, or TIN (only the intentionally slow `Lead` CI stub is open). Combined with CockroachDB's September 2026 closed-source repo transition, adopting Neki creates hard managed-cloud lock-in.
3. **Ephemeral NVMe Rebuild Blast Radius:** Local NVMe eliminates EBS latency jitter, but losing a node forces full replica reprovisioning from backup/peers rather than detaching and reattaching a network volume. On multi-terabyte shards, concurrent AZ or replica loss during rebuild elevates recovery risk—mitigated by PlanetScale's 3-AZ synchronous commits, but operationally heavier than shared storage.
4. **TLS Termination Visibility:** Connections require TLS, but TLS terminates at PlanetScale's proxy so `pg_stat_ssl` inside PostgreSQL reports no SSL ([PostgresHosts](https://postgreshosts.com/providers/planetscale/)).
5. **Non-CoW Branching Cost:** Unlike Neon's copy-on-write Pageserver branches, each PlanetScale Postgres branch provisions a dedicated cluster, making ephemeral per-PR branching materially more expensive at high branch counts.
6. **Major Upgrade & ABI Risk:** PlanetScale does not perform in-place `pg_upgrade` major upgrades (requiring online migration to a new cluster) and deliberately delays GA on `.0` releases (holding Postgres `19.0` in preview until `19.1` in Q1 2027 after prior minor-release ABI/text regressions) ([Postgres 19.0 at PlanetScale](https://planetscale.com/blog/whats-the-rush-postgres-19-0-at-planetscale)).

## 6. Comparative Matrix: Sharded & High-IOPS PostgreSQL (Late 2026)

| System | Sharding Model | Cross-Shard ACID | Storage Engine | License / Self-Hostable | Maturity (Dec 2026) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **PlanetScale Metal + Neki** | External wire-protocol router + sidecar pooler + JSON topology | **No** atomic cross-shard commits in preview | Unmodified Postgres on local NVMe (or EBS) | **Proprietary / Managed-only** (AWS/GCP/Azure) | Metal GA; **Neki Platform Preview** (not prod) |
| **Citus 15** | In-Postgres extension (coordinator + workers) | 2PC writes (no global distributed snapshot) | Unmodified Postgres (PG 19 support Dec 2026) | **AGPLv3 / Open-source** (Azure managed) | **Mature GA** (only mature FOSS sharded PG) |
| **Supabase Multigres** | External gateway/pooler (Vitess co-creator) | Roadmap (sharding not shipped yet) | Unmodified Postgres | **Apache-2.0 / Open-source** | Single-shard HA private alpha (Oct 2026) |
| **PgDog** | External Rust wire-protocol sharding proxy | 2PC available (unbenchmarked) | Unmodified Postgres | **MIT/Apache-2.0 Open-source** | Early (`0.1.x`), weekly releases |
| **CockroachDB / Spanner** | Raft/Paxos range-sharded NewSQL | **Full Serializable / External Consistency** | Custom KV (Pebble / Colossus) | CRDB **Closed-source (Sep 2026)**; Spanner **GCP Managed** | **Mature GA** (limited PG extensions) |
| **CloudNativePG + LINSTOR (Talos)** | Single-shard HA (or app/Citus sharded) | N/A (single shard) | Unmodified Postgres on local NVMe + DRBD | **Apache-2.0 / GPLv2 (100% FOSS)** | **Mature GA** (homelab & sovereign clusters) |

## 7. Cross-Platform, Wasm & Edge/Cloudflare Implications

- **Cloudflare Workers + Hyperdrive First-Class Path:** PlanetScale and Cloudflare offer native dashboard creation and unified Cloudflare billing (including up to `$50,000` in Startup Program credits across Tiers 1–3 as of Nov 18, 2026) ([Cloudflare Hyperdrive PlanetScale Docs](https://developers.cloudflare.com/hyperdrive/planetscale/), [Startup Program Changelog](https://developers.cloudflare.com/changelog/post/2026-11-18-hyperdrive-planetscale-startup-program/)). Workers connect via `HYPERDRIVE` bindings (pooling + edge query caching included in Workers Paid plan; `100,000` queries/day on Free) and pair with Durable Objects WebSockets for real-time state fanout ([PlanetScale Hyperdrive Guide](https://planetscale.com/blog/cloudflare-hyperdrive-real-time)).
- **Wasm / Browser / Android:** PlanetScale provides no embedded Wasm/SQLite/Android offline engine (unlike Turso/libSQL or PGlite). Mobile/Android clients (`id`) and browser apps must talk through an HTTPS/Workers API or Hyperdrive edge proxy rather than syncing directly with PlanetScale.
- **Agentic / MCP Workflows:** PlanetScale's hosted OAuth MCP server (20 tools, read-only/full DB scoping) plus downloadable agent-skill best-practice packs target AI-assisted schema auditing and query tuning, though production write access should remain strictly gated behind reviewable migrations.

## 8. Concrete Relevance to `developing-today/code`

- **Launchpad (Cloudflare Workers / Edge Apps):** When a Launchpad app outgrows Cloudflare D1's single-threaded SQLite write limits or needs full PostgreSQL extensions (`pgvector`, `PostGIS`, rich SQL), **PlanetScale Postgres (EBS `$5`–`$15/mo` or Metal `$50/mo`) + Cloudflare Hyperdrive** is a strong managed contender with unified billing and low edge-to-DB handshake latency. Watch out for non-CoW branch costs if spinning up many preview environments (Neon's CoW branching remains cheaper for ephemeral PR previews).
- **Fleet & Super (Sovereign / Multi-Shard Infrastructure):** **Do not adopt Neki** for Fleet or Super core state—its closed-source managed-only status, lack of cross-shard ACID commits, and platform preview warning conflict with our FOSS sovereignty and correctness goals. Stick with **CloudNativePG + LINSTOR/DRBD on local NVMe (Talos)** to capture the exact same local-NVMe IOPS advantage as PlanetScale Metal without vendor lock-in, **Citus 15** if horizontal FOSS Postgres sharding is required, or **Google Cloud Spanner** when strict global serializability is non-negotiable.
- **Operational Pattern Worth Adopting Locally (Database Traffic Control):** PlanetScale's **reverse leaky-bucket pre-execution admission control** (rejecting runaway/low-priority queries *before* they consume worker slots, with 1–2s dynamic GUC reloads) is a high-leverage resilience pattern we can replicate in **Fleet** / **Super** Postgres gateways (e.g., via PgDog/proxy-layer query-class budgets or `pgaudit`/hook extensions) rather than relying solely on `statement_timeout`.
- **`id` (Local-First / Android / P2P):** Not applicable as a primary store for `id` (no offline-first/CRDT/Android embedded story); only relevant if an optional cloud relay/directory service needs managed Postgres behind Workers.

## 9. Primary Sources & References

1. PlanetScale Blog — [PlanetScale Metal: There's no replacement for displacement](https://planetscale.com/blog/planetscale-metal-theres-no-replacement-for-displacement) (March 11, 2025)
2. PlanetScale Blog — [Benchmarking Postgres](https://planetscale.com/blog/benchmarking-postgres) (July 1, 2025; updated July 28, 2025)
3. PlanetScale Blog — [The principles of extreme fault tolerance](https://planetscale.com/blog/the-principles-of-extreme-fault-tolerance) (July 3, 2025)
4. InfoQ — [PlanetScale Extends Database Platform to PostgreSQL](https://www.infoq.com/news/2025/10/planetscale-metal-postgres/) (October 11, 2025)
5. PlanetScale Blog — [Faster PlanetScale Postgres connections with Cloudflare Hyperdrive](https://planetscale.com/blog/cloudflare-hyperdrive-real-time) (February 19, 2026)
6. PlanetScale Blog — [Behind the scenes: How Database Traffic Control works](https://planetscale.com/blog/behind-the-scenes-how-traffic-control-works) (March 23, 2026)
7. PlanetScale Blog — [Introducing Neki](https://planetscale.com/blog/introducing-neki) (September 10, 2026)
8. PlanetScale Blog — [118 million queries per second on Neki](https://planetscale.com/blog/118-million-queries-per-second-on-neki) (September 11, 2026)
9. PlanetScale Changelog & Blog — [TIN: Postgres full-text search](https://planetscale.com/changelog/tin-text-search) (September 16, 2026) & [Introducing Lead: TIN-compatible full-text search for CI](https://planetscale.com/blog/introducing-lead) (September 17, 2026)
10. Cloudflare Docs — [Hyperdrive-connected PlanetScale databases Startup Program](https://developers.cloudflare.com/changelog/post/2026-11-18-hyperdrive-planetscale-startup-program/) (November 18, 2026) & [PlanetScale Postgres & MySQL with Hyperdrive](https://developers.cloudflare.com/hyperdrive/planetscale/) (December 8, 2026)
11. PostgresHosts Independent Audit — [PlanetScale Postgres pricing, free tier and limits](https://postgreshosts.com/providers/planetscale/) (December 5, 2026)
12. PlanetScale Blog — [What's the rush? Postgres 19.0 at PlanetScale](https://planetscale.com/blog/whats-the-rush-postgres-19-0-at-planetscale) (December 9, 2026)
13. DBDraft Independent Comparison — [Postgres Sharding 2026: Neki, Multigres, PgDog, Citus](https://dbdraft.dev/blog/postgres-sharding-2026-neki-multigres-pgdog-citus) (December 19, 2026)
