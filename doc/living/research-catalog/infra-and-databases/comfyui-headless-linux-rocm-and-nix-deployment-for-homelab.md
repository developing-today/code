---
slug: comfyui-headless-linux-rocm-and-nix-deployment-for-homelab
title: "Reproducible Headless Linux ComfyUI (v0.45+, ROCm/CUDA, extra_model_paths.yaml) Nix/K8s Deployment for Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-org-stack-2026-exact-naming-comfyui-v045-comfy-desktop-v119-comfy-cli-v124-and-comfy-registry-2026.md
  - comfy-org-headless-gpu-worker-and-nix-packaging-for-homelab.md
  - comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md
  - comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab.md
  - envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab.md
---

# Reproducible Headless Linux `ComfyUI` (`v0.45+`, ROCm/CUDA, `extra_model_paths.yaml`) Nix/K8s Deployment for Homelab

## Executive Summary

Deploying `ComfyUI v0.45.0+` as a reproducible headless GPU inference worker in the homelab requires abandoning `Comfy Desktop` (which carries a distinct license, opt-out telemetry, and non-disableable update checks) in favor of **immutable Nix/OCI builds of core GPL-3.0 `ComfyUI`** paired with **shared read-only model storage via `extra_model_paths.yaml`**, **pinned `Comfy Registry` custom nodes**, and **zero-trust loopback/pod-local ingress behind Gateway API mTLS/OIDC**.

**Recommendation for Homelab / Fleet**: Build a pinned Nix/OCI image targeting **ROCm 7.2** (AMD Linux) or CUDA PyTorch wheels with `--skip-manager` at runtime so pods never mutate their own filesystem, mount shared NVMe/NFS model weights read-only via `ComfyUI/extra_model_paths.yaml`, bind `ComfyUI` strictly to `127.0.0.1:8188` (or pod-local NetworkPolicy-isolated ClusterIP), and front all HTTP/WebSocket API traffic through Envoy/Cilium Gateway API with OIDC + mTLS.

---

## Architecture, Packaging & Security Model

| Layer               | Design Choice                                                                        | Reproducibility & Security Control                                                                            |
| :------------------ | :----------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------ |
| **Core Engine**     | `ComfyUI v0.45.0` (GPL-3.0) via pinned Git commit/tag                                | Avoids `Comfy Desktop` telemetry/update checks and Stable-vs-`master` drift                                   |
| **GPU Runtime**     | Linux **ROCm 7.2** PyTorch wheels (or CUDA); `rocm comfy` / Nix derivation           | Exact ROCm/PyTorch wheel hash lock; `HSA_OVERRIDE_GFX_VERSION` pinned per homelab GPU                         |
| **Model Weights**   | External shared volume mapped by `ComfyUI/extra_model_paths.yaml`                    | Read-only mount (`readOnly: true`) across replicas; zero weight duplication; files never moved or deleted     |
| **Custom Nodes**    | Pre-baked at build time from `Comfy Registry` (`registry.comfy.org`)                 | Exact version + SHA-256 lockfile; runtime `ComfyUI-Manager` network installs disabled (`--skip-manager`)      |
| **Network & AuthZ** | Loopback `127.0.0.1:8188` + Envoy/Cilium Gateway API OIDC/mTLS + K8s `NetworkPolicy` | Default-deny egress (prevents malicious custom nodes from exfiltrating data or downloading arbitrary weights) |

### Key Question 1: Pinning `Comfy Registry` Custom Nodes Without Rebuild Drift

Unpinned `ComfyUI-Manager` installs are the single biggest source of broken builds and supply-chain risk because custom nodes execute arbitrary Python on startup and routinely pull unpinned PyPI dependencies.

1. **Build-Time Resolution Only (`comfy-cli v1.24.0` + Lockfile)**:
   - Resolve `ComfyUI` core to an explicit release tag or commit SHA (remembering that `comfy-cli` and `git clone` default to `master`, whereas `Comfy Desktop` defaults to `Stable`).
   - Pin every custom node (e.g., `ComfyUI-GGUF` for GGUF weights, which ComfyUI does not support natively) to an exact `Comfy Registry` (`registry.comfy.org`) version and Git commit/tarball SHA-256 inside the Nix flake (`flake.lock`) or OCI `Dockerfile` build stage.
   - Generate a frozen Python dependency lock (`uv.lock` / `requirements.lock` with `--require-hashes`) after merging core `requirements.txt` and each pinned custom node's `requirements.txt`, resolving `torch`/`torchvision`/`torchaudio` exclusively against the pinned ROCm 7.2 or CUDA wheel index so no custom node silently overwrites GPU PyTorch with CPU PyTorch.
2. **Immutable Runtime Container**:
   - Launch with `--skip-manager` (or omit `ComfyUI-Manager` from the runtime image entirely) and mount the container root filesystem `readOnlyRootFilesystem: true`, leaving only `/tmp` and an explicit `/output` volume writable.
