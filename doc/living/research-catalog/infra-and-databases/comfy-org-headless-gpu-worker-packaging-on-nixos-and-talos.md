---
slug: comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos
title: "Packaging Headless ComfyUI GPU Workers on NixOS & Talos Linux DRA with Pinned ComfyUI Registry Nodes"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-org-stack-2026-comfyui-subgraphs-comfy-desktop-and-registry-2026.md
---

# Packaging Headless `ComfyUI` GPU Workers on NixOS & `Talos Linux` DRA with Pinned `ComfyUI Registry` Nodes

## Starter Summary

Designs reproducible headless [`ComfyUI` (`Comfy-Org`) GPU workers](comfy-org-stack-2026-comfyui-subgraphs-comfy-desktop-and-registry-2026.md) with pinned `ComfyUI Registry` node versions and shared model-weight volumes on Threadripper NixOS / `Talos Linux` `DRA`.

## Key Questions for `r2` Promotion

1. **Model Weight Caching**: Mount read-only model checkpoints via `LINSTOR`/`NFS` or Kubernetes `1.36` OCI Artifact Volumes.
2. **Subgraph Blueprint Versioning**: Export workflows as versioned JSON Subgraph Blueprints in Git.

## Primary Citations

- [`ComfyUI` Docs — Subgraphs (Dec 2, 2026)](https://docs.comfy.org/interface/features/subgraph)
