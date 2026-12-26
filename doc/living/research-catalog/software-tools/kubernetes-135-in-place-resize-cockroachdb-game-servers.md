---
slug: kubernetes-135-in-place-resize-cockroachdb-game-servers
title: "Applying Kubernetes 1.35 In-Place Pod Resize & CPU Startup Boost to Databases & Arcade Servers"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-135-in-place-pod-resize-ga-stateful-workloads-2026.md
  - ../crosscutting/latency-ladder.md
  - authzed-spicedb-zanzibar-zedtokens-new-enemy-and-mcp-authz-2026.md
---

# Applying Kubernetes `1.35` In-Place Pod Resize & CPU Startup Boost to Databases & Arcade Servers

## Executive Summary

**Kubernetes `v1.35` ("Timbernetes", Dec 17–19, 2025)** graduated **In-Place Pod Resize** to **GA**, lifting the restriction on memory limit decreases and introducing prioritized deferred resizes (`PriorityClass` → `QoS` → wait time). Paired with **Vertical Pod Autoscaler (VPA) `InPlaceOrRecreate` mode (Beta)** and **CPU Startup Boost (`AEP-7862`)**, `Fleet` can vertically scale stateful databases (CockroachDB, SpiceDB) and variable-player-count ROC Arcade game servers without evicting pods, flushing caches, replaying WALs, or dropping active player sockets.

**Recommendation for `Fleet`**: Enable `resizePolicy` with `restartPolicy: NotRequired` for CPU on all CockroachDB, SpiceDB, and ROC Arcade pods immediately (safe for CPU Startup Boost and live load scaling). For **memory**, allow live **upscaling** via VPA `InPlaceOrRecreate`, but **gate memory downscaling behind conservative headroom buffers (`>= 25%–30%` above P99 working set)**—or disable automatic memory shrink on CockroachDB—because Kubelet's `v1.35` memory-shrink safety check is **best-effort in userspace** and not yet atomic inside the container runtime.

---

## Architecture, Resize Semantics & Operational Policies

### How `v1.35` In-Place Resize Works

- **Desired vs. Actual Split**: `spec.containers[*].resources` holds **desired** CPU/memory (patched via the `pods/resize` subresource), while `status.containerStatuses[*].resources` reports the **actual** cgroupv2 allocation currently enforced on the running container.
- **Deferred Resize Priority**: When a node lacks immediate unallocated capacity, Kubelet defers the resize and retries in strict priority order: **`PriorityClass` → `QoS` class (`Guaranteed` > `Burstable` > `BestEffort`) → longest-deferred duration**.
- **Container-Level vs. Pod-Level**: GA covers container-level resources (`spec.containers[*].resources`); Pod-Level Resources in-place resize remains **Alpha** behind a feature gate in `v1.35` and is not yet supported by VPA.

### Key Question 1: Safe Memory Downscale Headroom (CockroachDB, SpiceDB & Arcade Servers)

In Kubernetes `v1.35`, Kubelet checks whether a container's current memory usage is below the new desired `memory.limit` before writing the lower cgroupv2 `memory.max`. However, because this check executes in userspace rather than atomically inside `runc`/`crun`, a sudden memory allocation spike between Kubelet's check and the cgroup write can still trigger a **kernel OOM-kill**.

| Workload Class                  | CPU Resize Policy                                        | Memory Upscale Policy                                     | Memory Downscale Policy & Minimum Free-Memory Buffer                                                                                                                                                                           |
| :------------------------------ | :------------------------------------------------------- | :-------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CockroachDB (`StatefulSet`)** | `NotRequired` (live scale + Startup Boost)               | `NotRequired` (live upscale; avoid WAL/cache restart tax) | **Avoid automatic shrink** or require `>= 30%` headroom above `max(cache + sql-mem + P99 RSS)` and `minAllowed` floor; CockroachDB's `--cache` and `--max-sql-memory` flags are fixed at process boot unless dynamically tuned |
| **SpiceDB (`Deployment`)**      | `NotRequired` (live scale + Startup Boost)               | `NotRequired` (live upscale for dispatch cache growth)    | Allow conservative shrink only with **`>= 25%` headroom** above P99 RSS + Go `GOMEMLIMIT` set to `85%` of container memory limit so Go GC reclaims heap before cgroup shrink                                                   |
| **ROC Arcade Game Servers**     | `NotRequired` (burst CPU on lobby fill & rollback ticks) | `NotRequired` (live upscale for extra rooms)              | Allow shrink only **between matches / idle drain** with `>= 20%` headroom; never shrink memory mid-match during 60 Hz rollback netplay                                                                                         |

