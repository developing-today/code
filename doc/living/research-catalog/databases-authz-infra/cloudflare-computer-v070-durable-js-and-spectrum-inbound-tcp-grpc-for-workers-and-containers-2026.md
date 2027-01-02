---
title: "@cloudflare/computer (v0.7.0 Durable JS & Approvals) and Spectrum Inbound TCP/gRPC for Workers & Containers (2026)"
slug: cloudflare-computer-v070-durable-js-and-spectrum-inbound-tcp-grpc-for-workers-and-containers-2026
lane: databases-authz-infra
status: completed
last_researched_at: 2026-12-31
next_refresh_at: 2027-06-30
refs:
  - "#20785"
---

# `@cloudflare/computer` (v0.7.0 Durable JS & Approvals) and Spectrum Inbound TCP/gRPC for Workers & Containers (2026)

## Executive Summary

In the second half of 2026, Cloudflare closed two major architectural gaps in its Workers + Durable Objects + Containers stack:

1. **Higher-Level Durable Agent Runtime (`@cloudflare/computer`, Aug–Oct 2026)**: Launched in early preview on August 3, 2026 ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-08-03-cloudflare-computer/)) and upgraded in **v0.7.0** on October 26, 2026 ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-10-26-computer-durable-javascript/)), `@cloudflare/computer` embeds a SQLite-backed virtual filesystem (`Workspace`) inside any Durable Object and dynamically routes execution between lightweight **V8 isolates** (`just-bash` + Dynamic Workers via `WorkerJavaScriptBackend`) and full Linux **Cloudflare Containers** mounted over **FUSE**. Version `0.7.0` added **deterministic replay recovery** (`onInterrupt: "replay"`) across deploys and crashes, plus human-in-the-loop approval gates (`ctx.interrupt()`, `workspace.runtime.pending()`, `workspace.runtime.respond()`) whose wait time does not count against execution timeouts.
2. **Inbound TCP & Bidirectional gRPC via Spectrum (Aug–Dec 2026)**: Promoted to public beta on November 19, 2026 ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-11-19-inbound-tcp/)) and unified with UDP Worker-origin routing docs on December 16, 2026 ([Cloudflare Spectrum Docs](https://developers.cloudflare.com/spectrum/how-to/route-traffic-to-a-worker/)), Spectrum now routes public Layer 4 TCP connections directly into a Worker's `connect(socket, env)` handler, which pipes raw TCP streams (`allowHalfOpen: true`) through a Durable Object into a Cloudflare Container via `this.ctx.container.getTcpPort(port).connect(...)`. This unlocks bidirectional gRPC, MQTT, and custom binary protocols at Cloudflare's Anycast edge—subject to sharp plan limits (1 TCP + 1 UDP Worker-origin app per Pro/Business zone without Spectrum Enterprise, no `socket.startTls()`, and no edge TLS termination without Spectrum Enterprise).

For `developing-today/code` (`launchpad`, `fleet`, `super`, and `id`), `@cloudflare/computer` offers a compelling blueprint for **isolate-first, container-on-demand** agent sandboxes with built-in approval durability, while Spectrum Worker-origin TCP/gRPC unlocks edge-fronted gRPC and binary control-plane services without standing up dedicated L4 load balancers—provided TLS termination and single-port plan caps are designed in from day one.

---

## 1. `@cloudflare/computer`: Architecture & `v0.7.0` Durable JavaScript

### 1.1 Dual-Backend Workspace Inside a Durable Object

Rather than booting a full microVM container for every agent tool call, `@cloudflare/computer` separates persistent state/orchestration from execution backends:

- **SQLite-Backed Virtual Filesystem (`Workspace`)**: Instantiated directly inside a Durable Object (`new Workspace({ storage: this.ctx.storage })`), populated from R2/cloud storage, Git repositories, or caller-supplied files. All file reads, writes, edits, shell commands, and Git operations are gated, audited, and observed.
- **Isolate Backend (`just-bash` + Dynamic Workers / `WorkerJavaScriptBackend`)**: Millisecond-scale V8 isolate execution for file manipulation, data transformation, and scripted tool orchestration—avoiding container cold-start latency and per-VM memory overhead.
- **Container Backend (Cloudflare Containers via FUSE)**: Full Linux userland mounted against the Workspace filesystem over FUSE when an agent needs native binaries, compilers, or package managers.
- **AI SDK-Compatible Toolkit**: Exposes standard tools (`read`, `write`, `edit`, `ls`, `exec`) and guides the model to pick the lighter isolate path before escalating to a container.

### 1.2 `v0.7.0` Replay Recovery & Human-in-the-Loop Approval Gates

Introduced on October 26, 2026 ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-10-26-computer-durable-javascript/)), `WorkerJavaScriptBackend` supports durable execution semantics similar in spirit to Temporal, Restate, and Cloudflare Workflows, but scoped directly to dynamically loaded agent JavaScript:

