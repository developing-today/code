# DBOS Transact (2025–2026: TS `v5.9`, Python `3.6`, Rust `0.6`, Java `1.3+`): Postgres-Native Durable Execution, `FOR UPDATE SKIP LOCKED` Queues, Conductor & Suspend-Mode Entitlements, and Comparison vs. Temporal, Restate & Cloudflare Workflows

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`Refs #20785`)
- **Snapshot Date**: 2027-01-02 (covering 2025–Dec 2026 SDK releases, Conductor, and Dec 2026 benchmarks)
- **Primary Subjects**: `DBOS Transact` (`dbos-transact-ts v5.9`, `dbos-transact-py 3.6`, `dbos-transact-golang`, `dbos-transact-java`, DBOS Rust `0.6`), DBOS Conductor & `transact-enterprise` Suspend Mode, vs. Temporal `v1.30`, Restate `1.8`, and Cloudflare Workflows

## 1. Executive Summary

**DBOS Transact** is an **MIT-licensed, library-first durable execution engine** that persists workflow histories, step checkpoints, durable queues, and cron schedules directly inside an existing **PostgreSQL** database—eliminating the external orchestrator cluster required by Temporal or Restate ([DBOS Python Repo](https://github.com/dbos-inc/dbos-transact-py), [Why Postgres for Durable Execution](https://www.dbos.dev/blog/why-postgres-durable-execution)). By late December 2026, DBOS expanded from its initial TypeScript/Python roots across five ecosystems: **TypeScript `v5.9`** (Dec 18, 2026), **Python `3.6.0`**, **Go**, **Java/Kotlin (`1.3+`, Nov 2026)**, and an early **Rust `0.6`** SDK ([DBOS TS Mirror](https://sourceforge.net/projects/dbos-transact-ts.mirror/), [DBOS Reddit Release Notes](https://www.reddit.com/r/dbos/), [DBOS Java Releases](https://github.com/dbos-inc/dbos-transact-java/releases), [DBOS Go Guide](https://docs.dbos.dev/golang/programming-guide)).

Its biggest architectural advantage is **zero-broker simplicity and ACID co-location**: when a workflow step executes against the same PostgreSQL database as the application's domain tables, business mutations and workflow progress commit in a single transaction, eliminating the dual-write problem ([Restate vs Temporal vs DBOS Analysis](https://kanopylabs.com/blog/restate-vs-temporal-vs-dbos-durable-execution)). However, a careful late-2026 audit exposes three critical boundaries for `fleet`, `launchpad`, and `super`: (1) **open-core feature gating**—distributed crash-recovery automation relies on **DBOS Conductor** (Pro \$99/mo, Teams \$499/mo, Enterprise custom), and **Suspend Mode** (freeing queue concurrency slots while waiting on `recv`/`sleep`) requires **`transact-enterprise` / `suspendWorkflows` entitlement** ([DBOS Java Nov 2026 Release](https://github.com/dbos-inc/dbos-transact-java/releases), [Mastra Workflow Comparison](https://mastra.ai/articles/best-workflow-orchestration-tools-software-factory)); (2) **Postgres throughput ceilings** under extreme parallel agent fan-out; and (3) a **60-second default executor recovery timeout** in distributed deployments ([Durable Execution Agents 2026](https://niteagent.com/blog/durable-execution-agents-2026/)).

## 2. Core Architecture & Postgres System Database

### 2.1 Library-Embedded Execution Model

Unlike Temporal (which separates client, orchestrator server, and worker clusters), DBOS runs inside the application process:

- **Decorators / Primitives**: Developers wrap ordinary functions with workflow, step, and transaction primitives (`@DBOS.workflow`, `@DBOS.step`, `@DBOS.transaction`, or `DBOS.runStep`). Each completed step's serialized output is checkpointed in the Postgres system database (`DBOS_SYSTEM_DATABASE_URL`). On restart, pending workflows replay completed steps from Postgres without re-executing external side effects and resume at the first incomplete step ([DBOS Next.js Guide](https://www.dbos.dev/blog/durable-nextjs-background-tasks)).
- **Queue Dispatch via `FOR UPDATE SKIP LOCKED`**: Durable task queues avoid Redis/BullMQ by polling Postgres with `SELECT * FROM workflow_status WHERE status = 'ENQUEUED' ORDER BY created_at ASC LIMIT N FOR UPDATE SKIP LOCKED`, letting concurrent workers claim disjoint batches with minimal lock contention and enforcing per-queue, per-worker, and per-partition concurrency and rate limits ([Why Postgres for Durable Execution](https://www.dbos.dev/blog/why-postgres-durable-execution), [DBOS Java Releases](https://github.com/dbos-inc/dbos-transact-java/releases)).
- **Queue Retention Semantics (`TS v5.6` / `Python 3.6`, Late 2026)**: Management operations (`cancel`, `resume`, `fork`, `rewind`) now preserve a workflow's original queue association so resumed, rewound, or forked runs automatically re-enqueue on their origin queue while cancelled/terminated runs free their queue slots ([DBOS Release Notes](https://www.reddit.com/r/dbos/)).
- **Recommended Web/Serverless Split (Dec 2026)**: For frameworks like Next.js that evaluate server modules across ephemeral contexts, DBOS recommends splitting into two processes sharing one Postgres instance—a lightweight `DBOSClient` in the web tier that enqueues/queries status (`DBOS.setEvent`), and a dedicated DBOS worker process executing long-lived workflows ([DBOS Next.js Guide](https://www.dbos.dev/blog/durable-nextjs-background-tasks)).

### 2.2 DBOS Conductor & Open-Core Entitlement Boundaries

- **Out-of-Band Control Plane (`Conductor`)**: DBOS Conductor connects to self-hosted DBOS worker processes over WebSockets (`DBOS_CONDUCTOR_KEY`) without direct access to the application's Postgres data. It detects dead/restarted executors, triggers exactly-once workflow recovery to healthy instances, and provides a live observability/cancellation/restart UI (Pro \$99/mo, Teams \$499/mo, Enterprise custom) ([Introducing DBOS Conductor](https://www.dbos.dev/blog/introducing-dbos-conductor), [Mastra Comparison](https://mastra.ai/articles/best-workflow-orchestration-tools-software-factory)).
- **Suspend Mode Entitlement Gate (Verified Nov 30, 2026)**: In `dbos-transact-java` (`Nov 30, 2026`), **Suspend Mode**—which allows a workflow awaiting `recv` or `sleep` to throw `DBOSWorkflowSuspendedException` (an `Error` subclass) and release its queue concurrency slot while waking on the **database clock** (immune to executor clock skew)—requires `dev.dbos:transact-enterprise` and a `suspendWorkflows` entitlement (Conductor key or Transact Enterprise key). Without it, long-sleeping workflows hold queue concurrency slots or threads unless manually split into scheduled continuations ([DBOS Java Releases](https://github.com/dbos-inc/dbos-transact-java/releases)).

## 3. Benchmarks, Failure Modes & Trade-Offs

### 3.1 Four-Way Durable Execution Comparison (Late 2026)

| Dimension | DBOS Transact (`v5.9` TS / `3.6` Py / `0.6` Rust) | Temporal (`v1.30`) | Restate (`1.8`) | Cloudflare Workflows |
| --- | --- | --- | --- | --- |
| **Runtime Footprint** | Embedded library + existing Postgres | External cluster + DB | Dedicated Rust server (Raft/journal) | Managed Workers runtime |
| **License / Open-Core** | MIT library; Conductor & Suspend Mode commercial | MIT core; Temporal Cloud | BSL 1.1 server; MIT SDKs | Proprietary managed SaaS |
| **Dual-Write Elimination** | Native (app + workflow in same PG txn) | No (separate event store) | Virtual Object state co-located | D1/DO separate from Workflow state |
| **Rust Support (2026)** | Early (`0.6`) | GA Rust SDK | Mature Rust SDK | Workers Rust/Wasm |
| **Best Fit** | Postgres-first apps, low-ops teams | High-scale enterprise orchestration | Fine-grained agent tool loops | Cloudflare-native edge pipelines |

### 3.2 Performance & Verified Failure Modes

1. **Vendor Benchmark Caveat (Dec 16, 2026)**: In Restate's 8-workload agent/backend benchmark on identical hardware, **Restate claimed** `40x` the throughput of Temporal and `21x` that of DBOS on parallel tool-call sequences ([Restate Durable Execution Benchmark](https://restate.dev/blog/durable-execution-benchmark)). Treat exact ratios as a **vendor claim**, but the structural takeaway holds: synchronous Postgres row checkpointing and `SKIP LOCKED` polling have a lower ceiling than an append-only Raft journal when thousands of agents fire fine-grained sub-second steps concurrently.
2. **60-Second Executor Failover Window**: In multi-replica deployments, Conductor's default executor timeout is `60` seconds—if an executor pauses (GC, network partition, pod eviction) beyond that window, another executor may pick up the workflow, so external non-transactional steps still require idempotency keys ([Durable Execution Agents 2026](https://niteagent.com/blog/durable-execution-agents-2026/)).
3. **Postgres Lock & Bloat Pressure**: High-volume workflows generate heavy `UPDATE`/`DELETE` churn on `workflow_status` and `operation_outputs`; operators must tune autovacuum, retention pruning, and `systemDatabaseIdleTransactionTimeout` on CloudNativePG or managed Postgres.
4. **Cross-Platform / Wasm / Android Limits**: Because DBOS requires a direct PostgreSQL TCP connection pool (`DBOS_SYSTEM_DATABASE_URL`), it is a **server-side backend library**—not suitable for browser Wasm, offline-first Android (`id`), or direct Cloudflare Workers isolates (which lack persistent raw TCP Postgres pools without Hyperdrive/external workers).

## 4. Concrete Relevance to `fleet`, `launchpad`, and `super`

1. **`super` & CloudNativePG on Talos**: Where `super` already runs PostgreSQL (`CloudNativePG 1.30` on Talos/LINSTOR), DBOS Transact gives immediate ACID background jobs, webhook ordering, and cron scheduling with **zero new control-plane pods**—dramatically lighter than operating a self-hosted Temporal cluster.
2. **`fleet` & `launchpad` Rust Services**: Because DBOS Rust is still at `0.6` (early) and Suspend Mode / distributed failover lean on commercial Conductor entitlements, Rust-native `fleet` control planes should keep **Temporal `v1.30` (MIT, Rust SDK GA)** or **NATS JetStream** for heavy Rust orchestration, and **Cloudflare Workflows** for edge-native `launchpad` pipelines.
3. **PostgreSQL + DBOS Guardrail**: If adopting DBOS for TypeScript (`v5.9`) or Python (`3.6`) services in `super`/`launchpad`, isolate `DBOS_SYSTEM_DATABASE_URL` into a dedicated database or schema with aggressive autovacuum and verify whether self-hosted multi-replica failover requires Conductor or a lightweight custom recovery sweeper.

## 5. Related Catalog Entries

- [Temporal `v1.30` (2025–2026): MIT Durable Execution, Rust SDK GA, Worker Versioning GA & Nexus GA](./temporal-v130-2025-2026-mit-durable-execution-rust-sdk-ga-worker-versioning-ga-nexus-ga-and-cloud-run-serverless-workers-vs-restate-and-cloudflare-workflows-for-fleet-and-launchpad-2026.md)
- [Restate `1.4`–`1.8` (Dec 2026): Durable Actors, SQLite Virtual Queue Scheduler & BSL 1.1 Boundary](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md)
- [Cloudflare Workflows GA (2025–2026): Step Durability, `waitForEvent` & Event Subscriptions vs. Temporal, Restate & DBOS](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [PostgreSQL 18–19 (2025–2026): Async I/O, `REPACK CONCURRENTLY`, `WAIT FOR LSN` & OAuth2](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
- [CloudNativePG `1.28`–`1.30`: Lease Failover, Image Catalog Extensions & `CVE-2026-44477`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [CockroachDB `v26.4.3` (Dec 2026): Go `1.26.11`, Key-Size Guardrails, Global Table Buffering & Aegis MCP](./cockroachdb-v2643-dec-2026-go-12611-cve-97054-key-size-guardrails-global-table-buffering-and-aegis-mcp-2026.md)
