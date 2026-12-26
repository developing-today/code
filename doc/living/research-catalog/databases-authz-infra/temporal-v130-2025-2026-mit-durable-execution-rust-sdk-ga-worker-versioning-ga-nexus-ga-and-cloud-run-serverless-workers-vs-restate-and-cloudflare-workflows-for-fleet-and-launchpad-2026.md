# Temporal (`v1.30.x`, 2025–Dec 2026): MIT Durable Execution, Rust SDK GA, Worker Versioning GA, Temporal Nexus GA, and Cloud Run Serverless Workers vs. Restate 1.8 & Cloudflare Workflows for `fleet` and `launchpad`

- **Catalog lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Captured**: 2026-12-26
- **Upstream project**: [`temporalio/temporal`](https://github.com/temporalio/temporal/releases) (MIT license; [Server Changelog](https://temporal.io/changelog/product-area/server); [CLI Changelog](https://temporal.io/changelog/product-area/temporal-cli))
- **Tracked milestones**: Temporal Server `v1.30.x`, Temporal Rust SDK GA, Worker Versioning GA (Mar 2026), Temporal Nexus GA, Standalone Activities Public Preview (May 2026), Task Queue Priority & Fairness (May 2026), Serverless Workers for Google Cloud Run & AWS Lambda
- **Relevance to `developing-today/code`**: Direct durable-execution and long-horizon control-plane comparison for `fleet` and `launchpad` alongside [Restate 1.4–1.8](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md), [Cloudflare Workflows GA](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md), and [GCP Cloud Run Worker Pools](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)

## Executive Summary

Temporal is the mature, **MIT-licensed** durable-execution engine built on deterministic **Event History replay**: workflows persist an immutable event log in Temporal's backend database, and if a worker crashes mid-flight, another worker replays the history to reconstruct in-memory state and resume cleanly without duplicate side effects ([Talk Python #515](https://talkpython.fm/episodes/show/515/durable-python-execution-with-temporal); [ZenML comparison](https://www.zenml.io/blog/n8n-vs-temporal)).

Across 2025–2026, Temporal closed four historical adoption gaps that previously pushed Rust and Kubernetes/GCP teams toward lighter alternatives:

1. **Temporal Rust SDK reached GA**: Rust joined Go, Java, Python, TypeScript, .NET, PHP, and Ruby as a generally available Temporal SDK—making Temporal directly viable for `developing-today/code`'s Rust-first `fleet` services without a Go/TS sidecar ([Temporal Sitemap](https://temporal.io/sitemap)).
2. **Worker Versioning GA (Mar 2026) + KEDA autoscaling**: Solving Temporal's hardest day-2 deployment pain point, Worker Versioning pins in-flight workflows to compatible worker code builds while routing new executions to updated builds—paired with **Upgrade on Continue-as-New** (Public Preview) and KEDA-based Kubernetes autoscaling ([Temporal 2026 timeline](https://www.tvimk.in/); [Replay London summary](https://talkoverflow.substack.com/p/talkoverflow-19-replay-london-2025)).
3. **Temporal Nexus GA**: Provides durable cross-namespace and cross-team RPC boundaries while maintaining strict namespace isolation (with Nexus completion request ID validation backported to `v1.30.x`, `#13080`) ([Server Changelog](https://temporal.io/changelog/product-area/server); [GitHub Releases](https://github.com/temporalio/temporal/releases)).
4. **Standalone Activities, Task Queue Priority/Fairness, and Cloud Run Serverless Workers (2026)**: Standalone Activities (Public Preview, May 2026) remove workflow boilerplate for simple durable jobs, Task Queue Priority & Fairness prevents noisy-neighbor starvation, and Serverless Workers run Temporal workers on **Google Cloud Run** and AWS Lambda ([Temporal Sitemap](https://temporal.io/sitemap); [Temporal 2026 timeline](https://www.tvimk.in/)).

**Bottom-line guidance for `developing-today/code`**: Temporal is the strongest **permissively licensed (MIT)** choice for complex, multi-hour/multi-day `fleet` control planes and agent orchestration when you want a Rust SDK and self-hosted portability on Talos Kubernetes (backed by [CloudNativePG](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) PostgreSQL) or GCP Cloud Run. For edge-native, low-ceremony step workflows on Cloudflare, keep [Cloudflare Workflows](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md); for lightweight single-binary durable actors where BSL 1.1 is acceptable, compare [Restate 1.8](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md).

## Architecture & Persistence Model

Temporal Server comprises four logical services that can run in a single process for small deployments (`temporalio/auto-setup`) or scale independently on Kubernetes ([ZenML](https://www.zenml.io/blog/n8n-vs-temporal); [Self-hosting Temporal](https://blog.taigrr.com/blog/setting-up-a-production-ready-temporal-server/)):

- **Frontend**: Rate limiting, routing, JWT/mTLS authentication, and authorization.
- **History**: Event-sourced workflow state persistence and shard ownership.
- **Matching**: Task queue dispatch, priority, and fairness scheduling.
- **Worker**: Internal system background processing.

Workers live inside your own application boundary and make **outbound connections** to Temporal Server (no inbound firewall ports required on worker fleets) ([Talk Python #515](https://talkpython.fm/episodes/show/515/durable-python-execution-with-temporal)).

### Persistence Trade-Offs

- **Local dev (`SQLite`)**: Embedded SQLite runs cleanly for single-machine local dev and CI tests ([HN discussion](https://news.ycombinator.com/item?id=48326802)).
- **Production small-to-medium (`PostgreSQL` / `MySQL`)**: Requires two databases (`temporal` and `temporal_visibility`), pairing naturally with [PostgreSQL 18/19](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md) on [CloudNativePG](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md). Note that SQL persistence scales vertically on a primary instance rather than horizontally sharding across active-active writers ([HN discussion](https://news.ycombinator.com/item?id=48326802)).
- **High-scale self-hosted (`Cassandra`)**: Required for horizontal write sharding, but introduces substantial Cassandra + Ringpop operational overhead—driving many large teams to Temporal Cloud.

## Failure Modes & Operational Gotchas

1. **Non-determinism panics during Event History replay**: Mutating workflow logic in place without Worker Versioning or patching—or calling wall-clock time, OS RNG, or direct I/O inside a Workflow instead of an Activity—causes non-determinism errors on replay. Always use Temporal's deterministic logging/clock APIs ([Temporal Application notes](https://l-lin.github.io/tools/temporal/Temporal-Application)) and gate deployments with **Worker Versioning GA**.
2. **Database SPOF on self-hosted Postgres**: Workflow durability is strictly bounded by the backing database; lock down initial schema-setup superuser grants (`temporal` / `temporal_visibility`) after bootstrap and run HA Postgres with WAL archiving ([Self-hosting Temporal](https://blog.taigrr.com/blog/setting-up-a-production-ready-temporal-server/)).
3. **Unbounded Event History growth**: Long-running entity/agent workflows must periodically invoke `Continue-as-New` (which now pairs with **Upgrade on Continue-as-New**) to prevent history size and replay latency from blowing up.
4. **Overkill for simple stateless queues**: If a job only needs retryable background execution without multi-step state reconstruction or human-in-the-loop signals, Temporal's 4-service cluster is heavier than NATS JetStream or Standalone Activities.

## Comparison: Durable Execution Engines for `fleet` & `launchpad`

| Engine                                                                                                                                                                                                       | License      | Rust Support                | Hosting & Persistence                                                                                  | Versioning & Cross-Boundary                                             | Best Fit in `developing-today/code`                                                                             |
| :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------- | :-------------------------- | :----------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------- |
| **Temporal (`v1.30.x`)**                                                                                                                                                                                     | **MIT**      | Official Rust SDK GA        | Self-hosted K8s (Postgres/MySQL/Cassandra; SQLite dev) or Temporal Cloud; Cloud Run Serverless Workers | Worker Versioning GA (Mar 2026), Nexus GA, Task Queue Priority/Fairness | Complex `fleet` control planes, multi-day sagas, and durable AI/agent orchestration where MIT licensing matters |
| **[Restate `1.8`](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md)** | BSL 1.1      | First-class Rust SDK        | Lightweight Rust server + embedded SQLite virtual queue / Raft log                                     | Service-revision deployment pinning                                     | Compact homelab / Talos durable actors if BSL 1.1 is acceptable                                                 |
| **[Cloudflare Workflows GA](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)**        | Managed SaaS | Workers (`workers-rs` / TS) | Fully managed on Cloudflare Edge (`waitForEvent`, streamed outputs)                                    | Instance-pinned code versions                                           | `launchpad` edge workflows tightly coupled to R2, D1, and Durable Objects                                       |
| **[Cloudflare Durable Objects](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)**                                                                                                                 | Managed SaaS | Workers (`workers-rs` / TS) | Per-object SQLite + alarms on Cloudflare Edge                                                          | Single-threaded actor per key                                           | Low-latency per-room / per-tenant stateful edge coordination (`id`)                                             |

## Recommendations for `fleet` and `launchpad`

1. **Use Cloudflare Workflows for `launchpad` edge pipelines, Temporal for `fleet` core control planes**: Keep edge-resident, short-to-medium step workflows on Cloudflare Workflows (zero cluster ops), and adopt self-hosted Temporal (`v1.30.x` + Rust SDK GA + CloudNativePG on Talos) only when `fleet` needs MIT-licensed, multi-hour/multi-day sagas, human-in-the-loop signals, or cross-service Nexus boundaries.
2. **Enforce Worker Versioning GA from day one**: Never deploy unversioned long-running workflows—wire Worker Versioning and `Continue-as-New` boundaries into CI/CD and KEDA autoscaling before production traffic lands.
3. **Evaluate Cloud Run Serverless Workers for bursty GCP workloads**: Where `fleet` runs bursty activities on GCP (leveraging GCP credits), Temporal Serverless Workers on [Cloud Run](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md) eliminate idle worker compute while keeping outbound-only connectivity.

## Related Catalog Entries

- [Restate 1.4–1.8 Durable Actors & BSL 1.1 vs. Cloudflare Workflows](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md)
- [Cloudflare Workflows GA vs. Temporal, Restate, and DBOS](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [GCP Cloud Run Worker Pools GA & Direct VPC vs. Talos K8s](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)
- [CloudNativePG 1.28–1.30 on Talos](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [PostgreSQL 18–19 Async I/O & `REPACK CONCURRENTLY`](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
- [Cloudflare Durable Objects SQLite & R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [SpacetimeDB 2.0–2.1.9 vs. Durable Objects & CockroachDB](./spacetimedb-20-to-219-and-continuum-2026-in-process-wasm-reducers-tiered-storage-async-idc-and-bsl-vs-durable-objects-cockroachdb-and-tigerbeetle-2026.md)

## References

- [`temporalio/temporal` GitHub Releases](https://github.com/temporalio/temporal/releases) — `v1.30.x` release stream and Nexus completion request ID validation (`#13080`)
- [Temporal Server Changelog](https://temporal.io/changelog/product-area/server) — Temporal Nexus GA and Worker Versioning
- [Temporal CLI Changelog](https://temporal.io/changelog/product-area/temporal-cli) — Custom Roles Pre-Release (Jun 2026), Activity Operability, and CLI milestones
- [Temporal Official Sitemap](https://temporal.io/sitemap) — Rust SDK GA, Worker Versioning GA, KEDA autoscaling, Cloud Run Serverless Workers, and CNA status
- [Temporal 2026 Feature Timeline](https://www.tvimk.in/) — Worker Versioning GA (Mar 2026), Standalone Activities & Task Queue Priority/Fairness (May 2026)
- [ZenML: n8n vs Temporal vs ZenML (Jan 2026)](https://www.zenml.io/blog/n8n-vs-temporal) — 4-service architecture, MIT license, and Event History replay trade-offs
- [Self-hosting a Production-Ready Temporal Server (Apr 2025)](https://blog.taigrr.com/blog/setting-up-a-production-ready-temporal-server/) — `temporal` / `temporal_visibility` Postgres setup and least-privilege hardening
- [Talk Python #515: Durable Execution with Temporal (Aug 2025)](https://talkpython.fm/episodes/show/515/durable-python-execution-with-temporal) — Outbound worker connectivity and Kubernetes Helm deployment model
