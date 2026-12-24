---
slug: kubernetes-volumeattributesclass-csi-modify
title: "Kubernetes VolumeAttributesClass (GA 1.34) & Online CSI ModifyVolume for LINSTOR/DRBD"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-134-to-137-dra-storage-admission-2026.md
  - piraeus-v2-linstor-drbd9-quorum-tiebreaker.md
---

# Kubernetes `VolumeAttributesClass` (GA 1.34) & Online CSI `ModifyVolume` for LINSTOR/DRBD

## Starter Summary

Graduated to **Stable in Kubernetes 1.34**, **`VolumeAttributesClass`** enables online vertical modification of PersistentVolume performance and replication attributes (such as provisioned IOPS/throughput) via CSI `ModifyVolume` without recreating PVCs or restarting stateful pods.

## Key Questions for `r2` Promotion

1. **CSI Driver Support Matrix**: Do `linstor-csi` (`1.7+`), Ceph-CSI, and cloud block drivers implement `ModifyVolume` for live DRBD replica-count or QoS/IOPS changes?
2. **Failure & Rollback Semantics**: How does Kubernetes report and recover from partially applied `VolumeAttributesClass` transitions on multi-replica DRBD volumes?

## Primary Citations

- [Kubernetes v1.34 Release Blog (`VolumeAttributesClass` Stable)](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)
