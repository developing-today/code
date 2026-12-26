# Agent Substrate gVisor Sysctls & Omni Template for Homelab

- **Slug**: `agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter`
- **Category**: Bare-Metal Kubernetes & Sandboxed Agent Runtimes
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [Sidero Omni Bare-Metal Infrastructure Providers & KubeCon NA 2026 Agent Substrate (gVisor Suspend/Resume) on Talos 1.14+](./sidero-omni-bare-metal-providers-and-agent-substrate-gvisor-on-talos-114-2026.md)
  - [Sidero Omni 1.14 to 1.15.1: FIPS, etcd CA Rotation, Host Pools & SideroLink PSK (2026)](./sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026.md)
  - [Talos Linux 1.15 Hypervisor, TPM Lock & Sidero Omni 1.15 (2026)](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

AI coding and tool-execution agents spend the vast majority of their lifecycle idle—waiting on LLM responses, webhooks, or human approvals—making a 1-pod-per-agent Kubernetes model prohibitively expensive in RAM. **Agent Substrate `v1.0.0`** (featured in the KubeCon NA 2026 keynote) solves this on bare-metal homelab hardware by executing each agent as an actor inside a **gVisor** sandbox, suspending idle actors to a full state snapshot (memory + mounted volume + root filesystem), and resuming them onto a warm Kubernetes `WorkerPool` in a fraction of a second ([Run Agent Substrate on Talos Linux and Omni — Nov 10, 2026](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)). Deploying it cleanly on a **3-node Talos Linux `1.14+` cluster managed by Sidero Omni `1.14+`** (covered by Omni's free Hobby tier) requires three non-obvious machine/control-plane patches in a single `omnictl` cluster template: enabling workload user namespaces for gVisor, enabling Proxy ARP/NDP with raised neighbor-table GC thresholds for dense sandbox networking, and overriding Omni's default SideroLink OIDC `issuerURL` on control-plane nodes so in-cluster `ate-api-server` token verification does not fail with `invalid bearer token`.

## Architecture, State Model & Lifecycle

1. **Actor-on-Warm-WorkerPool Model**:
   - Instead of scheduling a fresh Kubernetes Pod per agent turn, Agent Substrate maintains a Kubernetes `WorkerPool` of pre-started worker pods alongside `ate-api-server`, a controller, an ingress router, and an egress gateway, managed via the `kubectl-ate` CLI plugin (`v1.0.0`) ([Sidero Agent Substrate Guide](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)).
   - Active actors run inside isolated **gVisor** sandboxes with their own network namespaces routed through the host worker pod via Proxy ARP/NDP.
   - When idle, the controller checkpoints the actor's **RAM**, **mounted volume files**, and **rootfs files** into a snapshot and frees the worker slot; on the next request, any warm worker restores the snapshot in sub-second time.
2. **Omni `1.14+` Cluster Template & Manifest Sync**:
   - A single declarative Omni cluster template bundles Talos `1.14+` node patches, system extensions, and the self-contained Agent Substrate Kubernetes manifests (synced automatically via Omni manifest sync with one `omnictl` command).
   - On self-hosted Omni `1.14+` (Nov 24, 2026), `--trusted-roots-file` (`trustedRootsFile`) automatically injects internal CAs via `TrustedRootsConfig` from first boot (Talos `1.12+`), while per-machine upgrade progress and MD RAID/LVM/multipath disk health appear directly in `omnictl` and the UI ([What is new in Talos Omni 1.14](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)).

## Mandatory Talos `1.14+` & Omni Patches Reference

| Patch Name               | Scope                    | Exact Configuration                                                                                                                                               | Why It Is Mandatory on Talos + Omni                                                                                                                      |
| :----------------------- | :----------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gvisor-user-namespaces` | Cluster-wide (all nodes) | `user.max_user_namespaces: "11255"`                                                                                                                               | Talos disables workload user namespaces by default; gVisor requires them for sandbox isolation                                                           |
| `ate-sandbox-networking` | Cluster-wide (all nodes) | `net.ipv4.conf.all.proxy_arp: "1"`, `net.ipv6.conf.all.proxy_ndp: "1"`, `net.ipv4.neigh.default.gc_thresh1: "4096"`, `gc_thresh2: "16384"`, `gc_thresh3: "32768"` | Each sandbox gets its own netns routed through the worker pod; default ARP neighbor tables overflow under high sandbox density                           |
| `sa-issuer`              | `ControlPlane` only      | `apiVersion: v1alpha1`, `kind: KubeServiceAccountConfig`, `issuer.issuerURL: https://kubernetes.default.svc`                                                      | Omni defaults to its SideroLink OIDC address (unreachable from pods), causing `ate-api-server` to reject `kubectl ate` calls with `invalid bearer token` |

Note on Talos `v1.14` `SysctlConfig`: Talos `v1.14` supports the dedicated `SysctlConfig` runtime document, which merges with deprecated `v1alpha1` `machine.sysctls` patches and takes precedence on key conflicts ([Talos v1.14 `SysctlConfig` Docs](https://docs.siderolabs.com/talos/v1.14/reference/configuration/runtime/sysctlconfig)). When migrating homelab templates off `v1alpha1`, keep all five sysctl keys in one `SysctlConfig` document to avoid silent merge overrides.

## Validation Benchmark, Trade-Offs & Failure Modes

- **Three-Counter Suspend/Resume Validation**: Sidero's reference verification deploys a minimal `python:3.13-alpine` counter actor that increments three independent counters on every request: **(1) in-memory state**, **(2) a file on a mounted volume**, and **(3) a file on the root filesystem**. Triggering suspend and resuming onto a warm `WorkerPool` verifies that all three counters persist intact across snapshot/restore ([Sidero Agent Substrate Guide](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)).
- **Baseline Homelab Sizing**: Minimum supported topology is **3 Talos `1.14+` machines** (1 control plane + 2 workers). On a Threadripper homelab cluster, NVMe snapshot IOPS and local storage throughput directly govern resume p99 latency under bursty multi-agent wakeups.
- **Key Failure Modes**:
  1. **Control-Plane-Only `KubeServiceAccountConfig` Placement**: Applying `sa-issuer` cluster-wide instead of inside the `ControlPlane` patch block is rejected by Talos validation.
  2. **ARP Neighbor Exhaustion (`gc_thresh` Under-Provisioning)**: Leaving Linux defaults (`128`/`512`/`1024`) causes intermittent packet drops and `neighbor table overflow` kernel logs once dozens of concurrent sandboxes share a worker node.
  3. **gVisor Syscall Overhead & GPU Passthrough Limits**: gVisor's user-space Sentry kernel trades raw syscall/I/O throughput for strong isolation; CPU/shell/code-execution agents fit cleanly, while CUDA/GPU-accelerated inference or heavy FUSE workloads should remain on dedicated native or Kata/VM nodes rather than gVisor sandboxes.
  4. **Omni OIDC Issuer Side Effects**: Changing `KubeServiceAccountConfig` `issuerURL` to `https://kubernetes.default.svc` fixes in-cluster verifiers (`ate-api-server`, SPIRE, custom authZ) but means external cloud OIDC federation (e.g., AWS IRSA / GCP Workload Identity Federation expecting a public issuer) cannot use that cluster's default SA issuer without configuring multiple audiences/issuers.

## Cross-Platform, Wasm & Android Implications

- **Linux Bare-Metal / VM Host Runtime**: gVisor (`runsc`) and Talos `1.14+` sysctls apply strictly to Linux x86-64/ARM64 server/homelab hosts—not Android devices or browser Wasm.
- **Complementary Sandbox Tiering**: Pair **Wasm/WASI** for millisecond-scale untrusted plugin/Roc expression sandboxing inside `id`/`Launchpad` with **Agent Substrate gVisor actors** on Talos `Fleet` nodes whenever an AI agent needs a full Linux userspace (`git`, `python3`, `cargo`, `nix`, bash) with sub-second suspend/resume.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`Super` & `Fleet` (High-Density Coding & Tool Agents)**: Stand up a dedicated 3-node Talos `1.14+` / Omni cluster (free Hobby tier for homelab) using the three mandatory patches above to host `Super` and `Fleet` background agents on warm `WorkerPool` nodes—eliminating idle pod RAM waste while keeping full gVisor kernel isolation.
- **Reusable Talos/Omni Control-Plane Patch**: Adopt the `KubeServiceAccountConfig` (`issuerURL: https://kubernetes.default.svc`) pattern across any Omni-managed `Fleet` cluster running in-cluster ServiceAccount JWT verifiers (`ate-api-server`, Vault, SpiceDB/OIDC proxies) to prevent `invalid bearer token` outages.
- **`Launchpad` & `id` / `Roc` Ephemeral Sandboxes**: Use Agent Substrate actors as the backend execution tier for interactive `Launchpad` dev/agent sessions that need persistent rootfs + volume state across idle gaps, while keeping lightweight `id` sync and `Roc` deterministic transforms outside gVisor.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - Sidero Labs' November 10, 2026 guide documents running **Agent Substrate `v1.0.0`** (KubeCon NA 2026 keynote) on **3 Talos Linux `1.14+` machines** (1 control plane + 2 workers) via a single Omni cluster template + `kubectl-ate`, requiring `user.max_user_namespaces: "11255"`, `proxy_arp=1`, `proxy_ndp=1`, `gc_thresh1/2/3 = 4096/16384/32768`, and `ControlPlane` `KubeServiceAccountConfig` `issuerURL: https://kubernetes.default.svc`, plus the 3-counter `python:3.13-alpine` suspend/resume check and free Omni Hobby tier ([Sidero Agent Substrate Guide](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)).
  - Omni `1.14` (Nov 24, 2026) adds per-machine upgrade progress, `--trusted-roots-file` (`TrustedRootsConfig` from first boot on Talos `1.12+`), and MD RAID/LVM/multipath/disk-health views ([Sidero Omni 1.14 Blog](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)).
  - Talos `v1.14` `SysctlConfig` merges with deprecated `v1alpha1` `machine.sysctls` and takes precedence on key conflicts ([Talos v1.14 `SysctlConfig` Docs](https://docs.siderolabs.com/talos/v1.14/reference/configuration/runtime/sysctlconfig)).
- **Vendor Claims (Benchmark Locally)**:
  - "Fraction of a second" snapshot resume latency is vendor-reported on Sidero's reference counter workload; measure real p50/p99 resume latency on our Threadripper NVMe nodes with larger Rust/Python workspace rootfs snapshots before setting `Super`/`Fleet` SLA targets.
- **Speculation**:
  - Long-term snapshot storage scaling (e.g., S3/NVMe-oF shared snapshot tiers across multi-rack `Fleet` clusters beyond a 3-node homelab) will require explicit validation as Agent Substrate matures past `v1.0.0`.

## Primary Citations

- [Sidero Labs Blog — Run Agent Substrate on Your Own Hardware with Omni (Nov 10, 2026)](https://www.siderolabs.com/blog/run-agent-substrate-on-your-own-hardware-with-omni)
- [Sidero Labs Blog — What is New in Talos Omni 1.14 (Nov 24, 2026)](https://www.siderolabs.com/blog/what-is-new-in-talos-omni-1-14)
- [Talos Linux `v1.14` Docs — `SysctlConfig` Runtime Configuration Reference](https://docs.siderolabs.com/talos/v1.14/reference/configuration/runtime/sysctlconfig)
