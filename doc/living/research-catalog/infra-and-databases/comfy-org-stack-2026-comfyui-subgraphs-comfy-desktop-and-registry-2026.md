---
slug: comfy-org-stack-2026-comfyui-subgraphs-comfy-desktop-and-registry-2026
title: "Comfy-Org Stack (Verified Naming, Dec 2026): ComfyUI (v0.3.66+ Nested Subgraphs & Blueprints), Comfy Desktop & ComfyUI Registry"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md
---

# `Comfy-Org` Stack (Verified Naming, Dec 2026): `ComfyUI` (`v0.3.66+` Nested Subgraphs & Blueprints), `Comfy Desktop` & `ComfyUI Registry`

## Summary

To eliminate naming ambiguity across the "Comfy stack," the official organization is **`Comfy-Org`**, comprising three primary components in late 2026: **`ComfyUI`** (the core Python/PyTorch node-DAG generative AI engine, now featuring **nested Subgraphs, Subgraph Blueprints, and direct Parameters Panel editing** in frontend `1.24.3+` / `v0.3.66+`), **`Comfy Desktop`** (`github.com/Comfy-Org/Comfy-Desktop`—multi-install desktop manager with relocatable Python + prebuilt GPU wheels and rollback snapshots), and **`ComfyUI Registry`** (`registry.comfy.org`—versioned custom-node package index).

## Architecture & Evolution

- **Verified Official Project Naming (`Comfy-Org`)**:
  - **`ComfyUI`**: Node-graph workflow runtime executing diffusion, video, TTS, and multimodal pipelines via incremental DAG caching.
  - **`ComfyUI` Subgraphs & Blueprints (Dec 2, 2026 Docs)**: Groups arbitrary node chains into reusable, **nestable Subgraph nodes** with reorderable input/output ports, publishable isolated **Subgraph Blueprints** in the Node Library, one-click unpack, and direct widget editing via the **Parameters Panel** (`v0.3.66+`).
  - **`Comfy Desktop` (`Comfy-Org/Comfy-Desktop`)**: Cross-platform Electron app (Windows `.exe`, macOS `.dmg`, Linux `.deb`) managing multiple side-by-side `ComfyUI` installs, each with relocatable Python + prebuilt PyTorch/CUDA/ROCm/Apple Silicon wheels, bundled `pygit2` (no system Git required), one-click updates, and **install snapshots/rollback**.
  - **`ComfyUI Registry` (`registry.comfy.org`)**: Versioned registry of community custom-node packs (`@author | vX.Y.Z`) replacing ad-hoc unpinned `git clone` installations.

## Design Trade-Offs & Failure Modes

- **Custom-Node Supply-Chain & Python Dependency Sprawl**: Unpinned custom nodes frequently clash on PyTorch/CUDA/Transformers versions; `Comfy Desktop` mitigates this with per-install isolation + snapshots, while headless server deployments should pin Registry versions inside OCI/Nix containers.
- **Desktop vs. Headless Server Boundary**: `Comfy Desktop` is tailored for local interactive workstations; automated homelab/Kubernetes GPU workers should run headless `ComfyUI` API mode behind a queue/gateway.

## Cross-Platform, Wasm & Android Implications

- Runs natively on NVIDIA CUDA, AMD ROCm, and Apple Silicon (`Windows`/`macOS`/`Linux`); remote web UI or API workflows are accessible from any browser/Android client.

## Concrete Relevance to `developing-today/code`

- **Homelab GPU Serving**: Design **[headless `ComfyUI` GPU worker packaging on NixOS & `Talos Linux` DRA](comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Official `Comfy-Org` naming (`ComfyUI`, `Comfy Desktop` at `github.com/Comfy-Org/Comfy-Desktop`, `ComfyUI Registry` at `registry.comfy.org`), `ComfyUI` Subgraphs (`frontend 1.24.3+`, Parameters Panel `v0.3.66+`, nested subgraphs, Subgraph Blueprints, Dec 2, 2026 docs), and `Comfy Desktop` features (multi-install, relocatable Python/PyTorch, snapshots/rollback, `pygit2`) are verified from `docs.comfy.org`, `registry.comfy.org`, and `github.com/Comfy-Org/Comfy-Desktop`.

## Primary Citations

- [`ComfyUI` Docs — Subgraphs & Subgraph Blueprints (`v0.3.66+`, Dec 2, 2026)](https://docs.comfy.org/interface/features/subgraph)
- [GitHub — `Comfy-Org/Comfy-Desktop` (Official Multi-Install Desktop App)](https://github.com/Comfy-Org/Comfy-Desktop)
- [`ComfyUI Registry` (`registry.comfy.org`)](https://registry.comfy.org/)