### Key Question 2: VPA Integration (`InPlaceOrRecreate`) & CPU Startup Boost (`AEP-7862`)

1. **VPA Update Modes on `v1.35+`**:
   - `Off`: Audit-only recommendations (required first phase for every new `Fleet` service).
   - `Initial`: Applies recommendations only at Pod creation time.
   - `Recreate`: Legacy evict-and-recreate (`Auto` mode is now deprecated and acts only as an alias for `Recreate`).
   - **`InPlaceOrRecreate` (Beta, Recommended for `v1.35+`)**: Patches `pods/resize` in-place first; falls back to Pod eviction/recreation (respecting `PodDisruptionBudget`) only if the node lacks capacity or a container requires restart.
2. **VPA Configuration Guardrails**:
   - Set explicit `minAllowed` and `maxAllowed` bounds and `controlledValues: RequestsAndLimits` so limits scale proportionally with requests.
   - **Never target the same CPU/memory metric with both VPA and HPA**—pair VPA (`InPlaceOrRecreate`) with HPA only when HPA scales on custom application metrics (e.g., active game lobbies or RPC queue depth).
   - Account for VPA's **8-day default historical window**, which can miss monthly or seasonal spikes; pair with Cluster Autoscaler or Karpenter so upscaled pods have node headroom when fallback recreation occurs.
3. **CPU Startup Boost (`AEP-4016` / `AEP-7862`)**:
   - Temporarily allocates elevated CPU requests/limits during container cold start (accelerating CockroachDB WAL recovery, SpiceDB schema/cache hydration, or JVM/JIT warmup), then smoothly resizes CPU down to steady-state limits in-place once `Ready` passes—cutting cold-start latency without permanently over-provisioning CPU.

---

## History & Evolution

- **2019–2025 (6+ Years from KEP-1287 to `v1.35` GA)**: In-Place Pod Resize entered Alpha in `v1.27`, Beta in `v1.33`, and reached **Stable (GA)** in **Kubernetes `v1.35` (Dec 19, 2025)** alongside memory-decrease support and prioritized deferred retries.
- **2026 Ecosystem Adoption**: VPA added `InPlaceOrRecreate` (Beta) and deprecated `Auto`, eliminating the "restart tax" that historically made VPA unusable for stateful databases and real-time game servers.

---

## Trade-Offs, Failure Modes & Performance Characteristics

| Failure Mode                               | Root Cause                                                                                                         | Mitigation                                                                                                                                        |
| :----------------------------------------- | :----------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| **TOCTOU OOM-Kill on Memory Shrink**       | Allocation spike between Kubelet userspace usage check and cgroupv2 `memory.max` write                             | Enforce `25%–30%` headroom buffer; set runtime soft limits (`GOMEMLIMIT` for Go/SpiceDB); disable auto-shrink on CockroachDB                      |
| **Kubelet–Scheduler Race & No Preemption** | Known `v1.35` kubelet-scheduler race conditions; high-priority deferred resizes cannot preempt lower-priority pods | Keep `15%–20%` unallocated node headroom on stateful `Fleet` nodes; assign higher `PriorityClass` to databases so they win deferred-resize queues |
| **Stale Process-Boot Memory Flags**        | CockroachDB `--cache` / `--max-sql-memory` computed once at boot do not shrink when cgroup shrinks                 | Only shrink CockroachDB via planned rolling restart; use in-place resize strictly for CPU and emergency memory _upscaling_                        |
| **VPA + HPA Thrashing**                    | Both controllers reacting to CPU utilization simultaneously                                                        | Restrict HPA to custom metrics (active rooms / RPS) while VPA manages container CPU/memory right-sizing                                           |

