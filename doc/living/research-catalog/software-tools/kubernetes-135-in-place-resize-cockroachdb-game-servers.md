---
slug: kubernetes-135-in-place-resize-cockroachdb-game-servers
title: "Applying Kubernetes 1.35 In-Place Pod Resize & CPU Startup Boost to Databases & Arcade Servers"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-135-in-place-pod-resize-ga-stateful-workloads-2026.md
---

# Applying Kubernetes `1.35` In-Place Pod Resize & CPU Startup Boost to Databases & Arcade Servers

## Starter Summary

Evaluates [Kubernetes `1.35` In-Place Pod Resize GA](kubernetes-135-in-place-pod-resize-ga-stateful-workloads-2026.md) (`AEP-4016` / `AEP-7862`) for zero-restart scaling of stateful database pods and variable-player-count arcade servers on `fleet`.

## Key Questions for `r2` Promotion

1. **Safe Memory Downscale Headroom**: Define minimum free-memory buffers so Kubelet's best-effort memory-shrink check avoids OOM-kills on CockroachDB/SpiceDB.
2. **VPA Integration**: Track Vertical Pod Autoscaler (`InPlaceOrRecreate`) support for `v1.35` clusters.

## Primary Citations

- [Kubernetes Blog — In-Place Pod Resize GA (Dec 19, 2025)](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
