# Durable Objects SQLite + R2 Data Catalog Iceberg Tiering for `Launchpad` & `Fleet`

- **Slug**: `do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r2` (Deep Research Article — Promoted from `r1` Starter Draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Cloudflare Durable Objects SQLite (GA) & R2 Data Catalog / R2 SQL (Apache Iceberg, 2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)

## Executive Summary

Cloudflare's 2026 stateful edge stack pairs **GA SQLite-backed Durable Objects** (single-threaded strongly consistent actors with up to `10 GB` embedded SQLite storage per object, unlimited account storage on Workers Paid, and WebSocket Hibernation) with **R2 Data Catalog** (an embedded **Apache Iceberg REST catalog** inside R2 buckets with automatic compaction and zero egress fees) and **R2 SQL** (`$2.50 / TB` scanned) ([Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/), [Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [R2 Data Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)). Together with **Cloudflare Pipelines**, this yields a clean two-tier data architecture for **`Launchpad`**, **`Fleet`**, **`id`**, and **`ROC Arcade`**: hot per-room / per-workspace OLTP state lives in hibernating SQLite Durable Objects, while cold telemetry, CI metrics, and audit logs flush asynchronously into open Parquet/Iceberg tables in R2 queryable from both **R2 SQL** and local **DuckDB** with zero egress charges.

## Architecture & Economics of the Two-Tier Edge Stack

### 1. Hot OLTP Tier: Hibernating SQLite Durable Objects (`id` & `ROC Arcade` Sync Rooms)

- **Actor Isolation & Storage Limits**: Each Durable Object is a single-threaded actor (`128 MB` memory allocation) with colocated transactional SQLite storage (`sql.exec`), supporting up to `10 GB` per object, `8 MB` max row/BLOB, `32 MiB` max received WebSocket message, and a soft throughput ceiling of `~1,000 req/s` per object ([Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [Durable Objects FAQ](https://developers.cloudflare.com/durable-objects/reference/faq/)).
- **WebSocket Hibernation Cost Math (Verified)**: Incoming WebSocket messages are billed at a **20:1 ratio** (20 incoming messages = 1 billed request; outgoing messages and protocol pings are free) ([FlareCalc DO Breakdown](https://flarecalc.com/calculators/durable-objects)). Cloudflare's official pricing model (Dec 23, 2026) demonstrates why Hibernation is mandatory for long-lived rooms ([Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)):
  - **Always-Awake (No Hibernation)**: 100 Durable Objects kept awake 24/7 = `33,177,600 GB-s/mo` → **`$412.50/mo`** in duration charges (`$419.30/mo` total with requests + `$5` base).
  - **WebSocket Hibernation**: 100 Durable Objects × 100 clients sending 1 msg/min (`10 ms` processing per `webSocketMessage()` handler = `1 s/min` active per object) = `552,960 GB-s/mo` (`152,960 GB-s` above the `400,000 GB-s` included tier) → **`$12.50/mo`** in duration charges (`$20.65/mo` total including `$3.15` requests + `$5` Workers Paid base).
- **SQLite Storage Billing (Active Jan 2026)**: Workers Paid includes `25B` rows read/mo (`+$0.001/M`), `50M` rows written/mo (`+$1.00/M`), and `5 GB-mo` stored (`+$0.20/GB-mo`); Workers Free provides SQLite-backed DOs only (`5M` reads/day, `100K` writes/day, `5 GB` total) ([Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/), [SQLite Storage Billing Changelog](https://developers.cloudflare.com/changelog/post/2025-12-12-durable-objects-sqlite-storage-billing/)).

### 2. Cold Analytical Tier: Pipelines → R2 Data Catalog (Apache Iceberg) → DuckDB / R2 SQL

- **Ingestion via Cloudflare Pipelines**: Workers and Durable Objects emit structured telemetry/audit events into **Cloudflare Pipelines** (free ingress, `$0.04/GB` SQL transforms, `$0.06/GB` Parquet/Iceberg sink, billing enabled Aug 3, 2026) which writes partitioned Parquet files directly into R2 Data Catalog Iceberg tables ([Pipelines Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-pipelines-billing-enabled/)).
- **R2 Data Catalog & Zero-Egress DuckDB Reads**: R2 Data Catalog exposes a standard **Apache Iceberg REST catalog** endpoint directly inside the R2 bucket (`$9.00/M` catalog ops + `$0.005/GB` + `$2.00/M` objects compacted above the monthly free tier of `1M` ops and `10 GB` compacted, plus `$0.015/GB-mo` R2 Standard storage and **`$0` egress**) ([R2 Data Catalog Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-r2-data-catalog-billing-enabled/), [R2 Pricing Breakdown](https://upstash.com/kb/cloudflare-r2-pricing-in-2026-storage-operations-and-real-monthly-bills)). Local developer or homelab **DuckDB** instances attach directly to the Iceberg REST catalog endpoint to run ad-hoc SQL over Parquet row groups with zero egress fees, while serverless dashboards or cron jobs query the same tables via **R2 SQL** at **`$2.50 / TB`** scanned (`10 GB/mo` free, `10 MB` min per query) ([R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)).

## Tiering Comparison & Cost-Profile Matrix

| Workload Pattern                           | Hot Tier (DO SQLite + Hibernation)                           | Cold Tier (R2 Data Catalog Iceberg)                     | Query Engine                       | Why Split Here                                                               |
| :----------------------------------------- | :----------------------------------------------------------- | :------------------------------------------------------ | :--------------------------------- | :--------------------------------------------------------------------------- |
| **`id` / `ROC Arcade` Lobby & Sync Rooms** | Active presence, CRDT deltas, session locks (`< 10 GB`/room) | Closed session transcripts & replay metadata            | `sql.exec` (hot) / DuckDB (cold)   | Sub-millisecond colocated transactions + `$12.50/mo` hibernated idle profile |
| **`Launchpad` CI & Build Telemetry**       | Short-lived per-run state & rate limits                      | Long-term build timings, Wasm size history, test flakes | Local DuckDB / R2 SQL (`$2.50/TB`) | Open Parquet/Iceberg avoids vendor lock-in and egress charges                |
| **`Fleet` Node Heartbeats & Audit Logs**   | Per-cluster leader lease / latest-state cache                | Immutable time-partitioned audit & rollout history      | R2 SQL / DuckDB                    | Prevents single-DO `10 GB` and `1,000 req/s` ceilings                        |

## Failure Modes, Trade-offs & Cross-Platform / Wasm / Android Implications

1. **Hibernation State Loss (`in-memory` vs. `serializeAttachment`)**: When a Durable Object hibernates, all JS/Wasm heap memory is evicted. Any per-connection auth metadata or cursor state MUST be persisted via `ws.serializeAttachment()` or SQLite tables; forgetting this causes silent session resets on wake.
2. **Outbound `fetch()` `100 MiB` Cap & Flushing**: Durable Objects cap outbound `fetch()` bodies at `100 MiB` (`413 Payload Too Large`), so flushing large binary snapshots from DO SQLite to R2 requires chunked multipart uploads or streaming small batches through Pipelines ([Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/)).
3. **Small-File Compaction Costs**: Flushing tiny 10 KB Parquet files every second inflates R2 Data Catalog compaction charges (`$2.00/M` objects compacted + `$9.00/M` catalog ops). Buffer events in Pipelines or DO SQLite alarms (e.g., 5-minute or 16 MB flush windows) before committing Iceberg snapshots.
4. **Single-Threaded Hotspots**: A global "all-rooms" Durable Object will saturate at `~1,000 req/s`. Always shard DO IDs by `workspace_id`, `room_id`, or `cluster_id`.
5. **Cross-Platform, Wasm & Android Implications**: Durable Objects run on `workerd` (V8 isolates supporting JS and Rust-compiled `wasm32-unknown-unknown` via `workers-rs`), while browser, desktop, and Android (`id`/`ROC Arcade`) clients speak standard WebSockets to hibernating DOs—no proprietary client SDK required. Local DuckDB CLI/Rust (`duckdb-rs`) reads R2 Iceberg tables identically on macOS, Linux, and homelab NixOS nodes.

## Concrete Relevance to `Launchpad`, `Fleet`, `id`, `Super`, and `ROC Arcade`

- **`id` & `ROC Arcade` (`#28437`)**: Use hibernating SQLite Durable Objects as lightweight signaling/relay/presence rooms for multiplayer lobbies and CRDT sync checkpoints, keeping idle room costs near the `$12.50/mo` duration profile while archiving completed match replays to R2.
- **`Launchpad` & `Fleet`**: Route CI build telemetry, Gungraun benchmark `v7` JSON results, and deployment audit events through Cloudflare Pipelines into R2 Data Catalog Iceberg tables so engineers can analyze trends locally in DuckDB at `$0` egress or trigger scheduled alerts via R2 SQL.
- **`Super`**: Keep per-workspace coordination state in DO SQLite (strong consistency) while treating R2 Iceberg as the immutable analytical ledger.

## Epistemic Separation

### Verified Facts

- SQLite-backed Durable Objects (GA) support `10 GB` per object, unlimited account storage on Workers Paid, `8 MB` max row/BLOB, `32 MiB` max received WebSocket message, `~1,000 req/s` soft ceiling, and `100 MiB` outbound `fetch()` cap ([Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [Durable Objects FAQ](https://developers.cloudflare.com/durable-objects/reference/faq/)).
- Cloudflare's pricing docs (Dec 23, 2026) publish Workers Paid DO rates (`1M` req + `$0.15/M`, `400K GB-s` + `$12.50/M GB-s`, `25B` rows read + `$0.001/M`, `50M` rows written + `$1.00/M`, `5 GB-mo` + `$0.20/GB-mo`) and the 100-DO WebSocket Hibernation worked example (`$412.50/mo` awake vs. `$12.50/mo` hibernated duration) ([Durable Objects Pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)).
- R2 Data Catalog billing (Aug 3, 2026: `$9.00/M` ops, `$0.005/GB` + `$2.00/M` objects compacted), R2 SQL (`$2.50/TB` scanned), Pipelines (`$0.04/GB` transforms, `$0.06/GB` Parquet/Iceberg sink), and R2 Standard (`$0.015/GB-mo`, `$0` egress) are documented in official Cloudflare changelogs ([R2 Data Catalog Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-r2-data-catalog-billing-enabled/), [R2 SQL Pricing](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/), [Pipelines Billing](https://developers.cloudflare.com/changelog/post/2026-08-03-pipelines-billing-enabled/)).

### Vendor Claims

- Cloudflare positions R2 Data Catalog as a drop-in Apache Iceberg REST catalog interoperable with DuckDB, Spark, Snowflake, and R2 SQL without manual compaction tuning ([R2 Data Catalog Dashboard](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)).

### Speculation & Open Questions

- Real-world `id` / `ROC Arcade` lobby message burst rates (e.g., 20 Hz presence vs. 1 msg/min signaling) will determine exact request vs. duration cost curves; a 48-hour staging soak test should verify actual billed GB-s under real reconnect churn.
- Verifying DuckDB's Iceberg REST catalog auth token refresh and predicate pushdown behavior against R2 Data Catalog under `100+` Parquet partitions remains a hands-on prototype check.

## Primary Citations

- [Cloudflare Docs — Durable Objects Pricing (Dec 23, 2026)](https://developers.cloudflare.com/durable-objects/platform/pricing/)
- [Cloudflare Docs — Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/)
- [Cloudflare Docs — Durable Objects FAQs](https://developers.cloudflare.com/durable-objects/reference/faq/)
- [Cloudflare Changelog — Durable Objects SQLite Storage Billing (Dec 12, 2025)](https://developers.cloudflare.com/changelog/post/2025-12-12-durable-objects-sqlite-storage-billing/)
- [Cloudflare Changelog — R2 Data Catalog Dashboard (May 28, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-28-r2-data-catalog-dashboard/)
- [Cloudflare Changelog — R2 Data Catalog Billing Enabled (Aug 3, 2026)](https://developers.cloudflare.com/changelog/post/2026-08-03-r2-data-catalog-billing-enabled/)
- [Cloudflare Changelog — R2 SQL Pricing Announced (May 11, 2026)](https://developers.cloudflare.com/changelog/post/2026-05-11-r2-sql-pricing-announced/)
- [Cloudflare Changelog — Pipelines Billing Enabled (Aug 3, 2026)](https://developers.cloudflare.com/changelog/post/2026-08-03-pipelines-billing-enabled/)
