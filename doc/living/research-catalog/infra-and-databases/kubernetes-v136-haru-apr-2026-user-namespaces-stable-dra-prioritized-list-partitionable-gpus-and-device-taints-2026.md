---
slug: kubernetes-v136-haru-apr-2026-user-namespaces-stable-dra-prioritized-list-partitionable-gpus-and-device-taints-2026
title: "Kubernetes v1.36 ('Haru', Apr 22, 2026): Stable Pod User Namespaces, Stable DRA Prioritized List, Beta Partitionable Devices (MIG), Device Taints, Binding Conditions & PodGroup Claims"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet.md
  - talos-linux-v112-to-v114-and-v115-alpha-2026-sandboxd-image-factory-only-installers-lockdown-integrity-and-omni-version-floor-2026.md
---

# `Kubernetes v1.36` ("Haru", Apr 22, 2026): Stable Pod User Namespaces, Stable `DRA` Prioritized List, Beta Partitionable Devices (MIG), Device Taints, Binding Conditions & `PodGroup` Claims

## Summary

Released on **April 22, 2026** with **70 enhancements** (`18` Stable, `25` Beta, `25` Alpha), **`Kubernetes v1.36` ("Haru")** delivered two major milestones for secure multi-tenant and GPU-accelerated clusters: **Pod User Namespaces** and **External Signing of Service Account Tokens** graduated to **Stable**, while **Dynamic Resource Allocation (`DRA`)** stabilized **Prioritized List** fallback scheduling (`"H100 else fallback to A100"`) and promoted **Partitionable Devices (MIG)**, **Device Taints**, **Binding Conditions**, **Resource Health Status**, and **Extended Resource Bridging** to **Beta**—plus Alpha **`PodGroup` shared `ResourceClaim`s**.

## Architecture & Evolution

- **Security Graduations to Stable (`v1.36`)**:
  - **Pod User Namespaces (Stable)**: Isolates container root UIDs from host UID `0`, slashing container-escape blast radius on bare-metal and multi-tenant clusters.
  - **External Signing of Service Account Tokens (Stable)**: Enables HSM/KMS-backed SA token signing without exposing raw signing keys on API servers.
- **`DRA` Maturity Wave (`v1.36`, May 7, 2026 DRA Update)**:
  - **Prioritized List (Stable)**: Express ordered hardware fallbacks directly in `ResourceClaim` specs so heterogeneous GPU pools stay utilized.
  - **Partitionable Devices (Beta)**: Dynamically slices physical GPUs into Multi-Instance GPU (MIG) partitions based on workload claims.
  - **Device Taints & Tolerations (Beta)**: Quarantine faulty GPUs or reserve specific accelerators for dedicated teams/experiments without tainting the whole Node.
  - **Device Binding Conditions & Health Status (Beta)**: Delays Pod binding until attachable devices/FPGAs are ready and surfaces human-readable device health directly in Pod status.
  - **Extended Resource Bridge (Beta)** & **`PodGroup` `ResourceClaim`s (Alpha)**: Smooth migration from legacy `nvidia.com/gpu` requests and scalable multi-pod AI gang claims.

## Design Trade-Offs & Failure Modes

- **Driver Ecosystem Lag**: `DRA` Partitionable Devices and Device Health rely on vendor DRA drivers supporting `v1.36` beta APIs—verify NVIDIA/AMD DRA driver versions before disabling legacy device plugins.

## Cross-Platform, Wasm & Android Implications

- Runs natively on `Talos Linux v1.13+` / `v1.14+` across `x86_64` and `aarch64` bare-metal and cloud clusters.

## Concrete Relevance to `developing-today/code`

- **GPU Scheduling & Fault Isolation**: Apply **[`Kubernetes 1.36` `DRA` Partitionable GPUs, Device Taints & User Namespaces to `ComfyUI` and `Fleet`](k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Kubernetes v1.36` ("Haru", Apr 22, 2026; `70` enhancements: `18` Stable, `25` Beta, `25` Alpha), Stable Pod User Namespaces & External SA Token Signing, Stable `DRA` Prioritized List, Beta `DRA` Extended Resources / Partitionable Devices / Device Taints / Binding Conditions / Resource Health Status, and Alpha `PodGroup` `ResourceClaim` support are verified directly from `kubernetes.io/blog`.

## Primary Citations

- [Kubernetes Official Blog — `Kubernetes v1.36`: ハル (`Haru`, Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
- [Kubernetes Official Blog — `Kubernetes v1.36`: Next Era of `DRA` (Prioritized List Stable, Partitionable Devices & Taints Beta, May 7, 2026)](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
