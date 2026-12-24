---
slug: comfy-org-stack-2026-exact-naming-comfyui-v045-comfy-desktop-v119-comfy-cli-v124-and-comfy-registry-2026
title: "Comfy Org Stack (Nov 2026 Verified Naming & Variants): ComfyUI v0.45.0, Comfy Desktop v1.1.9 (2026 Multi-Install Rewrite), comfy-cli v1.24.0, ComfyUI-Manager & Comfy Registry"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - comfyui-headless-linux-rocm-and-nix-deployment-for-homelab.md
  - k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet.md
---

# `Comfy Org` Stack (Nov 2026 Verified Naming & Variants): `ComfyUI` `v0.45.0`, `Comfy Desktop` `v1.1.9` (2026 Multi-Install Rewrite), `comfy-cli` `v1.24.0`, `ComfyUI-Manager` & `Comfy Registry`

## Summary

To eliminate naming ambiguity across the **Comfy Org** ecosystem as of **November 2026**, the official stack comprises five distinct components: **`ComfyUI`** (`v0.45.0`, Nov 10, 2026; GPL-3.0 core node-graph engine on `127.0.0.1:8188`), **`Comfy Desktop`** (`Comfy-Org/Comfy-Desktop`, `v1.1.9`, Nov 6, 2026; rewritten in 2026 for side-by-side isolated Python/GPU environments with snapshots & rollback), **`comfy-cli`** (`v1.24.0`, Oct 29, 2026; GPL-3.0 workspace/node CLI), **`ComfyUI-Manager`** (node & snapshot manager), and **`Comfy Registry`** (`registry.comfy.org`, package registry for custom nodes).

## Architecture & Evolution (Verified Component Matrix)

- **`ComfyUI` (`v0.45.0`, GPL-3.0)**: Core Python/PyTorch node-based generative AI graph runner; ships portable Windows archives (`python_embeded`) or runs via manual Git + venv/Nix on Linux servers (CUDA or **ROCm 7.2** PyTorch wheels on Linux; **ROCm 10.0** on Windows 11 AMD).
- **`Comfy Desktop` (`v1.1.9`, Rewritten 2026)**: Official cross-platform app (Windows `.exe`, macOS `.dmg`, Linux `.deb`) bundling relocatable Python + prebuilt GPU wheels + `pygit2` (no system Git needed), supporting multiple independent side-by-side ComfyUI installs, one-click updates, and snapshots/rollback.
- **`comfy-cli` (`v1.24.0`, GPL-3.0) & `Comfy Registry` (`registry.comfy.org`)**: Scriptable CLI (`comfy install`, `comfy launch`, `--skip-manager`, `--workspace`) backed by the curated `registry.comfy.org` custom-node catalog; shared model libraries use `extra_model_paths.yaml`.

## Design Trade-Offs & Failure Modes

- **The Stable-vs-`master` Version Trap**: `Comfy Desktop` defaults to the **Stable** release channel, whereas `comfy-cli` and manual `git clone` default to **`master`**—where brand-new model architectures land first. Pin explicit commit SHAs or release tags (`comfy install --version latest`) in reproducible deployments.
- **`Comfy Desktop` License & Telemetry Defaults**: `Comfy Desktop` uses a **different license** from GPL-3.0 `ComfyUI`, ticks anonymous usage telemetry on by default during first-run setup (opt-out), and cannot disable update checks—prefer manual Git/Nix + `comfy-cli` for air-gapped or headless Linux homelab servers.
- **Security**: `ComfyUI` binds to `127.0.0.1:8188` by default with no built-in multi-user AuthZ; never expose `--listen 0.0.0.0` directly without reverse-proxy auth, and audit third-party custom nodes from `Comfy Registry` before running them in privileged GPU pods.

## Cross-Platform, Wasm & Android Implications

- Runs natively on Windows, macOS (Apple Silicon), and Linux (`NVIDIA` / `AMD ROCm`); browser/Android clients interact strictly over ComfyUI's HTTP/WebSocket API.

## Concrete Relevance to `developing-today/code`

- **Headless Homelab Deployment**: Specify **[a reproducible headless Linux `ComfyUI` + `ROCm`/`CUDA` + `extra_model_paths.yaml` Nix/K8s deployment](comfyui-headless-linux-rocm-and-nix-deployment-for-homelab.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Exact component names and versions (`ComfyUI v0.45.0` Nov 10, 2026; `Comfy Desktop v1.1.9` Nov 6, 2026 rewritten for side-by-side installs/snapshots/rollback with `pygit2`; `comfy-cli v1.24.0` Oct 29, 2026 GPL-3.0; `ComfyUI-Manager`; `registry.comfy.org`), Stable-vs-`master` default difference, Desktop telemetry/update-check/license distinctions, `127.0.0.1:8188` bind, and Linux ROCm 7.2 / Windows ROCm 10.0 support are verified directly from `github.com/Comfy-Org/Comfy-Desktop`, `registry.comfy.org`, and `bestfreewebresources.com` (Nov 23, 2026).

## Primary Citations

- [GitHub — `Comfy-Org/Comfy-Desktop`: Official Multi-Install Desktop App for `ComfyUI`](https://github.com/Comfy-Org/Comfy-Desktop)
- [Comfy Registry — Official Custom-Node Package Registry (`registry.comfy.org`)](https://registry.comfy.org/)
- [BFWR — `ComfyUI` Stack Guide (Nov 23, 2026: `v0.45.0`, `Desktop v1.1.9`, `comfy-cli v1.24.0`, Stable vs. `master` & ROCm)](https://www.bestfreewebresources.com/comfyui-install-guide-2026)