3. **Shared Model Catalog (`extra_model_paths.yaml`)**:
   - Place a declarative `extra_model_paths.yaml` in `ComfyUI`'s root directory pointing to the shared read-only model volume (`checkpoints`, `loras`, `vae`, `controlnet`, `clip`, `unet`). Multiple headless ComfyUI pods (and other local UIs) share one deduplicated weight store without moving, copying, or deleting files.

### Key Question 2: Reverse-Proxy Auth & Kubernetes `NetworkPolicy` Hardening

`ComfyUI` binds to `127.0.0.1:8188` by default and has **no built-in multi-user authentication or authorization**. Exposing `--listen 0.0.0.0` directly on a LAN or cluster network allows any reachable host to execute arbitrary workflow graphs (and any Python custom node exposed in the graph).

1. **Pod-Local Binding + Authenticated Sidecar / Gateway**:
   - Keep `ComfyUI` bound to `127.0.0.1:8188` inside the pod and terminate mTLS/OIDC in a co-located Envoy/OAuth2-Proxy sidecar, or bind to the pod IP strictly behind a Cilium/Envoy Gateway API `HTTPRoute` enforcing OIDC authentication and client-cert mTLS for machine callers (`id`, `Super`, batch pipelines).
   - Ensure the reverse proxy forwards WebSocket upgrades (`Upgrade: websocket`, `Connection: Upgrade`) on `/ws` so headless API clients receive real-time prompt execution progress without timeouts.
2. **Default-Deny `NetworkPolicy`**:
   - **Ingress**: Allow TCP `8188` _only_ from the Gateway API / ingress proxy namespace and explicitly labeled internal worker namespaces.
   - **Egress**: **Deny all internet egress** (allow only cluster DNS if needed, or zero egress entirely). Because all models live in the read-only `extra_model_paths.yaml` volume and all custom nodes are baked into the immutable image, a headless ComfyUI worker never needs outbound internet access—neutralizing SSRF and malicious custom-node phone-home risks.

---

## History, Evolution & Ecosystem Trajectory

- **2023–2025 (Ad-Hoc Git + Venv)**: Early homelab deployments ran mutable `git pull` + `ComfyUI-Manager` auto-updates, frequently breaking whenever a custom node upgraded `transformers` or overwrote ROCm PyTorch wheels.
- **2026 (`Comfy Org` Formal Stack)**: `ComfyUI v0.45.0` (Nov 10, 2026), `Comfy Desktop v1.1.9` (Nov 6, 2026 multi-install rewrite), `comfy-cli v1.24.0` (Oct 29, 2026), `Comfy Registry`, and AMD's `rocm-cli` (`rocm comfy`, Dec 2026) standardized workspace layout, `extra_model_paths.yaml`, and versioned custom-node registries—making fully declarative Nix/K8s GPU workers practical.

---

## Trade-Offs, Failure Modes & Performance Characteristics

| Failure Mode                            | Root Cause                                                                                                          | Prevention                                                                                                                                         |
| :-------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Silent CPU-PyTorch Downgrade**        | A custom node's `requirements.txt` pulls default PyPI `torch` over ROCm 7.2 / CUDA `torch`                          | Lock unified wheel set at Nix/OCI build time; assert `torch.cuda.is_available()` (true for both CUDA and ROCm HIP) in container readiness probe    |
| **Model Not Found in Loader Node**      | `extra_model_paths.yaml` misplaced outside `ComfyUI/` root or missing subfolder key (`checkpoints`, `loras`, `vae`) | Bake `extra_model_paths.yaml` via ConfigMap directly at `/app/ComfyUI/extra_model_paths.yaml`; restart pod or trigger refresh after adding weights |
| **GGUF Weight Load Failure**            | `ComfyUI` does not natively support GGUF format models                                                              | Explicitly pin `ComfyUI-GGUF` from `Comfy Registry` in the image build                                                                             |
| **VRAM OOM Across Concurrent Requests** | Unbounded parallel API submissions from multiple clients                                                            | Run a single-GPU queue per replica (or Kubernetes DRA GPU partitioning) and serialize prompt submission via an API queue                           |

---

## Cross-Platform, Wasm & Android Implications

- **Linux (`x86_64` AMD ROCm 7.2 / NVIDIA CUDA)**: Primary target for headless NixOS/Talos homelab GPU pods.
- **Browser (`wasm32`) & Android Clients**: Never run ComfyUI locally; `id` web/Android clients submit JSON workflow graphs and receive generated assets strictly over the authenticated HTTPS + WebSocket (`/prompt`, `/ws`, `/view`) API.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Release Notes)