- **Replay on Crash/Deploy (`onInterrupt: "replay"`)**: When a Durable Object restarts due to a deploy or crash, recovery re-executes the script from the beginning, replaying recorded results for completed module calls without re-emitting previously recorded output. Recovery triggers on the next `workspace.runtime` call or proactively via `workspace.runtime.recover()` inside a Durable Object alarm.
- **At-Least-Once Side-Effect Caveat**: If an interruption occurs _after_ an external call executes but _before_ its result is persisted to Durable Object SQLite, replay can repeat that call. Developers must pass `ctx.callId` as an idempotency key to downstream APIs or guard non-repeatable calls with `unsafeToRepeat()`.
- **Custom Approval Modules (`ctx.interrupt()`)**: Host code exposes virtual modules (e.g., `"ws:github"` imported by agent code as `import { postComment } from "ws:github"`). Calling `await ctx.interrupt({ issue, body })` suspends execution durably across deploys without burning execution timeout budgets. An external UI or operator inspects `await workspace.runtime.pending()` and resolves via `await workspace.runtime.respond(call.id, call.callId, { approved: true })`.

### 1.3 Positioning vs. Sandbox SDK 1.0, Cloudflare Workflows & Restate

| Primitive                      | Best Fit                                                      | Execution Model                                        | Durability & Approval Model                                      | Production Readiness (Dec 2026)                                |
| :----------------------------- | :------------------------------------------------------------ | :----------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------------- |
| **`@cloudflare/computer`**     | AI agents needing shell/FS + dynamic JS + approvals           | Isolate (`just-bash`/Dynamic Workers) + FUSE Container | Replay log (`onInterrupt: "replay"`), `ctx.interrupt()`          | **Early preview** (v0.7.0, experimentation/prototyping)        |
| **Cloudflare Sandbox SDK 1.0** | Direct microVM container control inside your own DO           | `ctx.container` Firecracker microVM + snapshots        | Manual DO storage + container snapshots (20 GB / 30 d)           | Public beta (legacy `Container`/`Sandbox` sunset Dec 31, 2026) |
| **Cloudflare Workflows**       | Multi-step backend orchestration (`step.do` / `waitForEvent`) | Stateless Worker steps + durable event log             | Step-level memoization + external event wakeups                  | GA                                                             |
| **Restate / Temporal**         | Polyglot durable actors & long-running workflows              | External service / self-hosted on Talos/K8s            | Deterministic journal replay (Restate SQLite / Temporal history) | GA (self-hostable, zero Cloudflare lock-in)                    |

---

## 2. Spectrum Inbound TCP & Bidirectional gRPC for Workers & Containers

### 2.1 End-to-End Socket Forwarding Architecture

