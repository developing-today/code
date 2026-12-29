---
slug: kubernetes-1-34-to-1-36-dra-in-place-resize-pod-certs-volume-groups-2026
title: "Kubernetes v1.34–v1.36 (2025–2026): DRA GA, In-Place Pod Resize GA, VolumeGroupSnapshot GA, Pod Certs & Breaking Removals"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - k8s-1-36-dra-in-place-resize-pod-certs-fleet.md
  - talos-linux-drbd-linstor-blockstor-cozystack-2026.md
---

# `Kubernetes v1.34`–`v1.36` (2025–2026): `DRA` GA, In-Place Pod Resize GA, `VolumeGroupSnapshot` GA, Pod Certs & Breaking Removals

## Summary

Across **`v1.34`** (Aug 2025), **`v1.35`** (Dec 2025), and **`v1.36`** (Apr 2026), Kubernetes graduated four game-changing primitives to **GA**—**Dynamic Resource Allocation (`DRA`)**, **In-Place Pod Vertical Resize**, **Fine-Grained Kubelet API AuthZ**, and **Crash-Consistent `VolumeGroupSnapshot`**—while introducing native **`PodCertificateRequest`** mTLS identity and executing breaking cleanups (**`cgroup v1`** removal, **`containerd 1.x`** EOL, **`ipvs`** deprecation for **`nftables`**, and **`gitRepo`** removal).

## Architecture & Evolution

- **`Kubernetes v1.34` (Aug 27, 2025)**:
  - **Core `DRA` GA (`resource.k8s.io/v1`, KEP #4381)**: Replaces rigid device plugins with `ResourceClaim`/`DeviceClass`/`ResourceSlice` + CEL filtering for sharing/partitioning GPUs, TPUs, and NICs.
  - **Projected ServiceAccount Tokens for Image Pulls (Beta, KEP #4412)** eliminating long-lived registry Secrets; **`KYAML`** (`kubectl -o kyaml`, KEP #5295) strict YAML subset preventing "Norway Bug" type coercion.
- **`Kubernetes v1.35` (Dec 17, 2025)**:
  - **In-Place Pod Resource Resize GA (`KEP #1287`)**: Mutates CPU/memory via the `resize` subresource without restarting Pods—now supporting best-effort **memory limit decreases** and prioritized deferred resizes (`PriorityClass` -> QoS -> age).
  - **`PodCertificateRequest` (Beta, KEP #4317)**: Kubelet natively mints/rotates workload mTLS certificates directly onto Pod filesystems with apiserver node-restriction enforcement—removing sidecars/bearer tokens.
  - **`PreferSameNode` / `PreferSameZone`** service routing GA (`KEP #3015`).
- **`Kubernetes v1.36` (Apr 22, 2026)**:
  - **Fine-Grained Kubelet API AuthZ GA (`KEP #2862`)** (eliminating overly broad `nodes/proxy` for monitoring), **`VolumeGroupSnapshot` GA (`KEP #3476`)** for crash-consistent multi-PVC database backups, mount-time **`SELinuxMount` GA (`KEP #1710`)**, **`allocatedResourcesStatus`** device health (Beta, KEP #4680), and **Workload Aware Scheduling / atomic `PodGroup`** (Alpha).

## Design Trade-Offs & Failure Modes

- **Hard Upgrade Gates (`v1.35`–`v1.36`)**:
  - **`cgroup v1` removed (`v1.35`, KEP #5573)**: Kubelet refuses to start on non-`cgroup v2` hosts.
  - **`containerd 1.x` EOL (`v1.35` last supported, KEP #4033)**: Must upgrade to `containerd 2.0+` before `v1.36+` (monitor `kubelet_cri_losing_support`).
  - **`kube-proxy` `ipvs` deprecated (`v1.35`, KEP #5495)** in favor of `nftables` (or Cilium eBPF kube-proxy replacement); **`service.spec.externalIPs` deprecated (`v1.36`, `CVE-2020-8554`, removal `v1.43`)**; **`gitRepo`** volume plugin permanently removed (`v1.36`).
- **Known In-Place Resize Caveats**: Memory-limit decreases are best-effort OOM-checked, and known **kubelet-scheduler race conditions** remain under active upstream refinement.

## Cross-Platform, Wasm & Android Implications

- Linux control-plane/worker orchestration (`amd64`/`arm64`), with `DRA` and `PodGroup` directly powering GPU/AI and distributed database clusters.

## Concrete Relevance to `developing-today/code`

- **Homelab & Production Clusters (`fleet`, `super`, `Talos Linux`)**: Plan **[`v1.35`–`v1.36` adoption (`DRA`, In-Place Resize, `PodCertificateRequest`, `VolumeGroupSnapshot`)](k8s-1-36-dra-in-place-resize-pod-certs-fleet.md)** while auditing `containerd 2.0+`, `nftables`/Cilium, and `externalIPs` before upgrading.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: All KEP numbers, release dates (`v1.34` Aug 27, 2025; `v1.35` Dec 17, 2025; `v1.36` Apr 22, 2026), graduation stages (`DRA` GA, In-Place Pod Resize GA + memory decrease + kubelet-scheduler race caveat, `PodCertificateRequest` Beta, `FineGrainedAuthz` GA, `VolumeGroupSnapshot` GA, `PodGroup` Alpha, `cgroup v1`/`gitRepo` removals, `containerd 1.x`/`ipvs`/`externalIPs` deprecations) are verified from official `kubernetes.io/blog` release posts.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.36`: Haru Release Notes (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
- [Kubernetes Blog — `Kubernetes v1.35`: Timbernetes Release Notes & In-Place Pod Resize GA (Dec 17–19, 2025)](https://kubernetes.io/blog/2025/12/17/kubernetes-v1-35-release/)
- [Kubernetes Blog — `Kubernetes v1.35` & `v1.36` Deprecations & Removals (`cgroup v1`, `containerd 1.x`, `ipvs`, `externalIPs`, `gitRepo`)](https://kubernetes.io/blog/2026/03/30/kubernetes-v1-36-sneak-peek/)
- [Kubernetes Blog — `Kubernetes v1.34`: Core `DRA` GA & `KYAML` (Aug 27, 2025)](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)
