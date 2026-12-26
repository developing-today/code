# Cloudflare Containers: `durable_object` Scheduling Policy, Native `ctx.container` API, Filesystem Snapshots & Dec 31, 2026 Legacy Class Sunset (2026)

- **Status:** Active Reference (Dec 2026)
- **Lane:** Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Sources:**
  - Cloudflare Blog (Sept 30, 2026) — [Cloudflare Containers, rebuilt to scale agent sandboxes](https://blog.cloudflare.com/faster-agent-sandboxes/)
  - Cloudflare Docs (Dec 8, 2026) — [Scheduling Policies](https://developers.cloudflare.com/containers/configuration/scheduling-policy/)
  - Cloudflare Docs (Dec 3, 2026) — [Migrate to the Durable Object Scheduling Policy](https://developers.cloudflare.com/containers/guides/migrate-to-durable-object-scheduling-policy/)
  - Cloudflare Docs (Dec 16, 2026) — [Lifecycle of a Container](https://developers.cloudflare.com/containers/concepts/architecture/)
  - Cloudflare Docs — [Durable Object Container API (`ctx.container`)](https://developers.cloudflare.com/containers/api/durable-object-container/)
  - Cloudflare Docs (Dec 11, 2026) — [Use Snapshots](https://developers.cloudflare.com/containers/guides/snapshots/) & [Containers Changelog (Dec 8, 2026)](https://developers.cloudflare.com/changelog/product/containers/)
  - Cloudflare Docs (Dec 7 & Dec 21, 2026) — [Pricing](https://developers.cloudflare.com/containers/platform/pricing/) & [Limits and Instance Types](https://developers.cloudflare.com/containers/platform/limits/)

## Executive Summary

Between September 30 and December 21, 2026, Cloudflare rearchitected **Cloudflare Containers** from an application-deployment model (`default` scheduling policy, now deprecated) into a request-time, Durable Object-driven sandbox primitive (`durable_object` scheduling policy, public beta) exposed natively via `this.ctx.container`.

Three immediate operational changes matter for `launchpad`, `fleet`, `id`, and agentic sandboxes:

1. **Legacy `Container` and `Sandbox` Base Classes Freeze on December 31, 2026:** Existing deployments continue running after Dec 31, 2026, but receive no updates; all new capabilities (`durable_object` scheduling, 6x faster startup, runtime image/instance selection, native `exec()`, outbound HTTP interception, filesystem snapshots, and keyless `cf containers ssh`) are **native `ctx.container`-only**.
2. **6.2x Faster Cold-Start TTI & Immutable Filesystem Snapshots:** On ComputeSDK's independent Burst TTI Benchmark (100 concurrent sandboxes), median startup dropped from **4.049 s to 648 ms** (p95: 5.839 s → 910 ms; p99: 6.717 s → 1,129 ms), while Cloudflare's preliminary burst test launched **100,000 containers in 5.387 s** across six locations. Native filesystem snapshots (up to **20 GB**, **30-day** retention from creation or last restore, free during public beta) enable pause/resume workspaces and forked eval runs.
3. **Immutable Scheduling Policy & Zero-Snapshot Migration Cutover:** An existing Container application **cannot** switch in place from `default` to `durable_object`. Migration requires creating a replacement Container application with a new Durable Object class/namespace and moving external container images (Docker Hub, ECR, GAR) into the Cloudflare managed registry.

---

## Architecture & Control-Plane Shift

### From Application-Level Rollouts (`default`) to Request-Time Code (`durable_object`)

Under the deprecated `default` policy, each `(image, instance_type)` tuple required its own Container application, Durable Object namespace, and `wrangler deploy`, and image updates triggered platform-managed fleet rollouts that could interrupt in-flight agent tasks.

Under `durable_object` (`schedulingPolicy: "durable-object"` in `cloudflare.config.ts` / `scheduling_policy: "durable_object"` in `wrangler.jsonc`):

- **Runtime Image & Compute Selection:** Multiple named images are declared once (`images: { node: ..., python: ... }`) and exposed as immutable references on `this.ctx.container.images.<name>`, or omitted altogether by booting Cloudflare's pre-distributed system image `cloudflare/debian-trixie` (Debian Trixie Slim + Node.js 24.20.0 LTS).
- **Code-Driven Rollouts:** A running Container keeps its image until Durable Object code stops it (`signal()`, `destroy()`, or `setInactivityTimeout()`). Canary rollouts (e.g., hashing `this.ctx.id`), workspace pinning (`ctx.storage.get("pinned-image")`), and checkpoint migrations live directly in Durable Object TypeScript.
- **Local-First Placement & Pre-Warmed VM Pools:** Demand starts at the Durable Object rather than a global control plane; the runtime searches the same host first (then same location), prefers hosts already caching the image/snapshot locally, and restores a prepared unassigned VM instead of cold-booting a VM from scratch.
- **Explicit Durable Object Controller ("Decoupling the Brain from the Hands"):** Every Container is a compute extension of its Durable Object. The Durable Object stays awake or hibernates on WebSockets/alarms/SQLite storage while the Linux Container sleeps (paying zero compute when idle), and can program the Container's security boundary via Outbound Request Handlers (`interceptAllOutboundHttp()` or per-host/IP intercepts, up to 64 hostname targets or 128 IP/CIDR targets).

### Native `ctx.container` API & Dec 2026 CLI Additions

- **`start(options)`:** Required for `durable_object`. Accepts `image` (or `containerSnapshot`, mutually exclusive), `instance` (`"lite"`, `"basic"`, `"standard-1"` through `"standard-4"`, or custom `{ vcpu, memoryMib, diskMb }`), `enableInternet` (defaults to `false`), `entrypoint`, `env` (up to 16,000 UTF-8 bytes per variable), and up to 10 `labels`.
- **Lifecycle Hooks:** `ctx.container.running` becomes `true` _before_ the container process accepts traffic—Durable Objects must still check port readiness. `monitor()` resolves on exit code `0` and rejects with an `Error` carrying `exitCode` on non-zero exit.
- **Dec 8, 2026 CLI & API Additions ([Containers Changelog](https://developers.cloudflare.com/changelog/product/containers/)):**
  - **Snapshot Management:** `cf containers snapshots list/delete` and REST `/accounts/$ACCOUNT_ID/containers/snapshots` endpoints (previously, snapshots could only be tracked in DO state and left to expire).
  - **Keyless SSH:** `cf containers ssh <INSTANCE_ID>` and `wrangler containers ssh` open interactive terminals or run remote commands (`-- ls /`) on `durable_object` Containers without OpenSSH or `authorized_keys` (jurisdictional Containers, `default` policy Containers, port forwarding, and SFTP still require OpenSSH).
- **Ecosystem Layering:** **Sandbox SDK 1.0** is now a utility library composed inside a `DurableObject` subclass (not a base class), while **`@cloudflare/computer`** layers Dynamic Workers + Containers with a synchronized filesystem.

---

## Instance Types, Pricing & Benchmarks

### Startup Latency Benchmarks

_Note: ComputeSDK Burst TTI is an independent third-party benchmark (100 concurrent sandboxes, client-observed TTI); the 100k burst figure is Cloudflare's own preliminary vendor test._

| Metric                      | Previous (`default`) | New (`durable_object`)                  | Speedup     | Attribution                          |
| :-------------------------- | :------------------- | :-------------------------------------- | :---------- | :----------------------------------- |
| Median TTI (100 concurrent) | 4.049 s              | 648 ms                                  | 6.2x faster | ComputeSDK Burst TTI (independent)   |
| p95 TTI (100 concurrent)    | 5.839 s              | 910 ms                                  | 6.4x faster | ComputeSDK Burst TTI (independent)   |
| p99 TTI (100 concurrent)    | 6.717 s              | 1,129 ms                                | 5.9x faster | ComputeSDK Burst TTI (independent)   |
| Account burst scale         | —                    | 100,000 starts in 5.387 s (6 locations) | —           | Cloudflare preliminary internal test |

### Instance Sizing & Billing (Workers Paid Plan — \$5/month base, Dec 7, 2026)

Billed in **10 ms increments** while active; stops automatically when the Container sleeps:

| Instance Type      | vCPU | Memory  | Disk  |
| :----------------- | :--- | :------ | :---- |
| `lite` _(default)_ | 1/16 | 256 MiB | 2 GB  |
| `basic`            | 1/4  | 1 GiB   | 4 GB  |
| `standard-1`       | 1/2  | 4 GiB   | 8 GB  |
| `standard-2`       | 1    | 6 GiB   | 12 GB |
| `standard-3`       | 2    | 8 GiB   | 16 GB |
| `standard-4`       | 4    | 12 GiB  | 20 GB |

- **Included Monthly Allotments + Overage:** 25 GiB-hours memory (+\$0.0000025/GiB-sec), 375 vCPU-minutes (+\$0.000020/vCPU-sec), 200 GB-hours disk (+\$0.00000007/GB-sec).
- **Network Egress:** \$0.025/GB in North America & Europe (1 TB included), \$0.05/GB in Oceania/Korea/Taiwan (500 GB included), \$0.04/GB elsewhere (500 GB included). **Gotcha:** Egress from a Container to an **R2 bucket is billed at standard egress rates** (unlike zero-egress Worker-to-R2 bindings).
- **Double Metering & Observability:** Every Container incurs Workers + Durable Object billing on top of Container compute, and since **Dec 1, 2026**, Container logs bill under Cloudflare's unified Observability pricing.

---

## Failure Modes, Caveats & Operational Gotchas

1. **Filesystem-Only Snapshots & Image Coupling:** Snapshots capture disk state only (not RAM or live processes), are capped at **20 GB**, expire **30 days** after creation or last restore, and are **non-portable across image versions**. Parent snapshots cannot be deleted while child snapshots exist (`409 Conflict` with `SNAPSHOT_HAS_CHILDREN`) or while restoring (`SNAPSHOT_IN_USE`).
2. **`exec()` Environment Variable Gap:** In production, environment variables passed to `ctx.container.start({ env })` are **not** inherited by processes launched via `ctx.container.exec()`, except `PATH`.
3. **Inactivity Timeout Reset on DO Restart:** `setInactivityTimeout()` is ephemeral per Durable Object activation; after a Worker deploy or DO eviction/restart, the DO starts without an inactivity timeout unless re-applied in the constructor when `ctx.container.running` is `true`.
4. **Outbound Intercept Mutability:** Intercepts cannot be removed while a Container runs (only replaced in place without dropping open connections). Dynamic allowlists require registering `interceptAllOutboundHttp()` or `*` up front and gating in DO code.
5. **Non-In-Place Policy Migration & Registry Lock-In:** Switching from `default` to `durable_object` requires a brand-new Durable Object class/namespace (old and replacement apps cannot share a DO namespace), manual data transfer (no snapshots on `default`), and pushing external Docker Hub/ECR/GAR images into Cloudflare's managed registry.

---

## Concrete Relevance to `developing-today/code`

- **`launchpad` & Ephemeral Agent/Preview Sandboxes:** Use `durable_object` scheduling from day one (`cloudflare.config.ts` with `cf` CLI) and **skip the legacy `Container` / `Sandbox` base classes** entirely. Pair Durable Object SQLite state + Outbound Request Handlers (`interceptAllOutboundHttp()`) to inject short-lived credentials outside the Linux guest (preventing prompt-injection secret exfiltration).
- **Nix Binary Cache & Artifact Egress Trap:** Because Container-to-R2 traffic is billed as Container egress (\$0.025/GB in NA/EU after 1 TB), route heavy R2 reads/writes (e.g., Nix NAR fetches or build caches) through the parent Worker/Durable Object binding or outbound HTTP proxy rather than hitting R2 public/S3 endpoints directly from inside the Container.
- **Homelab vs. Edge Boundary (`fleet` / Talos Linux):** Keep long-running, stateful, GPU, or high-RAM (>12 GiB) workloads on our Talos Linux + LINSTOR/DRBD homelab cluster, and reserve Cloudflare Containers for bursty, short-lived, globally routed sandboxes and parallel evaluation forks where 648 ms TTI and zero-idle billing beat dedicated VM overhead.

---

## Related Research Catalog Entries

- [Cloudflare Dec 2026 `workerd` S3, Durable Objects Clustering & Inbound UDP Workers](./cloudflare-dec-2026-workerd-s3-durable-objects-clustering-and-inbound-udp-workers-2026.md)
- [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
- [Cloudflare Basin Pipelines GA, Iceberg Sinks & `cf` CLI `cloudflare.config.ts` (2026)](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
- [Cloudflare Workers VPC, Hyperdrive & D1 Sessions Consistency (2026)](./cloudflare-workers-vpc-hyperdrive-and-d1-sessions-consistency-2026.md)
- [Agent Substrate: gVisor Sysctls & Omni Template for Homelab (Starter)](./agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter.md)
