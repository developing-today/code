# Evaluation of Cloudflare Primitives for Super (`S4.18`) and Pre-Launch Cost Shape (`S4.17`)

- **Date (UTC):** `2026-12-19T01:35:00Z`
- **Status:** Evaluation complete (`S4.18`); live account provisioning tracked under [#27686](https://github.com/developing-today/code/issues/27686) and R2 custom domain/CDN under [#27667](https://github.com/developing-today/code/issues/27667)
- **Scope:** Evaluate **Containers**, **Hyperdrive**, **Analytics Engine**, **Logpush**, and **Workflows** against **Durable Objects**, **D1**, **R2**, and **Queues** for Super's named niches, document the `S4.17` pre-launch cost formulas comparing batched vs unbatched traffic, record 10× scaling / `<10 ms` / `<1 ms` latency notes, and log stale prose found in sibling docs.

> **Pricing & verification honesty note:** Every unit rate below is quoted strictly from prior official-doc captures checked into this repository (primarily 2026-10-20). Account-specific contract pricing, live dashboards, and items explicitly marked **UNVERIFIED** must be re-checked against Cloudflare before enabling billable production bindings.

## 1. Current Active Footprint (`origin/main`)

| Surface | Config | Active bindings | Explicitly absent today |
| --- | --- | --- | --- |
| `id-launchpad` (live) | [`pkgs/id-explorer/wrangler.launchpad.jsonc`](../../pkgs/id-explorer/wrangler.launchpad.jsonc) | D1 `GRAPH`, R2 `GRAPH_BLOBS` + `PACKAGES` (`id-launchpad-releases`), DOs `STORE` (`PublicLaunchpad`) + `SUPER_WORLD` (`SuperWorld`), static assets `STARTER` | `kv_namespaces`, `queues`, `routes` / custom domain, `containers`, `hyperdrive`, `analytics_engine`, `logpush`, `workflows` (commented `S4.12`/`S4.13` templates added, inactive until `#27686`) |
| `id-hosted-worker` (local-only scaffold) | [`pkgs/id/hosted-worker/wrangler.toml`](../../pkgs/id/hosted-worker/wrangler.toml) | DOs `USERS` (`UserDO`), `TENANT_OPS` (`TenantOpsDO`), `PUBLIC_PLANE` (`PublicPlaneDO`), WFP `TENANT_WORKERS`, D1 `TENANCY_DB` (placeholder ID), 6 jurisdictional R2 buckets (`BLOBS_{US,EU,FEDRAMP}`, `WORLD_BLOBS_{US,EU,FEDRAMP}`), cron `"23 */6 * * *"` | `kv_namespaces`, `queues`, `routes` / custom domain, `containers`, `hyperdrive`, `analytics_engine`, `logpush`, `workflows` |

No `r2.dev` URLs exist in either Wrangler config or Worker source; `id-launchpad` now ships `src/queues.mjs` (inactive until `SUPER_JOBS` is bound) and `/try/r2/{manifest,signed/*,public/run/*}` (`src/public.ts`). Deletable/evictable digest-pinned public runs (`/try/r2/public/run/<id>?digest=<64hex>`) send `public, max-age=300, must-revalidate` (matching `public-plane-do.ts` revocable publication semantics), reserving 1-year `immutable` strictly for permanent content-addressed blobs. Top-level `export default.queue()` has no DO-instance precompiled WASM modules (`liveModule`/`realmModule`/`gardenModule`), so WASM `replay_audit` jobs fall back honestly to `verified: false` / `unverified_wasm_worker_limit` unless `deps.verifyContext` supplies modules (JS reducers verify directly; verdicts live in `queue_receipts.result_json` in v1); stateless `gc` `target: "all"` reports `skipped: ["saves", "runs", "packages"]` (`gc_sweeper_requires_do_state`).

## 2. Primitive-by-Primitive Evaluation (`S4.18`)

### 2.1 Containers

- **Verified repo sources:** [`research-containers-do-costs.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-containers-do-costs.md), [`research-workers-paid.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-workers-paid.md), [`2026-11-01_design_id2046.md`](../2026-11-01_design_id2046.md), [`2026-12-18T12-50-07Z_design_m2a_run_logger_replay.md`](../2026-12-18T12-50-07Z_design_m2a_run_logger_replay/2026-12-18T12-50-07Z_design_m2a_run_logger_replay.md).
- **Verified billing & limits:** No Free tier. Workers Paid includes 25 GiB-h memory, 375 vCPU-min, and 200 GB-h disk (~100 `lite` instance-hours/mo; `lite` = 1/16 vCPU, 256 MiB RAM, 2 GB disk). Overages: `$0.0000025/GiB-s`, `$0.000020/vCPU-s`, `$0.00000007/GB-s`. Billed in **10 ms** increments while running; memory and disk accrue even while idle (CPU active-only); `sleepAfter` defaults to `"10m"`. **Metered egress** applies (unlike Workers/R2): 1 TB NA/EU then `$0.025/GB`, 500 GB Oceania/Korea/Taiwan then `$0.05/GB`, elsewhere 500 GB then `$0.04/GB`. Always-on `lite` overage is `~$1.71/mo` idle to `~$4.50/mo` pegged (+ Worker/DO charges). **No GPU instances** were documented in `research-containers-do-costs.md`.
- **Fit for Super's niches:**
  - *Per-user always-on rooms/tenants:* **Rejected** (`id2046.md`): violates zero-idle-cost goal.
  - *Heavy non-precompiled WASM replay verification (>128 MiB isolate ceiling) or native headless cabinet verification:* **Adopt optionally (on-demand only)** with aggressive `sleepAfter` and precompiled-module fast path in DO first.
  - *GPU / heavy 3D datacenter cabinets:* **Not satisfied by Containers** (no GPU SKU documented); requires external GPU cluster workers committing signed events over the server client profile (`S3.19`).
- **10× scaling & latency (`<10 ms` / `<1 ms`):** Cold start + container provisioning sit inside the 10 ms billable window and exceed `100 ms` (well above `10 ms`); never place Containers on the interactive room tick path. Scale horizontally by queueing verification/build jobs via Queues (`SUPER_JOBS`) rather than pinning one container per room.

### 2.2 Hyperdrive

- **Verified repo sources:** [`research-workers-paid.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-workers-paid.md), [`2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning.md`](../2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning/2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning.md).
- **Verified billing & limits:** Unlimited queries on Workers Paid (100k/day Free), `$0` additional query overage. Limits: 25 configs/account (Paid; 10 Free), ~100 origin connections/config (Paid; ~20 Free), 60 s max query duration, 50 MB cached response, 15 s connect timeout, 10 min idle timeout. **NO jurisdiction / data-location control** was documented when checked 2026-10-29.
- **Fit for Super's niches:** **Do not adopt** for core Super or tenant-restricted data. Super stores live state in DO SQLite, public indexes in D1, and blobs in R2. Hyperdrive only adds value if a future external Postgres/MySQL read-mostly analytics or catalog replica is introduced *without* jurisdiction residency constraints.
- **10× scaling & latency:** Origin DB RTT still dominates (typically `>10 ms` cross-region, never `<1 ms`); caching helps only repeatable read queries (`<=50 MB`). Hard cap of 25 configs/account blocks one-config-per-tenant sharding.

### 2.3 Analytics Engine

- **Verified repo sources:** [`research-workers-paid.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-workers-paid.md) (§1.16).
- **Verified billing & limits:** **UNVERIFIED.** The 2026-10-20 pricing pass found no included quota or overage line for Analytics Engine on the Workers Paid pricing page. No binding exists in this repo.
- **Fit for Super's niches:** **Defer until pricing & retention are verified live.** Potentially suitable for sampled latency histograms, room occupancy telemetry, and cabinet popularity rollups (`curation.mjs` input) — *never* as authoritative score, run, or event storage.
- **10× scaling & latency:** Fire-and-forget edge ingest avoids blocking the hot tick (`<1 ms` local enqueue overhead only if truly async), but query latency is analytical (seconds, not `<10 ms`).

### 2.4 Logpush (and Unified Observability)

- **Verified repo sources:** [`research-paid-only.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-paid-only.md) (§A.14, §B.6), [`2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning.md`](../2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning/2026-10-29T11-43-02Z_investigation_do_jurisdiction_pinning.md).
- **Verified billing & limits:** Self-serve GA on all plans since Oct 2026 (no longer Enterprise-only). Captured Oct 2026 prices: internal exports (R2/Pipelines) **25 GB/mo included + `$0.03/GB`**; external destinations **25 GB/mo + `$0.10/GB`**; Transformers **1 GB/mo + `$0.04/GB`**; Workers Logpush **10M req/mo + `$0.05/M`**; Log Explorer `$1/GB` after 10 GB free; Unified Observability (effective **2026-12-01** per Oct 2026 announcement) 50 GB ingest + 10 GB-mo storage then `$0.25/GB` + `$0.10/GB-mo`. **Jurisdiction caveat:** R2 Logpush cannot cross jurisdiction boundaries freely — verify per-jurisdiction target buckets before enabling on EU/FedRAMP (`do_jurisdiction_pinning.md`).
- **Fit for Super's niches:** **Adopt selectively for audit/latency telemetry to R2** once deployed (`#27686`), using Transformers to sample/redact before export and avoiding unsampled Log Explorer ingestion. Confirm Unified Observability terms effective 2026-12-01 before budgeting.
- **10× scaling & latency:** Out-of-band asynchronous export (`0 ms` on request critical path); analytical queries over R2 logs are batch-latency, never `<10 ms`.

### 2.5 Workflows

- **Verified repo sources:** [`research-workers-paid.md`](../2026-11-24T02-42-57Z_research_cloudflare/research-workers-paid.md) (§1.9).
- **Verified billing & limits:** Step + storage billing started **2026-08-10**: **500k steps/mo included** (Free: 3k/day), **`+$0.80 / 100k steps`**; **1 GB-mo storage included** (30d Paid / 3d Free retention), **`+$0.20 / GB-mo`**; requests/CPU share the Workers Paid pool (10M req, 30M CPU-ms). Hard concurrent-instance and steps-per-instance limits were marked **UNVERIFIED** in the 2026-10-20 pass.
- **Fit for Super's niches:** **Defer for Super Launchpad; good candidate for multi-step `TenantOpsDO` migrations/exports/rehomes** (`id-hosted-worker`) where durable retries across minutes/hours and checkpointed steps outperform ad-hoc DO alarms. For single-shot idempotent async work (`index_projection`, `leaderboard_materialization`, `replay_audit`, `notification`, `gc`), **Queues (`src/queues.mjs`)** is cheaper and simpler.
- **10× scaling & latency:** Multi-second step orchestration (`>>100 ms`), never on the interactive player path. Verify concurrency limits before moving tenant-wide batch migrations onto Workflows.

## 3. Comparison Matrix vs Core Primitives (DO, D1, R2, Queues)

| Primitive | Pricing basis (Paid) | Latency tier | Idle cost | Jurisdiction pin | Decision for Super |
| --- | --- | --- | --- | --- | --- |
| **Durable Objects (SQLite)** | 1M req + 400k GB-s + 25B/50M rows (`$0.15/M` req, `$12.50/M` GB-s, `$1.00/M` row writes, `$0.20/GB-mo`) | ~`1–10 ms` same-metro; `<1 ms` in-isolate SQLite (`0.090 ms` p99 at 10M local compact) | ~`$0` compute if hibernated; storage only | Yes (`ns.jurisdiction(j)`) | **Keep (primary authority)** for rooms, saves, runs, per-tenant state |
| **D1** | 25B read / 50M write (`$0.001/M` read, `$1.00/M` write, `$0.75/GB-mo`) | `~10–50+ ms` (single primary region) | ~`$0` | Separate per-tenant DBs (`tenancy/`) | **Keep** for control plane, `runs_public`, catalog projections, leaderboard snapshots |
| **R2** | 10 GB-mo, 1M A / 10M B (`$0.015/GB-mo`, `$4.50/M` A, `$0.36/M` B, **`$0` egress**) | Edge CDN hit `<10–30 ms`; origin GET `~50–150+ ms` | Storage only | Yes (bucket jurisdiction) | **Keep** behind custom domain + signed URLs + immutable digest manifests (never `r2.dev`) |
| **Queues** | 1M ops/mo (`$0.40/M` ops; 1 msg = 3 ops/64 KB), **`$0` egress**; 128 KB msg, 100 msgs / 256 KB batch, 5,000 msg/s | Async (seconds; 15 min wall / 5 min CPU consumer) | `$0` | Region-bound consumer config check needed | **Adopt (`S4.13`, `src/queues.mjs`)** for projections, leaderboards, replay audit, notifications, GC |
| **Containers** | 25 GiB-h, 375 vCPU-m, 200 GB-h (`lite`), **metered egress** | Cold start `>>100 ms` | Bills mem/disk until `sleepAfter` | UNVERIFIED | **Optional fallback** for heavy non-precompiled WASM audits; no GPUs |
| **Hyperdrive** | Unlimited queries (`$0` overage), 25 configs | Origin DB RTT (`>10 ms`) | `$0` | **No** | **Do not adopt** unless external non-jurisdictional SQL added |
| **Analytics Engine** | **UNVERIFIED** | Async ingest / sec queries | UNVERIFIED | UNVERIFIED | **Defer** until pricing checked live |
| **Logpush** | 25 GB/mo internal + `$0.03/GB` (Unified Obs. 2026-12-01) | Async export | `$0` | R2 bucket caveat | **Adopt selectively** post-deploy with Transformers filtering |
| **Workflows** | 500k steps + `$0.80/100k`; 1 GB-mo + `$0.20/GB-mo` | Multi-second orchestration | Storage only (30d retention) | UNVERIFIED | **Defer** for Launchpad; evaluate for multi-step tenant migrations |

## 4. `S4.17` Pre-Launch Cost Model — 10–20 Hz Batched vs 60 msg/s Unbatched

Rates from [`2026-10-28T23-34-14Z_investigation_cloudflare_workers_fit.md`](../2026-10-28T23-34-14Z_investigation_cloudflare_workers_fit/2026-10-28T23-34-14Z_investigation_cloudflare_workers_fit.md) §5 (Workers Paid marginal overage rates, excluding included monthly pools; **live account contract prices remain UNVERIFIED**) applied to the measured 96-mover scenario in [`doc/super/capacity.md`](../super/capacity.md) (60 inputs/s per mover = 5,760 inputs/s aggregate):

| Mode (96 sustained movers, 1 room) | Incoming WS msg/s | Billed DO req/hr (20:1 WS discount) | Marginal DO req cost/hr (`$0.15/M`) | Marginal row-write cost/hr if 1 row/msg (`$1.00/M`) | 720 h continuous row-write overage |
| --- | ---: | ---: | ---: | ---: | ---: |
| **Unbatched 60 Hz** (1 input/msg) | 5,760 | 1,036,800 | `$0.1555` | `$20.736` | `$14,929.92` |
| **Batched 20 Hz** (3 inputs/msg) | 1,920 | 345,600 | `$0.0518` | `$6.912` | `$4,976.64` |
| **Batched 10 Hz** (6 inputs/msg) | 960 | 172,800 | `$0.0259` | `$3.456` | `$2,488.32` |
| **Coalesced room tick @ 10 Hz** (1 journal row/tick) | 960 | 172,800 | `$0.0259` | **`$0.036`** (36,000 rows/hr) | **`$25.92`** |

Key takeaways:
1. **Row writes dominate by ~133× over 20:1-discounted WS request billing** at 10–60 Hz if every incoming message becomes a row. Indexes add extra row writes per insert.
2. **Coalescing inputs into 10 Hz batches + 1 durable row per settled tick/event** cuts row-write spend **576×** vs 1 row per raw 60 Hz input, and skipping journaling for ephemeral poses leaves only decisive events + periodic snapshots.
3. **Hibernation (`acceptWebSocket()`) avoids the always-on duration trap:** Cloudflare's worked example shows `$419.30/mo` non-hibernating vs `$20.65/mo` hibernated across 100 DOs (`workers_fit.md` §5).
4. **Bandwidth ceiling (separate from billing):** Even with free Worker/R2 egress, 96 movers at 150 ms JSON broadcast reached `81.21–84.8 Mbit/s` (`36.5 GB/h`), projecting `8.56 Gbit/s` for 960 all-to-all movers vs `214 Mbit/s` with spatial interest filtering (~24 avg recipients, `capacity.md`).
5. **10× check & remaining gap:** Validate these formulas against actual `rows_written`, active GB-s, idle-time distribution, and final contract invoice after `id-launchpad` / `id-hosted-worker` production load under `#27686` and `#27667`.

## 5. Stale Prose & Repository Discrepancies Observed

During this evaluation and `hosted-worker` / `id-launchpad` review, four stale prose items were noted:
1. [`doc/super/granular-breakdown.md`](../super/granular-breakdown.md) `L34` states `"GC does not exist"` — accurate for per-user `UserDO` `BLOBS_*` (`pkgs/id/hosted-worker/src/user-do.ts`, `#9935` family), but stale as a blanket statement because [`PublicPlaneDO`](../../pkgs/id/hosted-worker/src/public-plane-do.ts) wires `GcSweeper` for the `public` partition and [`world-blob-store.ts`](../../pkgs/id/hosted-worker/src/world-blob-store.ts) implements an unwired `collect()`.
2. [`doc/super/granular-breakdown.md`](../super/granular-breakdown.md) cites `research §4.1` and `research §4.3`, which are not checked into this repository.
3. [`pkgs/id/hosted-worker/wrangler.toml`](../../pkgs/id/hosted-worker/wrangler.toml) previously stated deployment was gated on `#2285` / `#3403` (both closed; tracked now under `#27686`) — comments updated in this change while leaving placeholder `database_id` untouched.
4. [`doc/super/status.md`](../super/status.md) marks `S4.1` `Yes` citing the live `id-launchpad` Worker probe, even though `id-hosted-worker` (`pkgs/id/hosted-worker/wrangler.toml`) remains an undeployed local scaffold (clarified in `status.md` evidence without claiming `id-hosted-worker` is deployed).

## 6. Next Actions & Ownership

- **No duplicate issues filed:** `#27686` already owns Cloudflare account provisioning (D1 `TENANCY_DB`, jurisdictional R2 buckets, `SUPER_JOBS` / `SUPER_JOBS_DLQ` queues, secrets, `S4.1`–`S4.18` live checks); `#27667` already owns `S4.12` custom domain/CDN + `10×` capacity measurements.
- **Unresolved pricing items to verify on live account before enabling:** Analytics Engine Workers Paid pricing, Workflows concurrent-instance/step caps, Containers jurisdiction pinning/GPU availability, and final Unified Observability billing terms (effective 2026-12-01).

**Verified when:** This evaluation record covers all five requested primitives (Containers, Hyperdrive, Analytics Engine, Logpush, Workflows) with verified repo citations and honest `UNVERIFIED` markers, includes the comparison matrix against DO/D1/R2/Queues and the `S4.17` 10–20 Hz batched vs 60 Hz unbatched cost formulas, documents the four stale-prose discrepancies, is indexed from [`doc/README.md`](../README.md), and passes `python3 -I scripts/research_workflow.py check --repo-root .` plus relative Markdown link verification with zero broken links.
