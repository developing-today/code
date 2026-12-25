---
slug: kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners
title: "Configuring Kubernetes 1.34+ DRA GPU Sharing & PreferSameNode for ComfyUI and Fleet Runners"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md
---

# Configuring `Kubernetes 1.34+` `DRA` GPU Sharing & `PreferSameNode` for `ComfyUI` and `Fleet` Runners

## Starter Summary

Applies [`Kubernetes 1.34+` `DRA` `v1` GA (`Consumable capacity`, `Prioritized list`), `KYAML`, and `PreferSameNode`](kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md) to homelab GPU inference (`ComfyUI`) and `Fleet` CI runners.

## Key Questions for `r2` Promotion

1. **DRA Driver Matrix**: Verify NVIDIA/AMD DRA driver compatibility with `Talos v1.13+` system extensions.
2. **Fractional VRAM Policy**: Define `Consumable capacity` sharing bounds so `ComfyUI` generation spikes don't OOM co-located inference pods.

## Primary Citations

- [Kubernetes Blog — `Kubernetes v1.34`: `DRA` GA](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)