With the November 19, 2026 public beta ([Cloudflare Changelog](https://developers.cloudflare.com/changelog/post/2026-11-19-inbound-tcp/)) and December 16, 2026 Spectrum Worker-origin docs ([Cloudflare Spectrum Docs](https://developers.cloudflare.com/spectrum/how-to/route-traffic-to-a-worker/)), inbound Layer 4 TCP flows traverse three hops:

1. **Spectrum Edge -> Worker `connect(socket, env)`**: Anycast L4 DDoS-protected TCP ingress invokes the Worker's `connect()` handler once per TCP connection (or once per 2-tuple client IP/source-port flow for UDP).
2. **Worker -> Durable Object**: The Worker opens a socket to a named Durable Object (`env.GRPC_CONTAINER.getByName("grpc-demo").connect("grpc-container:50051", { allowHalfOpen: true, secureTransport: "off" })`) and pipes `socket.readable` <-> `durableObjectSocket.writable` bidirectionally.
3. **Durable Object -> Container**: Inside the Durable Object's `connect(socket)` handler, `this.ctx.container.getTcpPort(50051).connect("10.0.0.1:50051", { allowHalfOpen: true, secureTransport: "off" })` bridges the stream into any TCP/HTTP2/gRPC server (Node.js `@grpc/grpc-js`, Rust `tonic`, Go `grpc-go`, MQTT broker, or custom binary protocol).

Setting **`allowHalfOpen: true`** at both hops is mandatory to preserve TCP half-closes required by gRPC streaming RPCs.

### 2.2 Operational Constraints, TLS Boundaries & Plan Limits

Per the [December 16, 2026 Spectrum documentation](https://developers.cloudflare.com/spectrum/how-to/route-traffic-to-a-worker/), operators must account for strict configuration and plan constraints:

- **Plan Quotas**: On **Pro and Business** zones without Spectrum Enterprise, you get **at most one TCP and one UDP Worker-origin application per zone**, each bound to a **single port** (port ranges are unsupported). Workers usage is billed separately from Spectrum.
- **No TLS Termination Without Spectrum Enterprise**: Pro/Business Worker-origin apps must omit `tls`—Spectrum passes raw encrypted bytes through to the Worker/DO/Container, meaning **the Container must terminate TLS itself** (e.g., loading certs from Cloudflare Secrets Store).
- **No `socket.startTls()` on Inbound Spectrum Sockets**: Workers cannot upgrade an inbound Spectrum socket via `socket.startTls()`, even when `tls` is `off`. Protocols relying on STARTTLS must be proxied directly to a backend that performs the TLS upgrade.
- **Spectrum Enterprise TLS & gRPC ALPN**: Enterprise zones can set `tls: "flexible"` (requires an Advanced or Custom certificate; Universal SSL is unsupported) plus `"edge_alpn_protocols": ["h2"]` so Spectrum negotiates HTTP/2 ALPN at the edge and delivers cleartext HTTP/2 frames to the Worker (rejecting non-`h2` clients).
- **Disallowed Fields & API Details**: `traffic_type` must be `"worker"` and `origin_worker_id` must use the Worker's **tag (ID)**, not its script name. Do not set `origin_direct`, `origin_dns`, `origin_port`, `virtual_network_id`, Proxy Protocol, or Argo Smart Routing. For UDP Worker origins, payloads must stay under **1,200 bytes** because Spectrum drops fragmented UDP packets, and Workers cannot open outbound UDP sockets (reply-only on the inbound flow; requires `compatibility_date >= 2026-12-16` or `udp_ingress` flag).

---

## 3. Concrete Relevance to `developing-today/code` (`launchpad`, `fleet`, `super`, `id`)

1. **`launchpad` Agent Sandboxes (`@cloudflare/computer` Pattern)**: Even while `@cloudflare/computer` remains in early preview, its **two-tier architecture** (Durable Object SQLite virtual FS + isolate-first `WorkerJavaScriptBackend` + FUSE-mounted Container escalation + `ctx.interrupt()` approval gates) maps directly onto `launchpad` agent workflows. Pair it with the post-Sep-2026 `ctx.container` snapshot hygiene rules (never bake secrets into container snapshots; inject credentials via the DO outbound request handler — see [Cloudflare Containers Sep 2026 `dm-thin` Hardening](./cloudflare-containers-sep-2026-dm-thin-skip-block-zeroing-cross-tenant-disk-exposure-firecracker-and-lvm-thin-linstor-hardening-2026.md)).
2. **`fleet` & `id` Edge gRPC / Binary Protocol Ingress**: Spectrum Worker-origin TCP lets `fleet` or `id` expose a single Anycast gRPC or custom binary TCP endpoint (for example, a Rust `tonic` service inside a Cloudflare Container) on a Pro/Business zone with zero L4 VM management, as long as the Container terminates TLS itself and respects the 1-TCP-port-per-zone limit. For multi-port or mTLS-heavy workloads (e.g., NATS leaf nodes, Postgres wire protocol, or multi-tenant gRPC), self-hosted Talos/Cilium or `cloudflared` tunnels remain more economical than Spectrum Enterprise.
3. **Durable Replay Discipline**: Whether adopting `@cloudflare/computer` v0.7.0, Cloudflare Workflows, or Restate, enforce deterministic idempotency keys (`ctx.callId`) on every external side effect and explicitly mark non-idempotent mutations (`unsafeToRepeat()`).

---

## 4. Related Research & Cross-Links

- [Cloudflare Containers `ctx.container`, Durable Object Scheduling, Snapshots & Dec 2026 Legacy Sunset](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
- [Cloudflare Containers Sep 2026 `dm-thin` `skip_block_zeroing` Cross-Tenant Disk Exposure & LVM-Thin/LINSTOR Hardening](./cloudflare-containers-sep-2026-dm-thin-skip-block-zeroing-cross-tenant-disk-exposure-firecracker-and-lvm-thin-linstor-hardening-2026.md)
- [Cloudflare Sandbox SDK, Durable Objects & Firecracker MicroVMs vs. Dynamic Workers](./cloudflare-sandbox-sdk-2025-2026-durable-objects-firecracker-microvm-containers-r2-snapshots-671ms-cold-start-and-vs-dynamic-workers-for-launchpad-and-fleet-2026.md)
- [Cloudflare Dec 2026 `workerd`, S3 Durable Objects Clustering & Inbound UDP Workers](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
- [Cloudflare `cf` CLI, Dynamic Workers, Durable Object Facets & Containers](./cloudflare-cf-cli-dynamic-workers-durable-object-facets-and-containers-2026.md)
- [Cloudflare Durable Objects Dec 2026 SQLite Cold Storage Export, 30-Day PITR & Container Root Caveats](./cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md)
- [Cloudflare Workflows GA vs. Temporal, Restate & DBOS](./cloudflare-workflows-ga-2025-2026-step-durability-waitforevent-streamed-outputs-and-event-subscriptions-vs-temporal-restate-and-dbos-for-launchpad-and-fleet-2026.md)
- [Restate 1.4–1.8 Durable Actors & Sandbox Composition vs. Cloudflare Durable Objects](./restate-14-to-18-and-dec-2026-durable-actors-sqlite-virtual-queue-scheduler-bsl11-and-sandbox-composition-vs-cloudflare-durable-objects-and-workflows-for-fleet-and-launchpad-2026.md)

---

## 5. Primary Sources & Citations

- [Cloudflare Changelog: Preview `@cloudflare/computer` agent runtime (Aug 3, 2026)](https://developers.cloudflare.com/changelog/post/2026-08-03-cloudflare-computer/) — verified SQLite-backed `Workspace`, `just-bash` + Dynamic Workers isolate backend, FUSE-mounted Cloudflare Containers backend, and AI SDK toolkit.
- [Cloudflare Changelog: Cloudflare Computer v0.7.0 durable JavaScript & approvals (Oct 26, 2026)](https://developers.cloudflare.com/changelog/post/2026-10-26-computer-durable-javascript/) — verified `WorkerJavaScriptBackend`, `onInterrupt: "replay"`, `workspace.runtime.recover()`, `unsafeToRepeat()`, `ctx.interrupt()`, `pending()`, and `respond()`.
- [Cloudflare Changelog: Inbound TCP and gRPC for Workers and Containers public beta (Nov 19, 2026)](https://developers.cloudflare.com/changelog/post/2026-11-19-inbound-tcp/) — verified Spectrum -> Worker `connect()` -> Durable Object -> `this.ctx.container.getTcpPort(50051).connect(...)` with `allowHalfOpen: true` and bidirectional gRPC container example.
- [Cloudflare Spectrum Docs: Route TCP or UDP traffic to a Worker (updated Dec 16, 2026)](https://developers.cloudflare.com/spectrum/how-to/route-traffic-to-a-worker/) — verified Pro/Business 1-TCP + 1-UDP per-zone limits, single-port constraint, `origin_worker_id` Worker tag requirement, no `socket.startTls()`, Spectrum Enterprise `tls: "flexible"` + `edge_alpn_protocols: ["h2"]`, and 1,200-byte UDP MTU guidance.
