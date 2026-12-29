---
slug: comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab
title: "Deploying Offline Headless ComfyUI API (--offline, convrot int8/w6a8) on Kubernetes 1.34 DRA"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - comfy-org-comfyui-and-comfy-desktop-stack-naming-and-architecture-2026.md
  - kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners.md
  - kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md
  - k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet.md
  - comfy-org-headless-gpu-worker-and-nix-packaging-for-homelab.md
---

# Deploying Offline Headless `ComfyUI` API (`--offline`, `convrot int8`/`w6a8`) on `Kubernetes 1.34` `DRA`

## Executive Summary & Epistemic Classification

Deploying `ComfyUI` as a reproducible, air-gapped inference service on a homelab GPU cluster requires decoupling three historically tangled layers: (1) **air-gapped runtime isolation** using `--offline`, `--disable-partner-nodes`, and explicit `--extra-model-paths-config` bindings; (2) **multi-pod read-only weight sharing** over a shared `ZFS`/NFS volume with explicit folder-key mappings and cache controls; and (3) **declarative GPU scheduling** via `Kubernetes 1.34` Dynamic Resource Allocation (`DRA`, `resource.k8s.io/v1` GA). Paired with native `ComfyUI` quantized formats (`convrot int8` and `w6a8`) rather than legacy GGUF dequantization wrappers, headless workers cut VRAM footprints and startup latency without forfeiting latent fidelity.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs & Release Specs)**:
  - `ComfyUI` documents `--offline` as preventing the frontend from communicating with the internet via a restrictive Content-Security-Policy while also disabling Partner Nodes (paid API nodes); `--disable-api-nodes` is a deprecated alias for `--offline`, and `--disable-partner-nodes` disables only Partner Nodes while leaving frontend internet access intact ([ComfyUI Startup Flags](https://docs.comfy.org/development/comfyui-server/startup-flags)).
  - `--extra-model-paths-config PATH` can be specified multiple times at startup to load one or more `extra_model_paths.yaml` files alongside `--base-directory` and `--output-directory` ([ComfyUI Startup Flags](https://docs.comfy.org/development/comfyui-server/startup-flags); [ComfyUI Models Docs](https://docs.comfy.org/basic-concepts/models)).
  - `ComfyUI` supports `--disable-fast-disk` and automatic disk-backed dynamic loading/offload when all model files reside on storage detected as fast, plus `--cache-classic` and `--cache-lru <N>` to tune model/node caching ([ComfyUI Startup Flags](https://docs.comfy.org/development/comfyui-server/startup-flags); [ComfyUI Model Issues](https://docs.comfy.org/troubleshooting/model-issues)).
  - `Kubernetes 1.34` (released August/September 2025) graduated core `DRA` (`resource.k8s.io/v1` — `DeviceClass`, `ResourceClaim`, `ResourceClaimTemplate`, `ResourceSlice`) to GA and enabled it by default, while advancing `Prioritized List`, `Extended Resource Mapping`, `Binding Conditions`, `PodResources` DRA reporting, and `Admin Access` namespace labeling (`resource.k8s.io/admin-access: "true"`) to beta, and introducing `DRAConsumableCapacity` as alpha ([Kubernetes v1.34 DRA GA Blog](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/); [Kubernetes v1.34 DRA Consumable Capacity Blog](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)).
- **Vendor / Community Author Claims**:
  - `Comfy-Org` README and community deployment guides state that native `ComfyUI` quantized formats (`convrot int8`, `w6a8`) execute more than `2x` faster than GGUF weight-dequantization loaders on supported GPUs ([Comfy-Org/ComfyUI README](https://github.com/comfyanonymous/ComfyUI/blob/master/README.md?plain=1); [LumaDock GGUF Tutorial](https://lumadock.com/tutorials/comfyui-gguf-16gb-gpu)).
  - Community latent-level benchmarks on an RTX 3090 and RTX 5060 report `INT8 ConvRot` outperforming naive/row-wise INT8 and MXFP8 on SNR dB and cosine similarity against BF16 baselines (for example, `24.05 ± 0.53 dB` SNR / `0.9922` cosine similarity on Anima vs. `21.98 dB` for `GGUF_Q8` and `19.66 dB` for `FP8`), while `GGUF_Q8` edged out `INT8 ConvRot` on Z-Image Turbo (`16.42 dB` vs. `14.86 dB`) ([INT8 in the Age of MXFP8 Benchmark](https://www.reddit.com/r/StableDiffusion/comments/1tazxqz/int8_in_the_age_of_mxfp8_an_investigation_into/)).
- **Speculation / Unverified Local Projections**:
  - Exact tokens/sec or iterations/sec deltas between `convrot int8`, `w6a8`, and `GGUF Q8_0`/`Q4_K_M` on the specific Threadripper homelab GPUs remain unmeasured until benchmarked locally with `pytorch cu130+` under identical thermal and PCIe-lane conditions.
  - Whether NFSv4.2 over 10GbE/25GbE backed by a `ZFS` ARC triggers `ComfyUI`'s automatic fast-disk heuristic (and whether `--disable-fast-disk` improves or degrades cold-start latency under concurrent pod reads) requires empirical profiling on the cluster.

## Architecture, History & Evolution

1. **From Desktop GUI to Headless API Daemon**: Early `ComfyUI` deployments assumed a single interactive workstation with local `ComfyUI/models/` storage and `ComfyUI-Manager` mutating `custom_nodes/` at runtime. As `Comfy-Org` introduced `Comfy Desktop`, paid Partner Nodes, and `Comfy Cloud`, air-gapped operators faced unwanted outbound calls, desktop-specific `extra_models_config.yaml` divergence, and non-deterministic custom-node installs. `ComfyUI` `0.50+` standardized air-gapped operation by replacing `--disable-api-nodes` with `--offline` (strict CSP + partner-node disable) and `--disable-partner-nodes` ([ComfyUI API Mode](https://www.insiyak.io/blog/comfyui-api-mode); [ComfyUI Startup Flags](https://docs.comfy.org/development/comfyui-server/startup-flags)).
2. **From Static Device Plugins to Kubernetes 1.34 DRA**: Traditional Kubernetes GPU scheduling via `nvidia.com/gpu` device plugins exposed only opaque integer counts, preventing pods from expressing VRAM floors, compute capability, or fallback alternatives without brittle node labels. `Kubernetes 1.34` stabilized `DRA` (`resource.k8s.io/v1`), separating hardware inventory (`ResourceSlice` published by node drivers), admin policy (`DeviceClass` with CEL selectors), and workload allocation (`ResourceClaim` / `ResourceClaimTemplate`) ([Kubernetes v1.34 DRA GA Blog](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)).
3. **Quantization Shift (GGUF -> Native `convrot int8` / `w6a8`)**: GGUF (`ComfyUI-GGUF`) unlocked consumer 12–16 GB GPUs by packing weights in GGML blocks and dequantizing on the fly, but required custom loader nodes, allowlist patches for new architectures (e.g., Ideogram 4.6), and extra dequantization overhead. Native safetensors quantizations (`convrot int8` using rotational outlier suppression before row-wise INT8 quantization, and `w6a8` / `w4a8` mixed-precision kernels) load through standard `Load Diffusion Model` nodes directly into `ComfyUI`'s quantized execution backend ([Ideogram 4.6 Quantization Notes](https://huggingface.co/realrebelai/Ideogram-4.6-Dev_GGUFs/blob/main/README.md); [INT8 in the Age of MXFP8](https://www.reddit.com/r/StableDiffusion/comments/1tazxqz/int8_in_the_age_of_mxfp8_an_investigation_into/)).

## Core Mechanics, Protocols & State Models

### Headless Startup & Shared Read-Only `ZFS`/NFS Model Volume

For reproducible homelab pods, bake Python, `pytorch cu130+`, and pinned `custom_nodes/` into an immutable container image (never running `cm-cli` or `git clone` at container boot) and mount the shared `ZFS` dataset read-only (`readOnly: true`) at `/models`:

```yaml
# Mounted via ConfigMap at /etc/comfyui/extra_model_paths.yaml
homelab_zfs:
  base_path: /models
  is_default: false
  checkpoints: checkpoints/
  diffusion_models: diffusion_models/
  text_encoders: text_encoders/
  clip: clip/
  vae: vae/
  loras: loras/
  controlnet: controlnet/
  upscale_models: upscale_models/
  latent_upscale_models: latent_upscale_models/
```

Launch `main.py` with explicit stateless flags:

```bash
python main.py \
  --listen 0.0.0.0 --port 8188 \
  --offline \
  --extra-model-paths-config /etc/comfyui/extra_model_paths.yaml \
  --output-directory /var/lib/comfyui/output \
  --input-directory /var/lib/comfyui/input \
  --cache-lru 4 \
  --disable-metadata
```

- **State separation**: `/models` is `ReadOnlyMany` (NFSv4.2 / ZFS dataset with `recordsize=1M` and `atime=off`), while `/var/lib/comfyui/{input,output}` and `/tmp` are pod-local `emptyDir` or ephemeral scratch volumes so concurrent pods never contend on writes.
- **Health & readiness**: Headless orchestrators validate node availability after boot via `GET /object_info` and submit workflow graphs asynchronously via `POST /prompt`, polling or streaming progress over WebSocket `/ws` ([Headless ComfyUI Linux Thread](https://www.reddit.com/r/StableDiffusion/comments/1s9mbjr/headless_comfyui_on_linux_fastapi_backend_custom/)).
- **ComfyUI-Manager isolation**: When `ComfyUI-Manager` is absent from the headless image (preferred), no outbound registry checks run; if retained for local cache inspection, set its network mode to `offline` in `config.ini` ([ComfyUI-Manager Configuration](https://docs.comfy.org/manager/configuration)).

### Kubernetes 1.34 DRA Scheduling Model

A `DeviceClass` selects homelab GPUs using CEL expressions (e.g., matching driver `gpu.nvidia.com` and VRAM capacity), and a `ResourceClaimTemplate` attached to a `Deployment` or `Job` allocates exclusive GPUs (or fractional slices when `DRAConsumableCapacity` is enabled with a supporting driver):

- **`Prioritized List` (1.34 Beta, enabled by default)**: Lets a `ComfyUI` batch worker prefer a single high-VRAM GPU (e.g., 24 GB+ for `convrot int8` video/image pipelines) and fall back to a secondary GPU class (e.g., 16 GB running `w6a8`) without duplicating manifests ([Kubernetes v1.34 DRA GA Blog](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)).
- **`Binding Conditions` (1.34 Beta)**: Delays pod binding until the DRA driver confirms GPU preparation is complete, avoiding crash-loops during hot-swap or driver re-initialization.
- **`DRAConsumableCapacity` (1.34 Alpha, opt-in feature gate)**: Enables multiple `ResourceClaim`s to share a single physical GPU by declarative capacity (e.g., 8 GiB VRAM slices) while `DistinctAttribute` prevents a single multi-GPU claim from accidentally allocating two slices of the same physical card ([Kubernetes v1.34 DRA Consumable Capacity Blog](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)).

## Benchmarks, Performance & Quantization Comparison

| Format                 | Precision & Mechanism                                         | Loader & Runtime Path         | Reported Quality vs. BF16                                      | Reported Speed & Memory Profile                           | Primary Trade-Off                                          |
| :--------------------- | :------------------------------------------------------------ | :---------------------------- | :------------------------------------------------------------- | :-------------------------------------------------------- | :--------------------------------------------------------- |
| `BF16` (Baseline)      | 16-bit bfloat weights/activations                             | Native `Load Diffusion Model` | Reference (`∞` SNR)                                            | Highest VRAM (`1.0x`); baseline speed                     | Exceeds 16–24 GB VRAM on large 2026 DiT models             |
| `INT8 ConvRot`         | Row-wise INT8 with convolutional rotation outlier suppression | Native `ComfyUI` safetensors  | Highest 8-bit native (`24.05 dB` Anima; `25.65 dB` HiDream O1) | ~`0.5x` VRAM; claimed `>2x` faster than GGUF              | Requires `ComfyUI` native quantized op support (`cu130+`)  |
| `W6A8` (GS32)          | 6-bit weights, 8-bit activations (group size 32)              | Native `ComfyUI` safetensors  | Intermediate between `INT8 ConvRot` and `W4A8`                 | ~`0.38x–0.42x` VRAM; native mixed-precision               | Narrower pre-quantized checkpoint availability than GGUF   |
| `FP8 Scaled`           | Scaled 8-bit floating point                                   | Native `ComfyUI` safetensors  | Strong on Ada/Hopper/Blackwell (`22.98 dB` HiDream O1)         | ~`0.5x` VRAM; native FP8 tensor cores on Ada+             | Degrades sharply if cast naively (`FP8_Naive`: `14.86 dB`) |
| `GGUF Q8_0` / `Q4_K_M` | GGML block quantization, F32 non-targeted tensors             | `ComfyUI-GGUF` custom node    | `Q8_0` strong (`21.98–22.44 dB`); `Q4_K_M` lower (`13.78 dB`)  | Flexible VRAM ladder (`Q4` fits 12–16 GB); slower dequant | Custom node dependency + architecture allowlist lag        |

_Source grounding_: Quality SNR figures from community RTX 3090 / RTX 5060 latent benchmarks ([INT8 in the Age of MXFP8](https://www.reddit.com/r/StableDiffusion/comments/1tazxqz/int8_in_the_age_of_mxfp8_an_investigation_into/)); format descriptions from [Ideogram 4.6 Quantization Notes](https://huggingface.co/realrebelai/Ideogram-4.6-Dev_GGUFs/blob/main/README.md) and [LumaDock GGUF Tutorial](https://lumadock.com/tutorials/comfyui-gguf-16gb-gpu).

## Trade-Offs, Failure Modes & Mitigations

1. **Silent `extra_model_paths.yaml` Key Mismatches**: Mapping a directory under `upscale_models` when a workflow requests `latent_upscale_models`, omitting the top-level profile key, or using tabs instead of spaces silently drops models from `/object_info` ([Fixing extra_model_paths.yaml](https://www.popularai.org/p/fix-comfyui-extra-model-paths-yaml-not-working)). **Mitigation**: Validate YAML in CI, assert `Adding extra search path` in startup logs, and run a post-boot smoke query against `GET /object_info`.
2. **NFS Read Amplification & Fast-Disk Heuristic Misdetection**: `ComfyUI`'s automatic disk-backed dynamic loading triggers if storage is heuristically classified as fast, which can thrash NFSv4 if ZFS ARC misses occur across multiple pods simultaneously. **Mitigation**: Pin `--disable-fast-disk` on NFS-backed pods unless local NVMe staging is used, size ZFS ARC for active checkpoints, and limit `--cache-lru` to match host RAM headroom.
3. **Python Subprocess OOM & Zombie VRAM**: Forking `ComfyUI` inside a FastAPI wrapper makes CUDA OOM recovery unreliable ([Headless ComfyUI Linux Thread](https://www.reddit.com/r/StableDiffusion/comments/1s9mbjr/headless_comfyui_on_linux_fastapi_backend_custom/)). **Mitigation**: Run `ComfyUI` as PID 1 (or under `tini`) in its own Kubernetes container with liveness probes on `/system_stats`, letting `kubelet` + the DRA driver cleanly reclaim GPU allocations on OOMKill.
4. **DRA Driver & Admin Access Privilege Boundaries**: Granting `adminAccess: true` on a `ResourceClaim` can expose devices allocated to other namespaces. **Mitigation**: Restrict `resource.k8s.io/admin-access: "true"` strictly to monitoring/DCGM namespaces, never to `ComfyUI` inference namespaces ([Kubernetes v1.34 DRA GA Blog](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)).
5. **Custom Node Supply-Chain Drift**: Runtime `pip install` or `cm-cli` breaks `--offline` reproducibility. **Mitigation**: Lock custom-node Git SHAs and wheels at image build time (or Nix flake build time) and disable unlisted nodes via `--disable-all-custom-nodes` + `--whitelist-custom-nodes` / `--disabled-nodes-config`.

## Cross-Platform, Wasm & Android Implications

- **Thin Wasm / Android Clients over Headless API**: Neither `ComfyUI` nor `convrot int8`/`w6a8` CUDA kernels run in browser Wasm or on Android devices; instead, cross-platform clients (Web/Wasm, Android, and desktop) act as thin workflow submitters and asset viewers speaking JSON/WebSocket to the cluster API gateway.
- **Metadata Hygiene**: Passing `--disable-metadata` prevents internal homelab paths or prompt secrets from leaking into PNG/WebP chunks served to mobile or web clients ([ComfyUI Startup Flags](https://docs.comfy.org/development/comfyui-server/startup-flags)).

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet`**: Homelab Threadripper GPU nodes managed by `Fleet` can advertise GPUs via Kubernetes 1.34+ `DRA` `ResourceSlice`s, sharing a single read-only `ZFS` model dataset across ephemeral `ComfyUI` worker pods and CI/agent GPU runners without duplicating 50–200 GB of checkpoints per node.
- **`Launchpad`**: `Launchpad` service blueprints can template the `DeviceClass`, `ResourceClaimTemplate` (with `Prioritized List` fallback from 24 GB `convrot int8` to 16 GB `w6a8`), and read-only `extra_model_paths.yaml` ConfigMap as a one-click homelab stack.
- **`Roc`**: Procedural sprite, tileset, normal-map, and key-art generation pipelines for the ROC Arcade Catalog can invoke the headless `--offline` `ComfyUI` API deterministically in CI/batch jobs with pinned seeds, pinned `convrot int8` checkpoints, and zero cloud API egress.
- **`Super`**: `Super` operator workflows can dispatch media-generation jobs to the local `ComfyUI` queue and stream `/ws` progress updates alongside GPU health telemetry from the `PodResources` DRA API.
- **`id`**: Generated assets and workflow manifests can be content-addressed and synced into `id` spaces once rendered, while keeping raw model weights strictly on cluster-local `ZFS` storage outside peer-to-peer sync trees.

## Verified Cross-Links

- [`Comfy-Org` `ComfyUI` and `Comfy Desktop` Stack Naming & Architecture (2026)](comfy-org-comfyui-and-comfy-desktop-stack-naming-and-architecture-2026.md)
- [Kubernetes 1.34 DRA GPU Sharing for Comfy and Fleet Runners](kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners.md)
- [Kubernetes v1.34 DRA GA, KYAML, Pod-Level Resources & Prefer-Same-Node (2026)](kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md)
- [Kubernetes 1.36 DRA Partitionable GPUs & Device Taints for ComfyUI and Fleet](k8s-136-dra-partitionable-gpus-and-device-taints-for-comfyui-and-fleet.md)
- [Comfy-Org Headless GPU Worker & Nix Packaging for Homelab](comfy-org-headless-gpu-worker-and-nix-packaging-for-homelab.md)

## Primary Citations

- [GitHub — `Comfy-Org/ComfyUI`](https://github.com/comfy-org/comfyui)
- [GitHub — `Comfy-Org/ComfyUI` `README.md`](https://github.com/comfyanonymous/ComfyUI/blob/master/README.md?plain=1)
- [ComfyUI Docs — Startup Flags Command-Line Reference](https://docs.comfy.org/development/comfyui-server/startup-flags)
- [ComfyUI Docs — Models: Files, Folders, and Loader Nodes](https://docs.comfy.org/basic-concepts/models)
- [ComfyUI Docs — ComfyUI-Manager Configuration](https://docs.comfy.org/manager/configuration)
- [ComfyUI Docs — Troubleshooting Model Issues](https://docs.comfy.org/troubleshooting/model-issues)
- [Kubernetes Blog — Kubernetes v1.34: DRA has graduated to GA (Sept 1, 2025)](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)
- [Kubernetes Blog — Kubernetes v1.34: DRA Consumable Capacity (Sept 18, 2025)](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)
- [Hugging Face — Ideogram 4.6 Dev Native INT8 ConvRot / W6A8 / GGUF Notes](https://huggingface.co/realrebelai/Ideogram-4.6-Dev_GGUFs/blob/main/README.md)
- [Community Benchmark — INT8 ConvRot vs. MXFP8 & GGUF Q8](https://www.reddit.com/r/StableDiffusion/comments/1tazxqz/int8_in_the_age_of_mxfp8_an_investigation_into/)
- [Insiyak — ComfyUI API Mode: Routes, Flags, Docker & GPU Pricing](https://www.insiyak.io/blog/comfyui-api-mode)
- [LumaDock — ComfyUI GGUF vs. Native Quantized Formats on 16GB GPUs](https://lumadock.com/tutorials/comfyui-gguf-16gb-gpu)
