# Cloudflare Durable Objects SQLite (GA) & R2 Data Catalog / R2 SQL (Apache Iceberg, 2026)

- **Slug**: `cloudflare-durable-objects-sqlite-and-r2-iceberg-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [rqlite v9 to v10.10.2 (2025-2026): Raft-Replicated SQLite, CDC & Non-Blocking Snapshots](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
  - [Starter: Durable Objects SQLite + R2 Data Catalog Iceberg Tiering for Launchpad & Fleet](./do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter.md)

## Executive Summary

Cloudflare's 2026 data platform now pairs **GA SQLite-backed Durable Objects** (transactional, strongly consistent, colocated compute + storage up to 10 GB *per object*, unlimited account storage on Workers Paid) with **R2 Data Catalog** (a managed **Apache Iceberg REST catalog** embedded directly in R2 buckets) and **R2 SQL** (a serverless distributed Iceberg query engine priced at **\$2.50 / TB** scanned) ([Durable Objects Overview](https://developers.cloudflare.com/durable-objects/), [Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [R2 Data Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).

Together with **Cloudflare Pipelines** (streaming SQL transforms + Iceberg sinks), this forms a clean two-tier architecture: **per-tenant / per-room OLTP state in SQLite Durable Objects** feeding **long-term analytical Parquet/Iceberg tables in R2** readable by DuckDB, Spark, or R2 SQL with zero egress fees.

## Verified Limits, Capabilities & Pricing (2026)

| Component | Key Technical Limits & Capabilities | Published Pricing & Free Tier (2026) |
| --- | --- | --- |
| **SQLite-Backed Durable Objects (GA)** | Unlimited objects/namespace; **unlimited account storage (Paid)** / 5 GB (Free); **10 GB per object**; 8 MB max row/BLOB; 30 s default (5 min max) CPU/request; soft ~1,000 req/s per single-threaded object; ~12 KB empty DB; 32 MiB max received WebSocket message ([DO Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [DO FAQ](https://developers.cloudflare.com/durable-objects/reference/faq/)). | Paid: 25B rows read/mo (+\$0.001/M), 50M rows written/mo (+\$1.00/M), 5 GB-mo (+\$0.20/GB-mo); Compute: 1M req (+\$0.15/M), 400k GB-s (+\$12.50/M GB-s) ([DO Pricing, Dec 11, 2026](https://developers.cloudflare.com/durable-objects/platform/pricing/)). |
| **R2 Data Catalog (Apache Iceberg REST)** | Standard Iceberg REST catalog built into R2 buckets; automatic compaction, snapshot expiration, 5 dashboard metrics; compatible with **DuckDB, Spark, Snowflake, R2 SQL** ([R2 Data Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)). | Billing enabled **Aug 3, 2026**: \$9.00/M catalog ops, \$0.005/GB + \$2.00/M objects compacted (Free tier: 1M ops, 10 GB + 1M objects compacted/mo) + R2 storage (\$0.015/GB-mo) ([R2 Data Catalog Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-r2-data-catalog-billing-enabled/)). |
| **R2 SQL (Serverless Iceberg Query)** | Distributed SQL over Iceberg tables in R2 Data Catalog; billed on compressed Parquet bytes scanned (10 MB min/query). | **\$2.50 / TB** (\$0.0025/GB) scanned; 10 GB/mo included ([R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)). |
| **Cloudflare Pipelines** | Event stream ingress -> stateless SQL transforms -> JSON/Parquet/Iceberg R2 sinks. | Billing enabled **Aug 3, 2026**: free ingress, \$0.04/GB SQL transforms, \$0.03/GB JSON or \$0.06/GB Parquet/Iceberg sink ([Pipelines Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-pipelines-billing-enabled/)). |

## Design Trade-Offs & Failure Modes (Verified)

1. **WebSocket Hibernation vs. Always-Awake Compute Cost**: Cloudflare's own pricing math illustrates why WebSocket Hibernation is critical: 100 Durable Objects kept awake 24/7 cost **\$412.50/mo** in duration charges, whereas hibernating between 10 ms message bursts drops duration billing to **\$12.50/mo** ([DO Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)).
2. **100 MiB External `fetch()` Body Cap**: Durable Objects cap outbound HTTP request bodies at 100 MiB (`413 Payload Too Large`), requiring multipart/resumable uploads for large snapshots.
3. **Single-Threaded Object Hotspots**: Because each Durable Object is single-threaded (~1,000 req/s soft ceiling), global counters or fan-out rooms must be sharded by workspace, session, or tenant ID.

## Relevance to `developing-today/code` (Launchpad, `id`, Fleet, Cloudflare)

- **Room / Workspace Coordination (`id` & ROC Arcade)**: SQLite-backed Durable Objects with WebSocket Hibernation are ideal for ephemeral multiplayer lobbies, Automerge/Loro sync rooms, or per-workspace presence (strong consistency + 10 GB local SQLite + ~\$12.50/mo scale economics).
- **Zero-Egress Analytics Lakehouse (Launchpad / Fleet)**: Shipping telemetry, build/CI metrics, or audit logs via Pipelines into **R2 Data Catalog (Iceberg)** lets both **DuckDB** (locally on dev/homelab machines) and **R2 SQL** (\$2.50/TB) query the exact same open Parquet/Iceberg tables with zero cloud lock-in.

## Primary Citations

1. [Overview & What Are Durable Objects (Cloudflare Docs, July & Dec 20, 2026)](https://developers.cloudflare.com/durable-objects/) — GA SQLite storage (`sql.exec`), colocated transactional storage.
2. [Limits & FAQs · Cloudflare Durable Objects Docs](https://developers.cloudflare.com/durable-objects/platform/limits/) & [FAQs](https://developers.cloudflare.com/durable-objects/reference/faq/) — 10 GB/object, unlimited account storage (Paid), 8 MB row/BLOB, ~1,000 req/s soft limit, 100 MiB outbound `fetch()` cap.
3. [Pricing · Cloudflare Durable Objects Docs (Dec 11, 2026)](https://developers.cloudflare.com/durable-objects/platform/pricing/) — SQLite storage billing, WebSocket hibernation duration math (\$412.50 vs. \$12.50).
4. [R2 Data Catalog Dashboard (May 28, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/), [R2 Data Catalog Billing (Aug 3, 2026)](https://developers.cloudflare.com/changelog/post/2026-08-03-r2-data-catalog-billing-enabled/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/), & [Pipelines Billing (Aug 3, 2026)](https://developers.cloudflare.com/changelog/post/2026-08-03-pipelines-billing-enabled/).