- As of November 2026, the Comfy Org stack consists of `ComfyUI v0.45.0` (GPL-3.0, `127.0.0.1:8188`, Linux ROCm 7.2 / Windows ROCm 10.0), `Comfy Desktop v1.1.9` (different license, opt-out telemetry, non-disableable update checks, `Stable` default), `comfy-cli v1.24.0` (GPL-3.0, `--skip-manager`, `master` default), `ComfyUI-Manager`, and `Comfy Registry` (`registry.comfy.org`) ([BFWR ComfyUI Guide](https://www.bestfreewebresources.com/comfyui-install-guide-2026), [Comfy-Desktop GitHub](https://github.com/Comfy-Org/Comfy-Desktop), [Comfy Registry](https://registry.comfy.org/)).
- `ComfyUI` loads external shared model directories from `ComfyUI/extra_model_paths.yaml` (never moving, copying, or deleting files) and does not natively support GGUF models without a community custom node such as `ComfyUI-GGUF` ([ComfyUI Official Models Docs](https://docs.comfy.org/basic-concepts/models), [ROCm CLI ComfyUI Docs](https://github.com/ROCm/rocm-cli/blob/main/docs/rocm-docs/commands/comfyui.md)).

### Vendor Claims

- AMD's `rocm-cli` (`rocm comfy`) and Comfy Org documentation position `ROCm 7.2` PyTorch wheels and `extra_model_paths.yaml` as first-class Linux AMD deployment workflows without copying model files ([ROCm CLI ComfyUI Docs](https://github.com/ROCm/rocm-cli/blob/main/docs/rocm-docs/commands/comfyui.md)).

### Speculation & Open Engineering Questions

- **ROCm 7.2 Cold-Start Shader Compilation**: First-run MIOpen/Triton kernel caching on fresh read-only Nix/K8s pods can add multi-minute startup latency unless a persistent cache volume (`MIOPEN_USER_DB_PATH` / `TORCHINDUCTOR_CACHE_DIR`) is mounted per GPU SKU; benchmark cold-start times on the homelab AMD GPU node before sizing readiness probe timeouts.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Fleet (Homelab GPU Cluster)**: Runs headless `ComfyUI v0.45+` on Talos/NixOS GPU nodes using pinned Nix/OCI builds, read-only `extra_model_paths.yaml` model volumes, default-deny egress `NetworkPolicy`, and Envoy/Cilium Gateway API OIDC+mTLS ingress.
- **Launchpad**: Manages the reproducible Nix flake / OCI build pipeline, `Comfy Registry` SHA lockfile, and `torch.cuda.is_available()` smoke test.
- **`id` & Super**: Consume headless ComfyUI as an internal authenticated asset-generation backend over HTTPS/WebSocket without exposing GPU nodes to the public internet.
- **Roc (ROC Arcade)**: Can batch-generate sprite/texture concept assets offline through Fleet's authenticated ComfyUI API during asset-pipeline runs.

---

## Bidirectional Cross-Links

- [Comfy Org Stack (Nov 2026 Verified Naming & Variants): `ComfyUI v0.45.0`, `Comfy Desktop v1.1.9`, `comfy-cli v1.24.0` & `Comfy Registry`](comfy-org-stack-2026-exact-naming-comfyui-v045-comfy-desktop-v119-comfy-cli-v124-and-comfy-registry-2026.md)
- [Comfy Org Headless GPU Worker & Nix Packaging for Homelab](comfy-org-headless-gpu-worker-and-nix-packaging-for-homelab.md)
- [Comfy Org Headless GPU Worker Packaging on NixOS & Talos](comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md)
- [ComfyUI Offline Headless API & Kubernetes DRA Deployment for Homelab](comfyui-offline-headless-api-and-k8s-dra-deployment-for-homelab.md)
- [Envoy Gateway vs. Cilium Gateway API 1.5 for Fleet & Homelab](envoy-gateway-vs-cilium-gateway-api-15-for-fleet-and-homelab.md)

## Primary Citations

- [ComfyUI Official Documentation — Models, `extra_model_paths.yaml` & GGUF Support (Oct 21, 2026)](https://docs.comfy.org/basic-concepts/models)
- [GitHub — `ROCm/rocm-cli`: `comfyui.md` (`rocm comfy`, `extra_model_paths.yaml`) (Dec 8, 2026)](https://github.com/ROCm/rocm-cli/blob/main/docs/rocm-docs/commands/comfyui.md)
- [BFWR — `ComfyUI` Stack & Install Guide 2026 (`v0.45.0`, `Desktop v1.1.9`, `comfy-cli v1.24.0`, ROCm 7.2)](https://www.bestfreewebresources.com/comfyui-install-guide-2026)
- [GitHub — `Comfy-Org/Comfy-Desktop`](https://github.com/Comfy-Org/Comfy-Desktop)
- [Comfy Registry — Official Custom-Node Package Registry (`registry.comfy.org`)](https://registry.comfy.org/)
