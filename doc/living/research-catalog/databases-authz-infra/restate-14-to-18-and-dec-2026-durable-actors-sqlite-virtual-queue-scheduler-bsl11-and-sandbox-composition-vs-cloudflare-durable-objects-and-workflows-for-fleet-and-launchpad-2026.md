# Restate (`1.4`–`1.8`) & Dec 2026 Durable Actors (Per-Key SQLite in Sandboxes): Virtual-Queue Scheduling, BSL 1.1 Boundary, and Composition vs. Cloudflare Durable Objects & Workflows for `Fleet` and `Launchpad`

- **Catalog lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status**: Living research note (baseline anchored December 26, 2026)
- **Tracking**: `Refs #20785`
- **Primary targets**:
  - [Restate Releases (`1.2`–`1.8`, Feb 2025–Oct 2026)](https://restate.dev/blog/tags/Releases) & [Restate Engineering Blog](https://restate.dev/blog)
  - [Durable Actors on Restate: Durable Objects that Run in Sandboxes and Workflows (Dec 16–17, 2026)](https://restate.dev/blog/durable-actors)
  - [Restate 1.5 Release Notes](https://restate.dev/blog/announcing-restate-1-5) & [Restate Server License (`BSL 1.1`)](https://github.com/restatedev/restate/blob/main/LICENSE)

## Executive Summary

**Restate** is a distributed durable-execution runtime that unifies **journaled durable functions**, **long-running workflows**, **Virtual Objects**, and—as of its **December 16–17, 2026 Developer Preview**—**Durable Actors** with per-key SQLite-compatible databases that run inside arbitrary containers or sandboxes ([Durable Actors Blog](https://restate.dev/blog/durable-actors)).

Across 2025–2026, Restate progressed rapidly from `1.2` (February 2025) through **`1.8` ("Mind the Queue", October 14, 2026)**, raised a \$20M Series A (September 29, 2026), launched **Restate Cloud** (GA September 2025; SOC 2 / Enterprise SSO / RBAC / client-side encryption / HIPAA February 2026) and **Restate BYOC** (July 2026), and published open benchmarks against Temporal and DBOS (December 14, 2026) ([Restate Blog](https://restate.dev/blog); [Releases](https://restate.dev/blog/tags/Releases)).

For `developing-today/code` (`Fleet`, `Launchpad`, and Talos/Cloudflare/GCP hybrid topologies), Restate's December 2026 **Durable Actors** architecture is the most direct self-hostable / multi-cloud counterpart to **Cloudflare Durable Objects + Containers + Workflows**—with two critical trade-offs:

1. **Decoupled runtime vs. embedded edge**: Restate keeps each key's durable queue and SQLite-compatible database in the Restate cluster while user actor/workflow processes run anywhere over HTTP/2 (Kubernetes/Talos pods, GCP Cloud Run, AWS Fargate, Knative, or isolated Modal sandboxes). That enables hybrid topologies—such as a shared coordinator actor on Talos Kubernetes dispatching work to isolated per-session coding sandboxes via durable RPC ([Durable Actors Blog](https://restate.dev/blog/durable-actors)).
2. **BSL 1.1 source-available licensing**: Unlike MIT/Apache-2.0 runtimes, the Restate server uses **Business Source License 1.1** (converting to a GPLv2+-compatible Change License after 4 years) with an Additional Use Grant that allows internal production self-hosting **but forbids offering a "Public Restate Platform Service"** where third-party developers register and invoke their own Restate endpoints ([restate/LICENSE](https://github.com/restatedev/restate/blob/main/LICENSE)).

## 2025–2026 Release & Platform Timeline

| Milestone                              | Date               | Verified Highlights                                                                                                                                                                                            | Source                                                         |
| -------------------------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| **`1.2`**                              | Feb 17–18, 2025    | Highly-available distributed deployments and graphical introspection UI                                                                                                                                        | [Restate 1.2](https://restate.dev/blog/announcing-restate-1.2) |
| **`1.4`**                              | Jul 2, 2025        | Improved cluster resiliency and workload balancing with lower resource overhead                                                                                                                                | [Releases](https://restate.dev/blog/tags/Releases)             |
| **`1.5` & Cloud GA**                   | Sep 29–Oct 1, 2025 | Restate Cloud opened publicly; added invocation management and re-triggering as a dead-letter-queue (DLQ) alternative, faster SQL UI queries, and AWS Lambda compression                                       | [Restate 1.5](https://restate.dev/blog/announcing-restate-1-5) |
| **`1.6` & Enterprise Cloud**           | Feb 10–11, 2026    | Greater invocation control, improved multi-cloud support; Restate Cloud added SOC 2, Enterprise SSO, RBAC, client-side encryption, and HIPAA                                                                   | [Releases](https://restate.dev/blog/tags/Releases)             |
| **`1.7` & Restate BYOC**               | Jul 6–7, 2026      | End-to-end **flow control** primitives protecting downstream services, revamped UI and long-running tracing; **Restate BYOC** (managed inside user VPC; vendor claims up to 10× cheaper at high volumes)       | [Releases](https://restate.dev/blog/tags/Releases)             |
| **`1.8: Mind the Queue`**              | Oct 14, 2026       | Enabled the **virtual-queue scheduler** by default and exposed visibility into why queued invocations are waiting                                                                                              | [Releases](https://restate.dev/blog/tags/Releases)             |
| **Durable Coroutines & Agent Harness** | Nov 2–Dec 2, 2026  | TypeScript Durable Coroutines (millisecond-overhead concurrent routines inside a single durable function), GitHub/Linear incoming webhooks (Nov 16), and open-source reactive TypeScript agent harness (Dec 2) | [Restate Blog](https://restate.dev/blog)                       |
| **Durable Actors (Preview)**           | Dec 16–17, 2026    | Stateful per-key actors with embedded **SQLite-compatible databases** running in arbitrary sandboxes/containers over HTTP/2, composable with journaled workflows                                               | [Durable Actors Blog](https://restate.dev/blog/durable-actors) |

## Architecture: Journaling vs. Durable Actors (Per-Key SQLite)

Restate explicitly distinguishes two complementary durability models on the same cluster ([Durable Actors Blog](https://restate.dev/blog/durable-actors)):

- **Journaled Durable Execution (Functions & Workflows)**: Captures every deterministic step/side-effect in an append-only execution journal and replays automatically after a crash. Best for multi-step orchestration, sagas, and external tool calls where strong out-of-the-box step consistency matters.
- **Durable Actors & Virtual Objects (Per-Key State)**: Gives each entity key its own single-writer queue and **SQLite-compatible database**, sleeping when idle. The application code decides when and how to persist state—better suited for long-lived stateful sessions, agent workspaces (`pi-durable`, `OpenCode`), and libraries written around local SQLite state.

When an isolated sandbox crashes mid-turn, the router spins up a fresh sandbox and Restate retries the turn against the actor's persisted SQLite state without blindly re-executing cut-off shell commands ([Durable Actors Blog](https://restate.dev/blog/durable-actors)).

## Trade-Off Comparison: Restate vs. Cloudflare Durable Objects/Workflows & Cloud Run

| Dimension                | Restate (`1.8` + Durable Actors)                                                                                              | Cloudflare Durable Objects + Workflows + Containers                                          | GCP Cloud Run + Self-Managed Queue/DB                                       |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| **Compute placement**    | **Any HTTP/2 target**: Talos Kubernetes, Cloud Run, Fargate, Knative, or isolated Modal sandboxes                             | Cloudflare global edge (V8 isolates + `ctx.container` sidecars)                              | Regional GCP containers / worker pools (incl. GPUs)                         |
| **Per-key state model**  | Per-key queue + SQLite-compatible DB held by Restate cluster; mixes with journaled workflows                                  | Embedded DO SQLite co-located with isolate + Workflows `step.do`/`waitForEvent`              | External Postgres / Spanner / Turso (no built-in single-writer actor queue) |
| **Queue & backpressure** | `1.7` end-to-end flow control + `1.8` default virtual-queue scheduler with wait-reason introspection                          | Per-DO single-threaded mailbox + Workflows step retries                                      | DIY (Pub/Sub, NATS JetStream, or Temporal)                                  |
| **Licensing & lock-in**  | **BSL 1.1** server (free for internal self-hosting; no third-party managed Restate PaaS); zero cloud-provider compute lock-in | Proprietary managed SaaS (`workerd` Apache-2.0, but DO/Workflows orchestration is CF-hosted) | Managed GCP compute; standard OCI containers                                |
| **Maturity caveats**     | Durable Actors is **Developer Preview** (Dec 2026); sandbox router is still evolving toward managed Cloud routing             | Mature global edge, but constrained by Worker isolate limits and CF container sizing         | High operational DIY overhead for durable replay                            |

## Architectural Relevance for `developing-today/code` (`Fleet`, `Launchpad`, `id`)

1. **Where Cloudflare Workflows / Durable Objects still wins (`Launchpad` edge)**: For globally distributed, low-latency user-facing HTTP/WebSocket sessions that fit comfortably inside Cloudflare Workers + DO SQLite, Cloudflare avoids operating any self-hosted stateful cluster.
2. **Where Restate `1.8` + Durable Actors shines (`Fleet` & Talos/GCP hybrid workloads)**: When orchestration needs **heavy Linux containers, Nix builds, GPU workers, or isolated coding sandboxes** running on Talos Kubernetes, GCP Cloud Run, or homelab Threadripper nodes—while still wanting Cloudflare Durable Object semantics (per-key SQLite + single-writer queue + sleep-when-idle) composed with journaled workflows—Restate bridges that gap without cloud lock-in.
3. **BSL 1.1 compliance guardrail**: Internal production deployment of Restate inside `Fleet` or `Launchpad` is explicitly permitted under the BSL 1.1 Additional Use Grant; however, if `Launchpad` ever lets external third-party developers register and invoke arbitrary Restate endpoints as a multi-tenant PaaS, verify license boundaries before exposing Restate directly.
4. **Operational readiness**: Treat **`1.8` journaled workflows + Virtual Objects** as production-ready for Talos/Cloud Run evaluation today, and track **Durable Actors** through its post-December-2026 preview stabilization before depending on its per-key SQLite sandbox router in production.

## Related Catalog Notes

- [Cloudflare Workflows GA (2025–2026): Step Durability, `waitForEvent`, Streamed Outputs & Event Subscriptions vs. Temporal, Restate & DBOS for `Launchpad` and `Fleet`](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [Cloudflare Containers: `ctx.container`, Durable Object Scheduling, Snapshots & Dec 2026 Legacy Sunset](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
- [Cloudflare Durable Objects SQLite & R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [SpacetimeDB 2.0–2.1.9 & Continuum (2026): In-Process Wasm Reducers, Tiered Storage, Async IDC & BSL vs. Durable Objects, CockroachDB & TigerBeetle](./spacetimedb-20-to-219-and-continuum-2026-in-process-wasm-reducers-tiered-storage-async-idc-and-bsl-vs-durable-objects-cockroachdb-and-tigerbeetle-2026.md)
- [GCP Cloud Run (2025–2026): Worker Pools GA, Blackwell RTX PRO 6000 GPUs, Instances, Direct VPC & vs. Cloudflare Containers and Talos K8s for `Fleet` and `Launchpad`](./gcp-cloud-run-2025-2026-worker-pools-ga-blackwell-rtx-pro-6000-gpus-instances-direct-vpc-and-vs-cloudflare-containers-and-talos-k8s-for-fleet-and-launchpad-2026.md)
- [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
