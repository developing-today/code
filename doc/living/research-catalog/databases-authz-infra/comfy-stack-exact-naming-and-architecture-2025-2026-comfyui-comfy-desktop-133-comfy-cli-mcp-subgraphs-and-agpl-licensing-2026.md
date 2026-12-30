---
slug: comfy-stack-exact-naming-and-architecture-2025-2026-comfyui-comfy-desktop-133-comfy-cli-mcp-subgraphs-and-agpl-licensing-2026
title: "Comfy Stack Exact Naming & Architecture (2025–2026): ComfyUI Engine, Comfy-Org/Comfy-Desktop (v1.3.3-rc.1, AGPL-3.0), comfy-cli, Comfy MCP, Subgraphs & Hybrid Local/Cloud Routing"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - comfy-cli-and-mcp-workflow-reproducibility-for-homelab-gpus.md
  - surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026.md
---

# `Comfy` Stack Exact Naming & Architecture (2025–2026): `ComfyUI` Engine, `Comfy-Org/Comfy-Desktop` (`v1.3.3-rc.1`, `AGPL-3.0`), `comfy-cli`, `Comfy MCP`, `Subgraphs` & Hybrid Local/Cloud Routing

## Summary

Verifying exact upstream naming across **`Comfy-Org`** resolves ambiguity around the "Comfy stack": the ecosystem comprises the open-source **`ComfyUI`** node-graph engine, **`Comfy Desktop`** (`Comfy-Org/Comfy-Desktop`, `v1.3.3-rc.1` Dec 18, 2026, `AGPL-3.0-or-later`), **`comfy-cli`** (`Comfy-Org/comfy-cli`, PyPI/Homebrew CLI with `--json` and `--where` local/cloud routing), **`Comfy MCP`** (`comfy.org/mcp/` interactive agent surface), **`ComfyUI Subgraphs`** (Aug 7, 2025 reusable super-nodes), and managed **`Comfy Cloud` / `Developer Platform` / `Comfy Enterprise`**.

## Verified Component Map & Architecture

- **`ComfyUI` + `Subgraphs` (Aug 7, 2025)**:
  - Reproducible DAG workflows (workflow JSON + seed committed to git and replayed in CI).
  - `Subgraphs` package arbitrary node selections with explicit inputs/outputs into a single dive-in super-node, turning sprawling graphs into modular components.
- **`Comfy Desktop` (`v1.3.0`–`v1.3.3-rc.1`, Dec 2026)**:
  - Isolates multiple independent `ComfyUI` builds (each with its own Python/PyTorch/GPU deps, models, and custom nodes; minimum **`4.85 GB`** disk per build before models), pauses model downloads automatically on low disk space, and tracks up to `100` recent workflows.
  - **Licensing**: `AGPL-3.0-or-later` (commercial license available from Comfy Org); bridge types `@comfyorg/comfyui-desktop-bridge-types` are `MIT`.
- **`comfy-cli` & `Comfy MCP`**:
  - `comfy-cli` (`pip install comfy-cli`, `comfy --json discover`) scripts batch runs, CI pipelines, and asset downloads (`--download`), auto-routing to local GPUs or `Comfy Cloud` (overridable via `--where`).
  - `Comfy MCP` pairs with `comfy-cli` under one account/asset library so agents use MCP interactively and `comfy-cli` for scripted automation.

## Design Trade-Offs & Failure Modes

- **Disk & Python Env Sprawl**: Isolating `>= 4.85 GB` per build plus multi-gigabyte checkpoints consumes homelab NVMe quickly—keep shared model directories mounted cleanly on `LINSTOR`/NFS storage.
- **AGPL-3.0 Compliance**: `Comfy Desktop` is `AGPL-3.0-or-later`; keep any proprietary wrappers decoupled via CLI/HTTP/MCP boundaries rather than modifying Desktop internals without AGPL disclosure.

## Concrete Relevance to `developing-today/code`

- **Homelab GPU Automation**: Evaluate **[`comfy-cli` + `Comfy MCP` git-versioned `Subgraph` pipelines on Threadripper homelab GPUs](comfy-cli-and-mcp-workflow-reproducibility-for-homelab-gpus.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Exact `Comfy-Org` product names (`ComfyUI`, `Comfy Desktop`, `comfy-cli`, `Comfy MCP`, `Comfy Cloud`, `Developer Platform`, `Comfy Enterprise`), `Comfy Desktop v1.3.3-rc.1` (Dec 18, 2026, `shell-ui 0.5.0`, `AGPL-3.0-or-later`, `MIT` bridge types, `4.85 GB` min disk per build, `100` recent workflows), `comfy-cli` (`--json`, `--where`, PyPI/Homebrew), and `Subgraphs` (Aug 7, 2025) are verified directly from `github.com/Comfy-Org/Comfy-Desktop/releases`, `comfy.org/cli/`, `blog.comfy.org`, and `artrealmai.com`.

## Primary Citations

- [GitHub — `Comfy-Org/Comfy-Desktop` Releases (`v1.3.0`–`v1.3.3-rc.1`, Dec 18, 2026)](https://github.com/Comfy-Org/Comfy-Desktop/releases)
- [Comfy Official — `comfy-cli` & `Comfy MCP` (`--json`, `--where`, `Comfy Cloud`)](https://comfy.org/cli/)
- [Comfy Blog — `ComfyUI Subgraph` Official Release (Aug 7, 2025)](https://blog.comfy.org/p/subgraph-official-release)
- [ArtRealmAI — `Comfy Desktop 1.3.3-rc.1` Specs & `AGPL-3.0` Licensing (Dec 21, 2026)](https://artrealmai.com/article/comfy-desktop-1-3-3-rc-1-pre-release)
