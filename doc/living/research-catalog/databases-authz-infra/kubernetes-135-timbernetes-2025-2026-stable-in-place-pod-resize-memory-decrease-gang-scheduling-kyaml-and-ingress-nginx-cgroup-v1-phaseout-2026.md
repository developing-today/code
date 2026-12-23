---
slug: kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026
title: 'Kubernetes 1.35 "Timbernetes" (Dec 2025 – 2026): Stable In-Place Pod Resize (Including Memory Limit Decreases), Priority-Ordered Deferred Resizes, Gang Scheduling & ingress-nginx/cgroup v1 Phase-Out'
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md
  - cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md
---

# `Kubernetes 1.35` "Timbernetes" (Dec 2025 – 2026): Stable In-Place Pod Resize (Including Memory Limit Decreases), Priority-Ordered Deferred Resizes, Gang Scheduling & `ingress-nginx`/`cgroup v1` Phase-Out

## Summary

**`Kubernetes 1.35` ("Timbernetes")** (December 2025, 60 enhancements) graduated **In-Place Pod Vertical Resize** to **Stable (GA)**—allowing live CPU and memory request/limit updates via the `resize` subresource **including memory limit decreases** without restarting stateful pods, game servers, or pre-warmed workers—while adding **AI gang scheduling**, **`KYAML`**, and phasing out legacy **`ingress-nginx`** and **`cgroup v1`**.

## Architecture & Key Capabilities

- **In-Place Pod Resize GA (`resize` Subresource)**:
  - Splits **desired resources** (`spec.containers[*].resources`, now mutable for CPU/memory) from **actual allocated resources** (`status.containerStatuses[*].resources`).
  - **Memory Limit Decreases Permitted**: Kubelet allows shrinking memory limits if current memory usage is below the new desired limit.
  - **Priority-Ordered Deferred Retries**: When a node lacks headroom, deferred resizes retry strictly by **`PriorityClass` -> `QoS` class -> oldest deferred first**, backed by new Kubelet metrics and Pod events.
  - **Pod-Level Resources (Alpha)**: In-place resize support for Pod-level resource pools landed behind an Alpha feature gate.
- **Cluster Modernization**:
  - Introduces **gang scheduling** for distributed AI workloads, specialized **`KYAML`** format, and formally phases out **`ingress-nginx`** (accelerating migration to `Gateway API`) and **`cgroup v1`** (requiring `cgroup v2` Linux nodes like `Talos Linux`).

## Design Trade-Offs & Failure Modes

- **Best-Effort Memory Shrink OOM Risk**: Kubernetes explicitly warns that Kubelet's usage-below-limit check before decreasing memory limits is **best-effort and not guaranteed**—a sudden allocation spike during shrink can still trigger an OOM-kill.
- **`ingress-nginx` Migration Debt**: Clusters still relying on `ingress-nginx` annotations need a planned cutover to `Gateway API` (`Envoy Gateway` / `Cilium`).

## Concrete Relevance to `developing-today/code`

- **Talos Homelab & `ROC Arcade` Game Servers**: Plan **[`Kubernetes 1.35+` in-place pod resizing for `ROC Arcade` / `Super` workers & `Gateway API` cutover on `Talos Linux`](kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Kubernetes 1.35` ("Timbernetes", Dec 2025), In-Place Pod Resize GA via `resize` subresource, mutable `spec.containers[*].resources` vs. `status.containerStatuses[*].resources`, memory limit decreases with best-effort OOM check, `PriorityClass` -> `QoS` -> duration-deferred retry ordering, Alpha Pod-Level Resources in-place resize, 60 enhancements, `KYAML`, gang scheduling, and `ingress-nginx`/`cgroup v1` phase-out are verified directly from `kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/` and `cncf.io`.

## Primary Citations

- [Kubernetes Blog — `Kubernetes 1.35`: In-Place Pod Resize Graduates to Stable (Dec 19, 2025)](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
- [CNCF — `Kubernetes 1.35` "Timbernetes" Vertical Scaling, Gang Scheduling, `KYAML` & `ingress-nginx`/`cgroup v1` Phase-Out (Dec 17, 2025)](https://www.cncf.io/news/2025/12/17/the-new-stack-kubernetes-1-35-timbernetes-introduces-vertical-scaling/)
