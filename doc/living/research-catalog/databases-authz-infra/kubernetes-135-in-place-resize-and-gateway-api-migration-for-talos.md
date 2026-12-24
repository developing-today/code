---
slug: kubernetes-135-in-place-resize-and-gateway-api-migration-for-talos
title: "Adopting Kubernetes 1.35+ In-Place Pod Resize & Gateway API Migration on Talos Linux Clusters"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md
---

# Adopting `Kubernetes 1.35+` In-Place Pod Resize & `Gateway API` Migration on `Talos Linux` Clusters

## Starter Summary

Applies [`Kubernetes 1.35` "Timbernetes" stable In-Place Pod Resize and `ingress-nginx`/`cgroup v1` phase-out](kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md) to our `Talos Linux` bare-metal clusters.

## Key Questions for `r2` Promotion

1. **Zero-Restart Scaling**: Test `resize` subresource on pre-warmed `Super` / `ROC Arcade` game-server pods without dropping live connections.
2. **Gateway API Cutover**: Standardize on `Envoy Gateway` or `Cilium` Gateway API with zero `ingress-nginx` dependencies.

## Primary Citations

- [Kubernetes Blog — `Kubernetes 1.35` In-Place Pod Resize GA](https://kubernetes.io/blog/2025/12/19/kubernetes-v1-35-in-place-pod-resize-ga/)
