---
slug: comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab
title: "Deploying Offline Headless ComfyUI API (--offline, convrot int8/w6a8) on Kubernetes 1.34 DRA"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-org-comfyui-and-comfy-desktop-stack-naming-and-architecture-2026.md
---

# Deploying Offline Headless `ComfyUI` API (`--offline`, `convrot int8`/`w6a8`) on `Kubernetes 1.34` `DRA`

## Starter Summary

Applies [`Comfy-Org` `ComfyUI` `--offline`, `extra_model_paths.yaml`, `pytorch cu130+`, and native `convrot int8`/`w6a8`](comfy-org-comfyui-and-comfy-desktop-stack-naming-and-architecture-2026.md) to a reproducible headless container on the homelab GPU cluster.

## Key Questions for `r2` Promotion

1. **Shared Model Volume**: Mount `extra_model_paths.yaml` from a read-only shared `ZFS`/NFS volume so multiple `ComfyUI` pods share weights without duplicating tens of GB.
2. **Quantization Benchmark**: Benchmark native `convrot int8`/`w6a8` vs. GGUF on local Threadripper GPUs.

## Primary Citations

- [GitHub — `Comfy-Org/ComfyUI`](https://github.com/comfy-org/comfyui)
