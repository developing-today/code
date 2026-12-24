---
slug: comfy-org-headless-gpu-worker-and-nix-packaging-for-homelab
title: "Packaging Headless ComfyUI (Comfy-Org) GPU Workers with Isolated Custom Nodes for Threadripper Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-org-stack-2026-comfyui-comfy-desktop-multi-install-manager-and-comfy-cloud-naming-2026.md
---

# Packaging Headless `ComfyUI` (`Comfy-Org`) GPU Workers with Isolated Custom Nodes for Threadripper Homelab

## Starter Summary

Translates the [`Comfy-Org` stack architecture (`ComfyUI` core + multi-install isolation)](comfy-org-stack-2026-comfyui-comfy-desktop-multi-install-manager-and-comfy-cloud-naming-2026.md) into reproducible, GPU-pinned headless workers on Threadripper homelab nodes.

## Key Questions for `r2` Promotion

1. **One-GPU-Per-Worker Pinning**: Isolate each GPU into its own container/VM worker (`CUDA_VISIBLE_DEVICES`) to avoid dual-GPU VRAM bugs.
2. **Custom-Node Sandboxing**: Run untrusted `ComfyUI Manager` Python nodes in network-restricted containers with read-only model mounts.

## Primary Citations

- [GitHub — `Comfy-Org/Comfy-Desktop`](https://github.com/Comfy-Org/Comfy-Desktop)