---

## Cross-Platform, Wasm & Android Implications

- **Linux cgroupv2 Nodes (`amd64` / `arm64`)**: Applies natively to Talos Linux and NixOS Kubernetes `v1.35+` nodes across both Threadripper `x86_64` and ARM64 homelab servers.
- **Wasm & Android**: No direct client-side impact, though ROC Arcade browser (`wasm32`) and Android clients benefit indirectly from zero-drop game-server vertical scaling during player surges.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Release Notes & Documentation)

- Kubernetes `v1.35` ("Timbernetes", Dec 17–19, 2025) graduated In-Place Pod Resize to GA via the `resize` subresource (`spec.containers[*].resources` desired vs. `status.containerStatuses[*].resources` actual), enabled memory limit decreases with a best-effort userspace Kubelet check, added prioritized deferred resizes (`PriorityClass` → `QoS` → duration), introduced Alpha Pod-Level Resource resize, and documented known kubelet-scheduler race conditions and lack of preemption ([Kubernetes Blog — In-Place Pod Resize GA](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).
- VPA's `InPlaceOrRecreate` mode (Beta) attempts in-place resize first and falls back to eviction/recreation if node capacity is insufficient; `Auto` mode is deprecated as an alias for `Recreate`; VPA uses an 8-day historical window by default, operates at container level only, and cannot share CPU/memory targets with HPA ([Kubernetes 1.35 VPA Guide](https://medium.com/@amit.sahastra/kubernetes-1-35-vpa-right-size-your-pods-without-restarts-1f6890da088b)).

### Vendor Claims

- Kubernetes release commentary positions In-Place Pod Resize GA + CPU Startup Boost (`AEP-7862`) as eliminating restart-induced cache flushes, WAL replays, and JIT warmup loss for stateful and latency-sensitive workloads ([Kubernetes Blog — In-Place Pod Resize GA](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)).

### Speculation & Open Engineering Questions

- **Atomic Runtime Memory-Shrink Check**: Moving the memory-usage check from Kubelet into the container runtime (`runc`/`crun`) is tracked as upstream follow-up work; until that lands, the `25%–30%` headroom rule for `Fleet` stateful pods should remain mandatory.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Fleet (Primary Target)**: Adopt `v1.35+` In-Place Pod Resize + VPA (`Off` → `Initial` → `InPlaceOrRecreate`) with CPU Startup Boost (`AEP-7862`) for CockroachDB, SpiceDB, and stateful relays, assigning high `PriorityClass` to databases and enforcing `25%–30%` memory downscale headroom.
- **Roc (ROC Arcade Servers)**: Scale game-server CPU in-place as lobbies fill without dropping active WebRTC/GGRS matches; defer memory downscaling to idle drain windows.
- **Launchpad**: Use CPU Startup Boost on build/preview workers to speed cold starts while shrinking idle CPU footprints.
- **`id` & Super**: Benefit from zero-downtime vertical scaling of backing SpiceDB/CockroachDB and relay pods without dropping active sync sessions.

---

## Bidirectional Cross-Links

- [Kubernetes `v1.35` (Dec 2025–2026): In-Place Pod Resize GA, Memory Limit Decreases & Stateful/Game-Server Scaling](kubernetes-135-in-place-pod-resize-ga-stateful-workloads-2026.md)
- [Cross-Cutting Latency Ladder](../crosscutting/latency-ladder.md)
- [AuthZed SpiceDB, Zanzibar ZedTokens, New-Enemy Mitigation & MCP AuthZ (2026)](authzed-spicedb-zanzibar-zedtokens-new-enemy-and-mcp-authz-2026.md)

## Primary Citations

- [Kubernetes Official Blog — Kubernetes `1.35`: In-Place Pod Resize Graduates to Stable (Dec 19, 2025)](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
- [Kubernetes `1.35` VPA Guide — `InPlaceOrRecreate`, `Auto` Deprecation & Memory-Shrink Caveats (Mar 3, 2026)](https://medium.com/@amit.sahastra/kubernetes-1-35-vpa-right-size-your-pods-without-restarts-1f6890da088b)
