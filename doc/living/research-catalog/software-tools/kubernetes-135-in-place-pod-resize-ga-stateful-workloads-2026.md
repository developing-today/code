---
slug: kubernetes-135-in-place-pod-resize-ga-stateful-workloads-2026
title: "Kubernetes v1.35 (Dec 2025–2026): In-Place Pod Resize GA, Memory Limit Decreases & Stateful/Game-Server Scaling"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - kubernetes-135-in-place-resize-cockroachdb-game-servers.md
  - ../crosscutting/latency-ladder.md
---

# Kubernetes `v1.35` (Dec 2025–2026): In-Place Pod Resize GA, Memory Limit Decreases & Stateful/Game-Server Scaling

## Summary

In **Kubernetes `v1.35`** (Dec 19, 2025), **In-Place Pod Resize** graduated to **Stable (GA)**—making container CPU and memory requests/limits mutable via the `resize` subresource without deleting and recreating running Pods. The GA release also lifted the ban on **decreasing memory limits**, added prioritized deferred resizes (`PriorityClass` -> `QoS` -> wait time), and unlocked non-disruptive vertical scaling for databases, game servers, and CPU Startup Boost (`AEP-7862`).

## Architecture & Evolution

- **Desired vs. Actual Resource Split**:
  - `spec.containers[*].resources` now represents **desired** CPU/memory (mutable via the `resize` subresource); `status.containerStatuses[*].resources` reports the **actual** active allocation on the running container.
- **What Graduated in `v1.35` GA**:
  - **Memory Limit Decreases Permitted**: Kubelet checks whether current memory usage is below the new desired limit before shrinking to reduce OOM-kill risk.
  - **Prioritized Deferred Resizes**: When a node lacks immediate capacity, deferred resize requests retry in strict order: `PriorityClass`, then `QoS` class, then longest-deferred first.
  - **Observability & Pod-Level Alpha**: Added dedicated Kubelet metrics and Pod events for resize transitions, plus alpha support for in-place resize of **Pod-Level Resources** behind a feature gate.

## Design Trade-Offs & Failure Modes

- **Best-Effort Memory Shrinkage (Not Guaranteed OOM-Free)**: Because Kubelet checks current memory usage in userspace rather than atomically inside the container runtime, a spike between check and cgroup write can still trigger an OOM-kill (moving the check into the container runtime is tracked as follow-up work).
- **Kubelet-Scheduler Race Conditions & No Preemption Yet**: Kubernetes `v1.35` documents known kubelet-scheduler race conditions under active remediation, and high-priority resizes cannot yet preempt lower-priority pods automatically.

## Cross-Platform, Wasm & Android Implications

- Applies to Linux cgroupv2 Kubernetes nodes (`amd64`/`arm64`), directly benefiting stateful clusters on Talos Linux or NixOS.

## Concrete Relevance to `developing-today/code`

- **Databases, Arcade Servers & Pre-Warmed Workers (`fleet`, ROC Arcade)**: Enables **[CPU Startup Boost (`AEP-7862`) and live vertical resizing](kubernetes-135-in-place-resize-cockroachdb-game-servers.md)** for CockroachDB/SpiceDB pods, game servers scaling with player count, and pre-warmed worker pools without dropping connections.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Kubernetes `v1.35` In-Place Pod Resize GA (`2025-12-19`, beta in `v1.33`), `resize` subresource, desired (`spec`) vs. actual (`status`) split, memory limit decreases with best-effort Kubelet check, deferred-resize priority (`PriorityClass` -> `QoS` -> duration), Pod-Level Resources alpha, `AEP-4016` / `AEP-7862` CPU Startup Boost, and known kubelet-scheduler race / no-preemption caveats are verified from `kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/`.

## Primary Citations

- [Kubernetes Official Blog — Kubernetes `1.35`: In-Place Pod Resize Graduates to Stable (Dec 19, 2025)](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
