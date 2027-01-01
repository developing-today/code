# Cloudflare Sandbox SDK (`@cloudflare/sandbox` 0.x -> 1.0, Dec 2026): Durable Object-Controlled Firecracker MicroVMs, `S3Mount` / `DirectoryBackup` SquashFS+OverlayFS, `2026-12-31` 0.x EOL, 671 ms Cold Starts & Launchpad/Fleet Architecture

- **Category**: Databases, AuthZ & Infra
- **Lane**: Research Library Lane 4 (`databases-authz-infra`)
- **Last Researched**: 2026-12-30
- **Next Refresh**: 2027-06-30
- **Primary Targets**: `Launchpad`, `Fleet`, `id`, `Super`, `Cloudflare/Nix`
- **Primary Sources & References**:
  - [Cloudflare Changelog — Sandbox SDK 1.0: Control Every Sandbox from Your Own Durable Object (Sep 30, 2026)](https://developers.cloudflare.com/changelog/post/2026-09-30-sandbox-sdk-1-0/)
  - [Cloudflare Changelog — Deprecating Sandbox SDK 0.x Features (Jun 9, 2026)](https://developers.cloudflare.com/changelog/post/2026-06-09-deprecating-sandbox-sdk-features/)
  - [Cloudflare Sandbox Docs — Mount Buckets & `ContainerProxy` (Dec 8, 2026)](https://developers.cloudflare.com/sandbox/sdk/guides/mount-buckets/)
  - [Cloudflare Sandbox Docs — `createBackup()` / R2 SquashFS Backups (Dec 8, 2026)](https://developers.cloudflare.com/sandbox/sdk/api/backups/) & [Directory Backups Concept (Dec 8, 2026)](https://developers.cloudflare.com/sandbox/sdk/concepts/backup-restore/)
  - [Cloudflare Sandbox Docs — Expose Services & Ports (`wsConnect`, Dec 8–20, 2026)](https://developers.cloudflare.com/sandbox/sdk/api/ports/)
  - [Cloudflare Labs — Learn Cloudflare Sandbox SDK](https://labs.cloudflare.dev/sandbox-sdk)
  - [boat.dev — Cloudflare Sandbox vs. CodeSandbox SDK (ComputeSDK Nov 6, 2026 benchmarks & Sep 2026 pricing)](https://boat.dev/compare/cloudflare-sandbox-vs-codesandbox-sdk)
- **Related Catalog Articles**:
  - [Cloudflare Containers Durable Object API, Sandboxes 1.0 & Workers VPC Mesh Networks](./cloudflare-containers-durable-object-api-sandboxes-10-and-workers-vpc-mesh-networks-for-fleet-and-homelab-2026.md)
  - [Cloudflare Containers `ctx.container`, Durable Object Scheduling, Snapshots & Dec 2026 Legacy Sunset](./cloudflare-containers-ctx-container-durable-object-scheduling-snapshots-and-dec-2026-legacy-sunset-2026.md)
  - [Cloudflare `cf` CLI, Dynamic Workers, Durable Object Facets & Containers (2026)](./cloudflare-cf-cli-dynamic-workers-durable-object-facets-and-containers-2026.md)
  - [Cloudflare R2 (2025–2027) Pricing Shift, 100 Gbps Bandwidth & Nix Cache Economics](./cloudflare-r2-2025-2026-2027-pricing-shift-100gbps-bandwidth-local-uploads-data-catalog-billing-and-nix-cache-economics-for-fleet-and-atlas-2026.md)
  - [Cloudflare Artifacts GA (Dec 2026): Durable Objects Git, 40M Repos & Shallow Fork](./cloudflare-artifacts-ga-dec-2026-durable-objects-git-40m-repos-gitty-js-repo-scoped-tokens-shallow-fork-and-pricing-for-fleet-and-launchpad-2026.md)
  - [Firecracker v1.14–v1.17 & Cloud Hypervisor v5.1–v5.5 vs. gVisor and Kata](./firecracker-v114-to-v117-and-cloud-hypervisor-v51-to-v55-2025-2026-rust-vmm-vfio-sev-snp-uffd-snapshots-uaf-cves-and-vs-gvisor-kata-for-fleet-talos-and-homelab-2026.md)
  - [Cloudflare Workers KV Instant/Quicksilver & Cache API vs. D1, R2, and Valkey](./cloudflare-workers-kv-instant-quicksilver-and-cache-api-tiered-cache-reserve-2025-2026-pricing-compat-flags-and-vs-d1-r2-and-valkey-for-launchpad-2026.md)

---

## 1. Executive Summary

**Cloudflare Sandbox SDK (`@cloudflare/sandbox`)** provides isolated Linux code-execution environments directly from Cloudflare Workers by orchestrating the stack **`Worker -> Durable Object -> Cloudflare Container (Firecracker microVM)`**. Between June and December 2026, Cloudflare completed the transition from the experimental `0.x` API to **`@cloudflare/sandbox` 1.0** (released **September 30, 2026**; [changelog](https://developers.cloudflare.com/changelog/post/2026-09-30-sandbox-sdk-1-0/)), with **`0.x` bug and security fixes ending on December 31, 2026**.

Whereas our sibling articles cover the underlying `ctx.container` scheduling model and Workers VPC mesh, this deep dive focuses on the **Sandbox SDK 1.0 execution & security model**: controlling sandboxes from your own Durable Object (dynamic image/size selection without restarting running sandboxes on deploy), **credential-free egress signing** (`S3Mount` / `ContainerProxy` so R2/S3 credentials never enter the untrusted guest), **R2 SquashFS + FUSE OverlayFS directory backups (`DirectoryBackup`)**, **0.x deprecations** (RPC transport, removal of default sessions and VNC desktop, Cloudflare Tunnel over `exposePort`), **ComputeSDK's 671 ms cold-start benchmark**, and concrete design decisions for **`Launchpad`** (ephemeral AI/PR preview sandboxes) and **`Fleet`** (when to run Cloudflare Sandbox vs. Dynamic Workers vs. self-hosted Firecracker on Talos).

---

## 2. Architecture & Sandbox SDK 1.0 Design (Sep–Dec 2026)

### 2.1 Execution & Isolation Stack

- **Control Plane (`Worker -> Durable Object`)**: In Sandbox SDK 1.0, your own Durable Object class owns the sandbox lifecycle. One Durable Object class can start sandboxes with **different container images and instance sizes dynamically** (up to **4 vCPU, 12 GiB RAM, 20 GB ephemeral disk**), and **deploying new Worker code does not restart already-running sandboxes** ([Sep 30, 2026 changelog](https://developers.cloudflare.com/changelog/post/2026-09-30-sandbox-sdk-1-0/); [boat.dev specs](https://boat.dev/compare/cloudflare-sandbox-vs-codesandbox-sdk)). You can co-locate an AI agent loop inside the same Durable Object and expose only the exact RPC methods callers need.
- **Data Plane (`Firecracker MicroVM`)**: Each container runs inside its own **Firecracker microVM** with an isolated Linux kernel and network stack, waking on demand and sleeping to zero compute cost on inactivity. Unlike memory-hibernating VM sandboxes (e.g., CodeSandbox SDK), a sleeping Cloudflare Sandbox **does not retain RAM or local disk** — it boots fresh on wake and rehydrates state via **Snapshots (public beta)**, **`DirectoryBackup`**, or **`S3Mount`**.
- **Transport Cutover (`RPC` Default)**: In April–June 2026, Cloudflare replaced the legacy HTTP and WebSocket container-to-Worker transports with the **RPC transport** (`SANDBOX_TRANSPORT=rpc`), deprecating HTTP/WebSocket transports and making streaming the default for `exec`, `readFile`, and `writeFile` ([Jun 9, 2026 changelog](https://developers.cloudflare.com/changelog/post/2026-06-09-deprecating-sandbox-sdk-features/)).

### 2.2 Storage & Credential-Boundary Primitives

Cloudflare Sandbox 1.0 splits persistence into three distinct primitives with sharply different semantics ([Mount Buckets](https://developers.cloudflare.com/sandbox/sdk/guides/mount-buckets/), [Backups API](https://developers.cloudflare.com/sandbox/sdk/api/backups/), [Directory Backups](https://developers.cloudflare.com/sandbox/sdk/concepts/backup-restore/), all updated Dec 8, 2026):

| Primitive                                                | Mechanism                                                                                                                                                                                             | Credential Boundary                                                                                                    | Best Fit & Gotchas                                                                                                                                                                                                                                    |
| :------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Snapshots (Public Beta)**                              | Full sandbox filesystem snapshot & restore into the same or a new sandbox                                                                                                                             | Managed by Durable Object / Cloudflare platform                                                                        | Fast warm-start cloning of base workspaces; no memory hibernation                                                                                                                                                                                     |
| **`S3Mount` (`mountBucket`)**                            | FUSE mount of R2, S3, GCS, or Backblaze B2 into the sandbox filesystem                                                                                                                                | **Egress interception via `ContainerProxy`**: Worker signs every S3/R2 request so secrets **never enter the guest VM** | Shared multi-sandbox datasets (`/data`); avoid mounting directly over `/workspace` (production mount overlays and hides image files)                                                                                                                  |
| **`DirectoryBackup` (`createBackup` / `restoreBackup`)** | Runs `mksquashfs` -> uploads `backups/{id}/data.sqsh` + `meta.json` to R2 -> mounts read-only lower + writable upper via **FUSE `overlayfs`** in production (extracts with `unsquashfs` in local dev) | Presigned R2 URLs or `BACKUP_BUCKET` binding                                                                           | Persisting `/workspace`, `/home`, `/app`, `/tmp` across image upgrades; FUSE mount is lost on sleep (must re-restore); TTL (default `259,200`s / 3 days) is checked at restore time only (use R2 lifecycle rules to actually delete expired archives) |

### 2.3 Key 0.x -> 1.0 Breaking Changes (`0.x` EOL: `2026-12-31`)

1. **Default Sessions Removed**: In `0.x`, `exec()` preserved shell state (`cd`, env vars) across calls via an implicit default session, which caused subtle state-leakage bugs in agentic loops. `0.10.3` added `enableDefaultSession: false`; 1.0 requires explicit `createSession()` when persistent shell state is desired.
2. **Built-in Desktop (VNC/noVNC) Removed (`0.10.2`)**: Low adoption; build GUI automation as a custom container image/extension instead.
3. **`exposePort()` -> Cloudflare Tunnel & Custom-Hostname Previews**: `exposePort()` struggled with `workers.dev` wildcard DNS limitations; 1.0 favors Cloudflare Tunnel / Worker-fronted custom hostnames with Worker-injected auth (`wsConnect()` for authenticated WebSockets).
4. **One-Way Class Migration**: Migrating an existing `0.x` Durable Object class to the `1.0` policy is **one-way** — rehearse in staging before cutting over production classes ([Sep 30, 2026 changelog](https://developers.cloudflare.com/changelog/post/2026-09-30-sandbox-sdk-1-0/)).

---

## 3. Benchmarks, Concurrency & Pricing Economics

_Evidence classification_: Cold-start timing and scenario pricing below come from third-party benchmarks (**ComputeSDK**, Nov 6, 2026) and pricing analyses (**boat.dev**, checked Sep 28, 2026).

| Metric / Scenario                                                | **Cloudflare Sandbox (1.0)**                                                    | **CodeSandbox SDK (Deprecated -> `together-sandbox`)**        | Notes                                                                             |
| :--------------------------------------------------------------- | :------------------------------------------------------------------------------ | :------------------------------------------------------------ | :-------------------------------------------------------------------------------- |
| **Median Cold Start (100 concurrent, ComputeSDK Nov 6, 2026)**   | **671 ms**                                                                      | 11.76 s                                                       | Different underlying hardware/regions; Cloudflare boots fresh Firecracker VM      |
| **Max Instance Size**                                            | **4 vCPU / 12 GiB RAM / 20 GB disk**                                            | 2–16 vCPU self-serve (up to 64 vCPU / 128 GiB Enterprise)     | Cloudflare targets lightweight/medium burst workloads, not heavy builds           |
| **Concurrency on Base Paid Plan**                                | Fits **300 concurrent** `2 vCPU / 4 GB` sandboxes on Workers Paid (\$5/mo base) | Scale plan stops at 250 VMs (\$170/mo platform fee + credits) | Cloudflare bills per active usage; sleeping sandboxes cost \$0                    |
| **30,000 × 10-min User Sessions/mo (`2 vCPU / 4 GB`)**           | **~\$476/mo** (Workers Paid)                                                    | Higher (no sleep-to-zero without hibernation overhead)        | Ideal for spiky interactive previews / user REPLs                                 |
| **50 Parallel Agent Sessions (`4 vCPU / 8 GB`, 8 hr, 1,100/mo)** | **~\$1,660/mo** (Workers Paid)                                                  | ~\$1,236/mo+ depending on tier                                | For sustained 24/7 heavy compute, self-hosted Talos/Firecracker wins on unit cost |

---

## 4. Failure Modes & Security Boundaries

1. **No Memory Hibernation**: Any in-memory REPL state, running DB, or open socket is lost when a sandbox sleeps; apps must checkpoint state explicitly (`DirectoryBackup`, snapshots, or Durable Object SQLite) before idle timeout.
2. **Production vs. Local Dev FUSE Divergence**: `restoreBackup()` uses **FUSE `overlayfs`** (read-only squashfs lower + writable upper, subject to `EXDEV` cross-device rename semantics) in production, whereas `cf dev` / `wrangler dev` extracts via `unsquashfs` directly — masking overlayfs bugs until production unless tested against a real overlayfs container.
3. **Forgotten `ContainerProxy` Export**: Omitting `export { ContainerProxy } from "@cloudflare/sandbox"` silently breaks credential-proxied R2/S3 mounts (`R2 binding not found` / `S3FSMountError`).
4. **Unreclaimed R2 Backup Sprawl**: `DirectoryBackup` TTLs are enforced only at `restoreBackup()` time; without an **R2 lifecycle expiration rule** on `backups/`, stale `.sqsh` archives accumulate indefinitely.
5. **Untrusted Egress**: Because outbound HTTP/S3 calls can be intercepted per hostname in Worker code (1.0), _never_ pass raw API keys or R2 credentials as container `envVars` — terminate and sign all privileged calls inside the Worker/DO control plane.

---

## 5. Comparison: Cloudflare Sandbox 1.0 vs. Dynamic Workers vs. Self-Hosted Firecracker (Talos/Fleet)

| Dimension               | **Cloudflare Sandbox 1.0**                                                      | **Cloudflare Dynamic Workers**                   | **Self-Hosted Firecracker / Kata on Talos (`Fleet`)**                 |
| :---------------------- | :------------------------------------------------------------------------------ | :----------------------------------------------- | :-------------------------------------------------------------------- |
| **Isolation Boundary**  | Firecracker microVM (full Linux kernel + filesystem)                            | V8 isolate (JS/WASM only)                        | Firecracker / Cloud Hypervisor microVM on bare metal                  |
| **Cold Start**          | ~671 ms (ComputeSDK median @ 100 concurrent)                                    | Sub-10 ms                                        | ~125–300 ms (or <50 ms from local UFFD snapshot)                      |
| **Workloads**           | Arbitrary Linux binaries, Python/Rust/Roc/Nix tools, git repos, preview servers | Untrusted JS/TS/WASM calling known host bindings | Heavy builds (Rust/Zig/Nix >4 vCPU / >12 GiB RAM), GPUs, 24/7 runners |
| **Credential Security** | Worker-side egress interception + `S3Mount` signing                             | Capability bindings only (no raw sockets/fs)     | SPIFFE/SPIRE + Cilium egress policies + local LINSTOR/DRBD            |
| **Economics**           | Best for **spiky, multi-tenant, short-lived** sessions (sleeps to \$0)          | Cheapest for pure JS/WASM transforms             | Best for **sustained high-CPU/RAM** workloads (>4 vCPU, long builds)  |

---

## 6. Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Use Cloudflare Sandbox 1.0 (Not `0.x`) for `Launchpad` Ephemeral Previews & Agent Tools**:
   - Pair **Cloudflare Artifacts (Git over DO)** + **Cloudflare Sandbox 1.0** + **R2 `DirectoryBackup`** so `Launchpad` can spin up isolated, Worker-authenticated PR previews and AI code-execution sessions in ~671 ms with zero idle cost, while keeping all R2/GitHub/API credentials strictly inside the Durable Object control plane (`ContainerProxy` + per-hostname egress handler).
2. **Tiered Isolation Matrix (`Dynamic Workers` -> `Sandbox 1.0` -> `Fleet` Talos/Firecracker)**:
   - Route pure JS/WASM untrusted plugins to **Dynamic Workers** (<10 ms); route arbitrary Linux/Python/CLI agent tasks and live previews (<=4 vCPU / 12 GiB) to **Cloudflare Sandbox 1.0**; reserve **self-hosted `Fleet` Talos/Firecracker nodes** for heavy Rust/Roc/Zig/Nix compilations and sustained long-running jobs where Workers Paid hourly VM costs exceed bare-metal economics.
3. **Mandatory R2 Lifecycle & OverlayFS CI Check**:
   - Whenever `DirectoryBackup` is used in `Launchpad`, attach an explicit **R2 lifecycle expiration rule** on `backups/` matching the backup TTL and test atomic file renames against `overlayfs` (`EXDEV` handling) rather than relying solely on `wrangler dev`'s `unsquashfs` extraction.

---

## 7. Gaps & Open Questions for Next Refresh (2027-06-30)

- **Sandbox Snapshots GA & Fork Latency**: Track promotion of Sandbox 1.0 Snapshots from public beta to GA and benchmark warm-snapshot restore latency vs. `DirectoryBackup` squashfs+overlayfs.
- **CPU Performance Benchmarks**: Cloudflare Sandbox was absent from StarSling's Oct 3, 2026 V8 Web Tooling CPU benchmark; capture real single-thread and multi-thread build timings (e.g., `cargo check`, `roc check`, Python test suites) on 4 vCPU / 12 GiB instances.
- **Nix Store Mounting via `S3Mount`**: Test whether mounting a read-only R2-backed Nix binary cache or prebuilt squashfs `/nix/store` overlay via `DirectoryBackup` makes ephemeral `Launchpad` Nix dev-shells viable within the 20 GB disk cap.
