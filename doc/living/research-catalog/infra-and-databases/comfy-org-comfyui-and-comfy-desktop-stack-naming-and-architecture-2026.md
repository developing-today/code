---
slug: comfy-org-comfyui-and-comfy-desktop-stack-naming-and-architecture-2026
title: "Comfy-Org Stack Naming & Architecture (Jul–Dec 2026): ComfyUI Core, Comfy Desktop Multi-Install, App Mode, Offline Flags & Native convrot int8/w6a8 Over GGUF"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab.md
  - kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md
---

# `Comfy-Org` Stack Naming & Architecture (Jul–Dec 2026): `ComfyUI` Core, `Comfy Desktop` Multi-Install, App Mode, Offline Flags & Native `convrot int8`/`w6a8` Over GGUF

## Summary

Verifying exact 2026 project naming: the official organization is **`Comfy-Org`** (`comfy.org`), shipping **`ComfyUI`** (open-source modular node-graph inference engine, local API & backend, `v0.x`) alongside **`Comfy Desktop`** (`Comfy-Org/Comfy-Desktop`, `v1.x` multi-installation Electron/Python launcher), **Portable**, **CLI** (headless CI/scripting), **App Mode** (simplified UI over complex graphs), **ComfyUI-Manager** (`5,000+` extensions / `60,000+` nodes), **Developer Platform**, **Comfy Cloud**, and **Comfy Enterprise**. In mid-2026, `Comfy Desktop` decoupled its launcher (`v1.0.x`) from isolated `ComfyUI` core installs (`ComfyUI-Installs/<instance>` + shared `ComfyUI-Shared/{input,output}`), while upstream explicitly recommends **`pytorch cu130+`**, **`--offline`** / **`--disable-partner-nodes`** for air-gapped runs, and native **`convrot int8` / `w6a8`** quantization (`>2x` faster than GGUF custom nodes).

## Architecture & Evolution

- **Verified `Comfy-Org` Product & Distribution Taxonomy**:
  - **`ComfyUI` (`Comfy-Org/ComfyUI`)**: Asynchronous queued execution, partial graph re-execution, smart VRAM/RAM offloading, JSON workflows embedded in PNG/video/audio/3D outputs, high-bit-depth HDR (`16-bit PNG`, `32-bit EXR`, `10-bit AVIF`), and `extra_model_paths.yaml`.
  - **`Comfy Desktop` (`Comfy-Org/Comfy-Desktop`, Jul 2026 multi-install revamp)**: Bundles relocatable Python + prebuilt PyTorch/GPU wheels + `pygit2` (no system Git required), supports side-by-side independent installs with snapshots/rollback, and separates Desktop auto-updates (`v1.x`) from core (`v0.x`).
  - **Air-Gap & Headless Controls**: `--offline` disables optional paid Comfy API nodes and forces all built-in behavior offline; `--disable-partner-nodes` disables only paid partner API nodes; `--disable-all-custom-nodes` isolates core regressions.
- **2026 Performance Guidance (`Comfy-Org/ComfyUI` README)**:
  - Use **`pytorch cu130` or higher** on NVIDIA GPUs.
  - **Drop GGUF custom nodes/models** in favor of ComfyUI native **`convrot int8` or `w6a8`** formats (reported `>2x` faster).
  - **Remove legacy community CLI flags**—upstream notes that commonly copied "performance" flags often degrade execution compared to ComfyUI's built-in VRAM/offload planner.

## Design Trade-Offs & Failure Modes

- **Desktop vs. Core Update Coupling**: Auto-updating `Comfy Desktop` (`v1.0.x`) can trigger collateral updates on pinned `ComfyUI` core instances—for reproducible server/homelab runs, prefer pinned container/CLI builds over Desktop auto-update.
- **Dual-GPU VRAM Contention**: Multi-GPU hosts can exhibit VRAM scheduling bugs unless workloads are pinned cleanly to one GPU (or isolated via `Kubernetes 1.34+` `DRA` claims).

## Cross-Platform, Wasm & Android Implications

- Runs locally on Windows (NSIS), macOS (Apple Silicon `.dmg`), and Linux (`.deb`, Portable, headless CLI/container); browser/mobile clients consume ComfyUI's local HTTP/WebSocket API or App Mode.

## Concrete Relevance to `developing-today/code`

- **Homelab GPU Serving**: Design **[an offline headless `ComfyUI` API + `Kubernetes 1.34` `DRA` deployment with `extra_model_paths.yaml` for the Threadripper homelab](comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Official `Comfy-Org` naming (`ComfyUI`, `Comfy Desktop`, Portable, CLI, App Mode, ComfyUI-Manager, Developer Platform, Comfy Cloud, Comfy Enterprise), `--offline` / `--disable-partner-nodes` / `extra_model_paths.yaml`, `ComfyUI-Installs/<instance>` multi-install refactor (Jul 2026), and upstream's `pytorch cu130+` + native `convrot int8`/`w6a8` guidance are verified from `github.com/comfy-org/comfyui`, `github.com/Comfy-Org/Comfy-Desktop`, `comfy.org/download/`, and `note.com/mon38` (Jul 1, 2026).
- **Vendor Claim Attribution**: `Comfy-Org`'s claims of _"fastest local inference engine in the world"_ and _"more than 2x faster"_ for native `convrot int8`/`w6a8` over GGUF are upstream statements—benchmark on local Threadripper GPUs before standardizing.

## Primary Citations

- [GitHub — `Comfy-Org/ComfyUI` (Core Engine, `--offline`, App Mode, `convrot int8`/`w6a8` Guidance)](https://github.com/comfy-org/comfyui)
- [GitHub — `Comfy-Org/Comfy-Desktop` (Multi-Install Desktop App Architecture)](https://github.com/Comfy-Org/Comfy-Desktop)
- [Comfy.org — Desktop vs. Portable vs. CLI Distribution Overview](https://comfy.org/download/)
- [Note (`mon38`) — New `Comfy-Desktop` Multi-Install Folder Structure & Update Separation (Jul 1, 2026)](https://note.com/mon38/n/n793e82e40dd0?hl=en)
