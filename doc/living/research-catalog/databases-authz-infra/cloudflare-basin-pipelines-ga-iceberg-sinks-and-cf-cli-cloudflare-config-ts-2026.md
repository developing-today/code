# Cloudflare Basin Pipelines GA (SQL Transforms & Exactly-Once Iceberg/R2 Sinks) and `cf` CLI 1.0 `cloudflare.config.ts` (Late 2026)

- **Catalog Lane:** Databases, AuthZ & Infra (`lane4-b070`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Production architecture, pricing math, and operational boundaries of **Cloudflare Basin Pipelines GA** (Streams → SQL Pipelines → Exactly-Once Iceberg/R2 Sinks) paired with **Cloudflare CLI (`cf`) 1.0** and typed programmatic **`cloudflare.config.ts`** for `developing-today/code` (`id`, `fleet`, `super`, `atlas`, `launchpad`, and `cf-worker` deployments).

## Executive Summary

Two major late-2026 Cloudflare platform shifts directly affect `developing-today/code`'s edge telemetry, analytics lakehouse, and Worker deployment workflows:

1. **Cloudflare Basin Pipelines reached General Availability on October 1, 2026** (rebranded from Cloudflare Pipelines as part of the broader **Cloudflare Basin** analytics platform alongside Basin Catalog and Basin SQL). It provides durable **Streams** (unlimited free ingress), ingestion-time **stateless SQL transforms**, and **exactly-once delivery Sinks** writing Apache Iceberg tables to **Basin Catalog** (with per-table compaction and automatic old-snapshot deletion) or raw JSON/Parquet files to **R2** ([Basin Pipelines Docs](https://developers.cloudflare.com/basin-pipelines/), [Sinks Docs](https://developers.cloudflare.com/basin-pipelines/sinks/), [BigGo Launch Report](https://finance.biggo.com/news/94b6c23d-a584-464c-88e6-fce83d167769)).
2. **Pay-as-you-go pricing has a clear "Sinks (egress)" caveat despite R2 zero-egress reads.** While direct reads from R2 by DuckDB, PyIceberg, Apache Spark, Trino, Snowflake, or StarRocks carry **$0 egress**, Basin Pipelines bills on Workers Paid for **SQL transforms** (\$0.04/GB after 50 GB/mo included) and **Sinks (egress)** (\$0.03/GB for R2 JSON; \$0.06/GB for R2 Parquet/Iceberg after 50 GB/mo included, measured on uncompressed delivered volume) plus standard R2 storage/ops and Basin Catalog charges ([Basin Pipelines Pricing](https://developers.cloudflare.com/basin-pipelines/platform/pricing/)).
3. **Cloudflare CLI (`cf`) 1.0 introduces `cloudflare.config.ts` as the typed successor to static `wrangler.toml`/`wrangler.jsonc`.** Using `defineConfig`, `bindings`, and `triggers` from `"cf/config"` plus the `with { type: "cf-worker" }` ES import attribute, TypeScript automatically infers Worker bindings (`env.DB` → `D1Database`, literal env unions) and validates cross-Worker RPC/Workflow export names at compile time ([Programmatic Configuration Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/), [cloudflare/cf](https://github.com/cloudflare/cf), [Workers Configuration Docs](https://developers.cloudflare.com/workers/configuration/)).

## Architecture Comparison: Basin Pipelines vs. Classic Worker-to-R2 Batching

| Dimension | Cloudflare Basin Pipelines (GA, Oct 2026) | Custom Worker + Queue + R2 Batching | Notes & Trade-Offs |
| :--- | :--- | :--- | :--- |
| **Ingestion Front Door** | Durable **Streams** (HTTP endpoint, Worker binding, or Logpush); fan out 1 stream to multiple pipelines | Cloudflare Queues or Durable Objects buffering | Stream ingress is **$0 unlimited**; decouples producers from sink latency ([Basin Pipelines](https://developers.cloudflare.com/basin-pipelines/)) |
| **In-Flight Processing** | Ingestion-time **stateless SQL** (`SELECT`, filter, reshape, unnest, cast, JSON/regex/array/struct/hash functions) | Custom TypeScript/Rust Worker code | Basin SQL transforms shift validation/filtering left; stateful joins/windows may be priced separately later ([Pipelines SQL](https://developers.cloudflare.com/basin-pipelines/pipelines/), [Pricing](https://developers.cloudflare.com/basin-pipelines/platform/pricing/)) |
| **Delivery Guarantee** | **Exactly-once delivery** to Basin Catalog (Iceberg) or R2 (Parquet/JSON) | At-least-once unless custom idempotency/dedup implemented | Eliminates duplicate telemetry rows in analytics tables ([Sinks Docs](https://developers.cloudflare.com/basin-pipelines/sinks/)) |
| **File Layout & Compaction** | Hive-style time partitioning (`year=%Y/month=%m/day=%d`), UUID filenames, configurable `--roll-interval` (default 300s, min 10s), `--roll-size`, `--target-row-group-size`, Parquet `zstd`/`snappy`/`gzip`/`lz4`; Basin Catalog adds per-table compaction + snapshot expiry | Manual file naming, rolling, and external compaction jobs | Lower roll intervals cut latency but create smaller files; tune `--roll-interval` + `--roll-size` for query efficiency ([R2 Sink Docs](https://developers.cloudflare.com/basin-pipelines/sinks/available-sinks/r2/)) |
| **Pricing Model (Workers Paid)** | Streams: free; SQL: 50 GB incl. then \$0.04/GB; Sinks: 50 GB incl. then \$0.03/GB (JSON) or \$0.06/GB (Parquet/Iceberg) + R2/Catalog | Worker CPU + Queue ops + R2 PUT/storage | Official example: 500 GB ingest → 300 GB filtered Iceberg = **\$33.00/mo** pipeline fee ([Pricing](https://developers.cloudflare.com/basin-pipelines/platform/pricing/)) |

## Deep Dive: Basin Pipelines Operational Details

### 1. Streams, Pipelines, and Sinks

- **Streams:** Act as durable, distributed log buffers accepting HTTP requests, Worker binding calls, or Cloudflare Logpush feeds. A single stream can feed multiple independent pipelines (for example, fanning one raw event stream into separate Iceberg tables per domain) ([Basin Pipelines Docs](https://developers.cloudflare.com/basin-pipelines/)).
- **SQL Transforms:** Any query counts as a transform under current billing. Shifting filtering left before the sink reduces downstream Sink volume—because Sink billing is computed on **uncompressed bytes delivered**, filtering noisy events in SQL directly lowers the \$0.06/GB Parquet/Iceberg sink bill ([Basin Pipelines Pricing](https://developers.cloudflare.com/basin-pipelines/platform/pricing/)).
- **R2 Sink Controls:** Raw R2 sinks (`npx wrangler basin pipelines sinks create my-sink --type r2 --bucket my-bucket`) support newline-delimited JSON (uncompressed or `gzip`) and Parquet (`zstd` default, `snappy`, `gzip`, `lz4`, or `uncompressed`), Hive-style `strftime` partitioning (`--partitioning "year=%Y/month=%m/day=%d/hour=%H"`), `--roll-interval` (default `300` seconds, minimum `10` seconds), `--roll-size` (MB), and `--target-row-group-size` (MB) ([R2 Sink Docs](https://developers.cloudflare.com/basin-pipelines/sinks/available-sinks/r2/)).
- **Open Lakehouse Interop:** Iceberg tables in Basin Catalog (backed by R2) can be queried directly by DuckDB, PyIceberg, Spark, Trino, Snowflake, and StarRocks with zero R2 egress charges, avoiding warehouse lock-in ([BigGo Launch Report](https://finance.biggo.com/news/94b6c23d-a584-464c-88e6-fce83d167769)).

### 2. `cf` CLI 1.0 & `cloudflare.config.ts` Architecture

[cloudflare/cf](https://github.com/cloudflare/cf) ("The agentic CLI for the entire Cloudflare API") introduces **`cloudflare.config.ts`** as a unified, typed TypeScript configuration format spanning Workers, Container applications, and account settings ([Programmatic Configuration Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/)):

- **Compile-Time Binding & RPC Type Inference:** Importing the Worker entrypoint via `import * as entrypoint from "./src/index.ts" with { type: "cf-worker" }` lets `cf` infer binding types directly from `defineConfig` (`env.DB` resolves as `D1Database`, literal env values narrow automatically) and validates cross-Worker RPC/Workflow export names at compile time ([Programmatic Configuration Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/), [Cloudflare CLI 1.0 Guide](https://dev.to/mango7777/cloudflare-cli-10-replaces-wrangler-configs-with-cloudflareconfigts-1g92)).
- **Dynamic / Context-Aware Config:** The default export can be a plain config object, a Promise, or a function receiving `(isPreview, mode)`—eliminating fragile `wrangler.toml` `[env.*]` duplication.
- **Migration Path:** Run `cf migrate` to convert existing Wrangler configs while preserving Worker names, bindings, resource IDs, routes, and triggers; validate with `cf build` and `cf deploy --dry-run` before retiring Wrangler CI scripts ([Cloudflare CLI 1.0 Guide](https://dev.to/mango7777/cloudflare-cli-10-replaces-wrangler-configs-with-cloudflareconfigts-1g92)).
- **Workers Builds Boundary (Important Gotcha):** As documented on December 9, 2026, **neither Wrangler config nor `cloudflare.config.ts` stores Workers Builds Git/CI settings**. Build-time variables/secrets live in the Cloudflare dashboard or Workers Builds API (inspectable via `worker_tag=$(cf workers get my-worker | jq -er '.id') && cf builds workers get "$worker_tag"`), whereas deployed runtime variables live under `worker.env` in `cloudflare.config.ts` (vs. `vars` in Wrangler). If both build and runtime need a value, it must be configured in both places ([Workers Builds Configuration Docs](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/)).

## Concrete Relevance to `developing-today/code`

1. **`atlas` & `fleet` Telemetry / Event Lakehouse:** Basin Pipelines GA provides a zero-ops, exactly-once ingestion path from Cloudflare Workers and Logpush into R2 Apache Iceberg tables queryable locally via DuckDB/PyIceberg without paying egress fees—ideal for `atlas` observability and `launchpad` analytics as long as SQL filtering trims verbose events before the \$0.06/GB Iceberg sink.
2. **`cf-worker` & `mcpx` Deployment Hygiene:** Existing Workers in `developing-today/code` (including `mcpx` and Nix-cache/edge workers) can adopt `cf migrate` → `cloudflare.config.ts` incrementally, gaining compile-time binding and cross-Worker RPC type safety while validating deployments with `cf deploy --dry-run` in CI.
3. **CI/CD Secret Split Audit:** Because `cloudflare.config.ts` does not capture Workers Builds Git/CI settings, any repo-level Infra-as-Code (`OpenTofu` / `Crossplane`) or CI documentation must track Workers Builds variables separately from `worker.env`.

## Related Research Catalog Entries

- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Workers VPC, Hyperdrive & D1 Sessions Consistency (2026)](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Cloudflare Workers VPC, Hyperdrive vs. D1 Sessions for Launchpad (Starter)](./cloudflare-workers-vpc-hyperdrive-vs-d1-sessions-for-launchpad-starter.md)
- [Crossplane v2.5 vs. OpenTofu & Flux for Fleet, Talos & Cloudflare Infra (2026)](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md)
- [SeaweedFS 4.59 vs. Garage 2.6, Ceph RGW & Cloudflare R2 for Nix Cache & Atlas Storage (2026)](./seaweedfs-459-vs-garage-26-ceph-rgw-and-cloudflare-r2-for-nix-cache-and-atlas-storage-2026.md)
