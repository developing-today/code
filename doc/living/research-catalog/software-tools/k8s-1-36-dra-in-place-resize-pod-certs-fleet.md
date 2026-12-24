---
slug: k8s-1-36-dra-in-place-resize-pod-certs-fleet
title: "Adopting Kubernetes 1.35–1.36 (DRA, In-Place Resize, PodCertificateRequest & VolumeGroupSnapshot) on fleet"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-1-34-to-1-36-dra-in-place-resize-pod-certs-volume-groups-2026.md
---

# Adopting `Kubernetes 1.35`–`1.36` (`DRA`, In-Place Resize, `PodCertificateRequest` & `VolumeGroupSnapshot`) on `fleet`

## Starter Summary

Translates [`Kubernetes v1.34`–`v1.36` GA features and breaking removals](kubernetes-1-34-to-1-36-dra-in-place-resize-pod-certs-volume-groups-2026.md) into an upgrade checklist and workload-modernization plan for `fleet` and homelab clusters.

## Key Questions for `r2` Promotion

1. **Upgrade Pre-Flight**: Verify `cgroup v2`, `containerd 2.0+`, `nftables`/Cilium, and zero `service.spec.externalIPs` usage.
2. **Stateful DB Operations**: Pair `In-Place Pod Resize` + `VolumeGroupSnapshot` (`LINSTOR` CSI) for zero-restart vertical scaling and crash-consistent backups.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.36` Release Notes (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)
