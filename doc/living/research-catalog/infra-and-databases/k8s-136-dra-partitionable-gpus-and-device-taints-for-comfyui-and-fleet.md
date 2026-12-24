---
slug: k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet
title: "Applying Kubernetes v1.36 DRA Partitionable GPUs, Device Taints & User Namespaces to ComfyUI & Fleet"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-v136-haru-apr-2026-user-namespaces-stable-dra-prioritized-list-partitionable-gpus-and-device-taints-2026.md
---

# Applying `Kubernetes v1.36` `DRA` Partitionable GPUs, Device Taints & User Namespaces to `ComfyUI` & `Fleet`

## Starter Summary

Applies [`Kubernetes v1.36` ("Haru") Stable Pod User Namespaces, Stable `DRA` Prioritized List, and Beta Partitionable GPUs / Device Taints](kubernetes-v136-haru-apr-2026-user-namespaces-stable-dra-prioritized-list-partitionable-gpus-and-device-taints-2026.md) to `ComfyUI` inference pods and `Fleet` worker sandboxes.

## Key Questions for `r2` Promotion

1. **Heterogeneous GPU Fallback**: Author `ResourceClaimTemplate` specs using Stable `Prioritized List` across mixed homelab GPUs.
2. **User Namespace Rollout**: Enable `hostUsers: false` on untrusted `Fleet` build/CI pods.

## Primary Citations

- [Kubernetes Official Blog — `Kubernetes v1.36` `DRA` Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
