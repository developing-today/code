---
slug: comfy-cli-and-mcp-workflow-reproducibility-for-homelab-gpus
title: "Running Reproducible comfy-cli & Comfy MCP Subgraph Pipelines on Homelab GPUs"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - comfy-stack-exact-naming-and-architecture-2025-2026-comfyui-comfy-desktop-133-comfy-cli-mcp-subgraphs-and-agpl-licensing-2026.md
  - comfy-stack-disambiguation-comfyui-k8s-vs-cozystack-2026.md
  - drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md
  - k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter.md
---

# Running Reproducible `comfy-cli` & `Comfy MCP` `Subgraph` Pipelines on Homelab GPUs

## Summary

Combining [`comfy-cli`](https://github.com/Comfy-Org/comfy-cli) (`>= 1.14.0`), [`comfy-mcp`](https://github.com/Comfy-Org/comfy-mcp) (local stdio MCP server), [`Comfy Cloud MCP`](https://docs.comfy.org/agent-tools/mcp) (`https://cloud.comfy.org/mcp`), and [`ComfyUI Subgraphs`](https://blog.comfy.org/p/subgraph-official-release) turns generative media workflows into git-versioned, agent-operable pipelines that can execute against local Threadripper homelab GPUs or burst to `Comfy Cloud` via `--where`. For homelab clusters running multiple isolated `ComfyUI` environments (`>= 4.85 GB` per `Comfy Desktop` build before weights), centralizing model checkpoints on shared `LINSTOR`/NFS storage via `extra_model_paths.yaml` and pinning custom-node snapshots eliminates multi-terabyte weight duplication while keeping the `AGPL-3.0-or-later` desktop boundary cleanly separated from `developing-today/code` tooling.

## Architecture & Evolution

### Dual-Surface Control Plane: `comfy-cli` + `Comfy MCP`

`Comfy-Org` ships two first-party automation surfaces over the same `ComfyUI` workflow graph engine and account model ([`comfy.org/cli/`](https://comfy.org/cli/), [`docs.comfy.org/agent-tools/cli`](https://docs.comfy.org/agent-tools/cli)):

- **`comfy-cli` (Scripted / CI / Batch Surface)**: Installed via PyPI (`pip install comfy-cli`) or Homebrew. Every command accepts `--json` and returns a uniform envelope (`{ ok, data, error, hint }`), while `comfy --json discover` emits the full command tree, output schemas, and error codes so coding agents read the contract rather than guessing flags. Supports `comfy run --workflow` (auto-converting UI-format JSON as well as API-format JSON), `comfy workflow validate`, `comfy jobs`, `comfy node snapshot`/`bisect`, `uv`-accelerated dependency resolution (`--fast-deps`, `--uv-compile`), and model downloads from Hugging Face, CivitAI, or direct URLs (`HF_API_TOKEN` / `CIVITAI_API_TOKEN` env vars remain transient and are not written to disk).
- **Local `comfy-mcp` (Interactive Local Agent Surface)**: Published at [`Comfy-Org/comfy-mcp`](https://github.com/Comfy-Org/comfy-mcp) as a stdio MCP server (`pip install comfy-mcp "comfy-cli>=1.14.0"`). Intentionally omits `comfy-cli` from its package dependencies so it invokes whichever `comfy` binary `PATH` or `COMFY_BIN` resolves to, validating the binary version at runtime. Exposes `server_info`, `run_workflow`, `fetch_outputs`, `search_templates`, and `fetch_template` (which pre-checks whether the local install can run a template).
- **Hosted `Comfy Cloud MCP` (Remote Burst Surface)**: Exposed over Streamable HTTP at `https://cloud.comfy.org/mcp` (authenticated via OAuth or `X-API-Key` / `Bearer` token from `platform.comfy.org/profile/api-keys`). Because it runs remotely, `get_output` returns a short-lived signed download URL and a ready-to-run download command rather than writing directly to the local filesystem.

### Shared Model Storage & Execution Mechanics

In [`Comfy-Org/ComfyUI`](https://www.greptile.com/grepository/comfy-org/comfyui/docs/configuration-utilities-and-tooling), `utils/extra_config.py::load_extra_path_config(yaml_path)` parses `extra_model_paths.yaml`:

1. Expands `base_path` with environment variables and `~`, resolving relative paths against the YAML file directory.
2. Splits newline-separated folder entries per model type (`checkpoints`, `loras`, `vae`, `controlnet`, `clip`, `diffusion_models`, etc.) and registers them via `folder_paths.add_model_folder_path(type, path, is_default)`.
3. **Critical implementation detail**: `load_extra_path_config` does **not** validate model-folder key names against `folder_paths.py` before registration—a typo in a YAML key silently registers an unused category rather than failing fast.
4. Runtime CLI flags in `comfy/cli_args.py` (such as `--mmap-torch-files`, `--disable-mmap`, `--offline`, `--disable-api-nodes`, `--enable-triton-backend` / `--disable-triton-backend`) are parsed on import and snapshotted by `comfy/utils.py`, `comfy/ops.py`, and `comfy/quant_ops.py`.

## Comparison: Local Homelab GPU vs. Comfy Cloud Burst vs. Hybrid Routing

| Dimension            | Local Homelab GPU (`--where local`)                                         | `Comfy Cloud` (`--where cloud`)                                | Hybrid (`comfy-cli` + `extra_model_paths.yaml`)                                   |
| -------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Execution Cost       | Zero per-run credits; homelab power & VRAM                                  | Consumes Comfy Cloud credits / subscription                    | Free local baseline; paid cloud only for overflow/partner nodes                   |
| Model Storage        | Shared `LINSTOR`/NFS mount via `extra_model_paths.yaml`                     | Managed by Comfy Cloud; uploaded refs expire in 24 h           | Single shared read-only weight pool on cluster + on-demand cloud upload           |
| Air-Gapped / Offline | Full support (`--offline` disables partner API nodes)                       | Requires internet + OAuth / `COMFY_API_KEY`                    | Local works offline; cloud burst requires auth                                    |
| Determinism Control  | Pinned `ComfyUI` commit + `comfy node snapshot` + seed + fixed CUDA/PyTorch | Upstream managed GPU/driver stack (minor float drift possible) | Pin CI golden regressions to `--where local`; use `--where cloud` for exploration |
| Licensing Boundary   | `ComfyUI` GPL-3.0; `Comfy Desktop` AGPL-3.0-or-later                        | Hosted SaaS boundary                                           | Decouple via `comfy-cli --json` / MCP stdio/HTTP boundaries                       |

## Design Trade-Offs, Failure Modes & Benchmarks

### Failure Modes & Operational Mitigations

1. **Silent `extra_model_paths.yaml` Key Drift**: Because `load_extra_path_config` skips key validation, CI should lint `extra_model_paths.yaml` keys against canonical `folder_paths.py` folder names before starting workers.
2. **`mmap` Stalls Over Networked Storage**: Default `mmap` loading (`--mmap-torch-files`) on NFS/DRBD can trigger page-fault stalls or `SIGBUS` if a network mount hiccups mid-inference. On `LINSTOR`/DRBD local-NVMe replicas (see [DRBD 9.3.5 + LINSTOR quorum benchmarks](drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)), prefer local-primary NVMe-oF/DRBD block volumes mounted read-only into containers, or pass `--disable-mmap` when reading over NFSv4.
3. **Implicit Cloud Routing Surprise**: `comfy-cli` auto-routes to `Comfy Cloud` whenever the user is signed in ([`docs.comfy.org/agent-tools/cli`](https://docs.comfy.org/agent-tools/cli)). Unattended homelab CI jobs must explicitly pass `--where local` or set `COMFY_WHERE=local` (and `--offline` on the server when partner API calls are forbidden) to prevent accidental credit spend or exfiltration of private prompts.
4. **24-Hour Reference Asset Expiry on Cloud**: Uploaded reference assets on `Comfy Cloud` auto-delete from Comfy-managed GCS after 24 hours; long-running batch pipelines must re-upload inputs per job rather than caching remote asset handles.
5. **Cross-Hardware Non-Determinism**: Even with identical workflow JSON, `Subgraph` definitions, custom-node snapshots, and PRNG seeds, floating-point reductions differ across GPU architectures (e.g., local NVIDIA/AMD homelab vs. cloud H100/L40S) and PyTorch/cuDNN/Triton versions. Treat bit-exact reproducibility as achievable only within a pinned local container/Nix closure + fixed GPU model, and use perceptual/SSIM thresholds across heterogeneous GPUs.
6. **`comfy-mcp` PATH / Binary Mismatch**: If `comfy-mcp` is installed in a dedicated venv that the MCP client does not add to `PATH`, the MCP handshake succeeds but every tool call fails with `comfy not found on PATH`. Always pin `COMFY_BIN` explicitly in `.mcp.json`.

### Performance & Storage Footprint Notes

- **Build Isolation Overhead**: Each isolated `Comfy Desktop` build reserves at least `4.85 GB` of disk before models ([Comfy Stack Architecture](comfy-stack-exact-naming-and-architecture-2025-2026-comfyui-comfy-desktop-133-comfy-cli-mcp-subgraphs-and-agpl-licensing-2026.md)); sharing a single `LINSTOR`/NFS checkpoint pool via `extra_model_paths.yaml` prevents duplicating 10–60 GB diffusion/video checkpoints per branch or worker.
- **Fast Dependency Resolution**: `comfy-cli` supports `--fast-deps` and `--uv-compile` using `uv`, materially cutting custom-node environment rebuild latency compared to stock `pip`.

## Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows**: `comfy-cli` and `comfy-mcp` run natively across all three desktop OSes; Comfy documentation explicitly cautions that large open-weight video/image models (e.g., local MiniMax H3, LTX-2.3) are impractically slow on Apple Silicon GPUs and recommends `--where cloud` or remote Linux GPU workers for Mac clients.
- **Wasm & Android**: Neither `ComfyUI` nor `comfy-cli` targets browser Wasm or Android directly; thin clients (`id` web/Android shells or `ROC Arcade` asset tools) should treat homelab `ComfyUI` workers as remote HTTP/MCP job executors and pull finished assets as content-addressed blobs rather than embedding Python/PyTorch runtimes.

## Concrete Relevance to `developing-today/code`

- **`fleet` (GPU Batch Dispatch & Scheduling)**: Pair `comfy-cli --where local --json` with [`fleet` GPU scheduling (Kubernetes 1.37 PodGroup / DRA / Kueue)](k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter.md) and `LINSTOR` read-only model PVCs so Threadripper GPU nodes execute deterministic asset-generation jobs without duplicating weights.
- **`id` (Content-Addressed Asset Provenance)**: Store workflow JSON, `Subgraph` definitions, `comfy node snapshot` lockfiles, seeds, and generated PNG/WebP/audio outputs as BLAKE3-addressed blobs in `id`, linking every generated sprite or texture back to its exact reproducible graph.
- **`Roc` & `ROC Arcade` (`#28437`)**: Use git-tracked `Subgraph` workflows driven by `comfy-cli --json` to batch-generate consistent tilesets, icons, and procedural audio beds across the 298-game catalog while keeping `Roc` game code 100% decoupled from Python/AGPL runtimes.
- **`Launchpad` & `Super`**: Expose `comfy-mcp` (with pinned `COMFY_BIN` and `COMFY_WHERE=local`) behind workspace policy controls so agents in `Launchpad`/`Super` can inspect templates (`search_templates`) and trigger local homelab renders interactively without leaking secrets or accidentally routing to paid cloud GPUs.
- **AGPL-3.0 Boundary Hygiene**: Keep `Comfy Desktop` (`AGPL-3.0-or-later`) strictly out of `developing-today/code` builds; interact exclusively over `comfy-cli --json` CLI/HTTP or `comfy-mcp` stdio/HTTP protocol boundaries.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `comfy-mcp` (`Comfy-Org/comfy-mcp`, Dec 2026) requires `comfy-cli>=1.14.0` on `PATH`/`COMFY_BIN` without declaring it as a pip dependency and exposes `server_info`, `run_workflow`, `fetch_outputs`, `search_templates`, and `fetch_template`; `Comfy Cloud MCP` lives at `https://cloud.comfy.org/mcp`; `comfy-cli` supports `--json` (`{ok, data, error, hint}`), `comfy --json discover`, `--where local|cloud`, `COMFY_WHERE`, `comfy set-default --where`, `comfy workflow validate`, `comfy node snapshot`/`bisect`, and `--fast-deps`/`--uv-compile`; uploaded cloud reference assets auto-delete after 24 hours; `ComfyUI`'s `utils/extra_config.py::load_extra_path_config` expands env vars/`~` and registers paths via `folder_paths.add_model_folder_path` without validating key names.
- **Vendor Claims**: Comfy documentation claims that committing workflow JSON plus a seed produces "the same output every time" across git/CI replays (`comfy.org/cli/`), and recommends `Comfy Cloud` over Apple Silicon GPUs for large open-weight models (`docs.comfy.org/agent-tools/mcp`).
- **Speculation / Engineering Judgement**: Bit-exact determinism across heterogeneous local vs. cloud GPUs is unlikely in practice due to cuDNN/Triton kernel differences; pinning `COMFY_WHERE=local` + `--disable-mmap` over NFS (or local-primary `LINSTOR`/DRBD block volumes) and storing workflow + snapshot + output hashes in `id` is our recommended homelab architecture pending empirical Threadripper benchmark runs.

## Primary Citations

- [Comfy Official — `comfy-cli` Overview (`--json`, `--where`, `Comfy Cloud`)](https://comfy.org/cli/)
- [Comfy Docs — `Comfy CLI`: Run ComfyUI from the Terminal (Dec 17, 2026)](https://docs.comfy.org/agent-tools/cli)
- [Comfy Docs — `Comfy MCP`: Connect AI Agents to ComfyUI (Dec 17, 2026)](https://docs.comfy.org/agent-tools/mcp)
- [GitHub — `Comfy-Org/comfy-mcp` Local MCP Server (Dec 22, 2026)](https://github.com/Comfy-Org/comfy-mcp)
- [GitHub — `Comfy-Org/comfy-cli` Source & Features](https://github.com/Comfy-Org/comfy-cli)
- [Comfy Blog — `ComfyUI Subgraph` Official Release (Aug 7, 2025)](https://blog.comfy.org/p/subgraph-official-release)
- [ComfyUI Internal Architecture — `extra_model_paths.yaml` & `cli_args.py` Analysis](https://www.greptile.com/grepository/comfy-org/comfyui/docs/configuration-utilities-and-tooling)
