---
slug: comfyui-subgraphs-headless-gpu-worker-nix-homelab
title: "Packaging Self-Hosted ComfyUI (Subgraphs) as a Reproducible Nix / Kubernetes DRA GPU Worker"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - comfyui-subgraphs-comfy-cloud-desktop-v046-2026.md
---

# Packaging Self-Hosted `ComfyUI` (`Subgraphs`) as a Reproducible Nix / Kubernetes `DRA` GPU Worker

## Starter Summary

Turns [self-hosted `ComfyUI` (`Subgraphs` + `v0.46.3`)](comfyui-subgraphs-comfy-cloud-desktop-v046-2026.md) into a reproducible, headless GPU worker scheduled via Kubernetes `DRA` (`v1.34+`) on homelab hardware.

## Key Questions for `r2` Promotion

1. **Pinned Custom-Node Graph**: Lock PyTorch/CUDA and custom-node revisions cleanly via Nix/OCI layers.
2. **Queue & Model Cache**: Mount shared read-only model weights (LINSTOR/NFS) with `DRA` GPU isolation.

## Primary Citations

- [ComfyUI Official Changelog](https://docs.comfy.org/changelog)
