---
slug: comfyui-homelab-kubernetes-talos-gpu-passthrough
title: "Running ComfyUI & comfy-pack on Homelab Talos Linux / XCP-ng GPU Nodes with Nix"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - comfyui-deployment-stack-k8s-self-host-bento-comfy-pack-2026.md
---

# Running `ComfyUI` & `comfy-pack` on Homelab `Talos Linux` / `XCP-ng` GPU Nodes with Nix

## Starter Summary

Adapts [2026 ComfyUI production patterns](comfyui-deployment-stack-k8s-self-host-bento-comfy-pack-2026.md) to a self-hosted homelab GPU node with pinned custom nodes, S3/R2-mirrored weights, and REST API wrapping via `comfy-pack`.

## Key Questions for `r2` Promotion

1. **Immutable Custom-Node Pinning**: Document a declarative Nix/OCI lockfile workflow so custom-node updates never break PyTorch/CUDA/ROCm ABI.
2. **Model Weight Caching**: Compare local NVMe PVC vs. S3/MinIO CSI caching for multi-GB FLUX/SDXL checkpoints.

## Primary Citations

- [Runflow — ComfyUI Deploy Guide (Apr 20, 2026)](https://www.runflow.io/blog/comfyui-deploy-self-host-serverless-managed)
