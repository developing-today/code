---
slug: kueue-dra-gpu-partitioning-homelab
title: "Kueue + Kubernetes 1.36/1.37 DRA Partitionable GPUs & Device Taints for Multi-Tenant Clusters"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-134-to-137-dra-storage-admission-2026.md
---

# Kueue + Kubernetes 1.36/1.37 DRA Partitionable GPUs & Device Taints for Multi-Tenant Clusters

## Starter Summary

Pairing **Kueue** (Kubernetes-native job queueing and fair sharing) with **[Kubernetes 1.36/1.37 DRA](kubernetes-134-to-137-dra-storage-admission-2026.md)** (prioritized device lists, partitionable GPUs, device taints with `NoExecute` eviction, and pod-group claims) enables multi-tenant GPU sharing across AI agents, inference, and CI workloads without dedicated hardware per team.

## Key Questions for `r2` Promotion

1. **AMD & Consumer GPU Partitioning**: Which DRA drivers support partitionable devices on AMD/consumer GPUs (relevant to homelab Threadripper nodes) vs. NVIDIA MIG/MPS?
2. **Preemption & Fair Sharing**: How does Kueue preempt lower-priority batch jobs cleanly when interactive agent inference claims a GPU partition?

## Primary Citations

- [Dynamic Resource Allocation (DRA) in Kubernetes 1.34–1.37 (Dec 4, 2026)](https://www.cisco.com/site/us/en/learn/topics/computing/dynamic-resource-allocation.html)
