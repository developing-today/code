---
slug: comfyui-subgraphs-headless-gpu-worker-nix-homelab
title: "Packaging Self-Hosted ComfyUI (Subgraphs) as a Reproducible Nix / Kubernetes DRA GPU Worker"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-01"
related_items:
  - comfyui-subgraphs-comfy-cloud-desktop-v046-2026.md
---

# Packaging Self-Hosted `ComfyUI` (`Subgraphs`) as a Reproducible Nix / Kubernetes `DRA` GPU Worker

## 1. Overview & Motivation

This architectural blueprint operationalizes [self-hosted `ComfyUI` (`Subgraphs` + `v0.46.3`)](comfyui-subgraphs-comfy-cloud-desktop-v046-2026.md) as a reproducible, headless GPU worker scheduled via **Kubernetes Dynamic Resource Allocation (`DRA`)** (`resource.k8s.io/v1`, GA since Kubernetes `v1.34`) on homelab hardware.

Standard `ComfyUI` installations suffer from mutable Python virtualenvs, conflicting third-party custom-node wheels, and brittle `nvidia.com/gpu: 1` integer counters that cannot express VRAM floors or topology constraints. Combining **ComfyUI Subgraphs** (modular, reusable workflow components), **Nix/OCI image pinning**, and **Kubernetes `DRA` + `Kueue`** turns generative image/video/3D pipelines into deterministic, queue-backed cluster jobs.

## 2. Architecture, Mechanics & Scheduling Model

### 2.1 ComfyUI Subgraphs & Headless Execution Surface

- **Reusable Subgraphs:** Available in ComfyUI frontend `v1.24.3+`, each Subgraph is its own `LGraph` identified by a UUID, encapsulating arbitrary node clusters with ordered input/output ports, promoted widgets (`widget-promoted` / `widget-demoted` events), nesting support, and publishable **Subgraph Blueprints** (`source: "templates"` or `"custom_node"` with full JSON `data`).
- **Headless API Contract:** Rather than running an interactive desktop session, a headless worker exposes ComfyUI's prompt execution HTTP/WebSocket API (`POST` workflow submission, `GET` execution status/history, and blueprint retrieval) behind an internal cluster service so batch clients or `Fleet` jobs submit versioned workflow JSON payloads referencing pinned Subgraph Blueprints.

### 2.2 Reproducible Nix + OCI Worker Packaging

| Layer                           | Responsibility                                                        | Immutability / Pinning Strategy                                                                                                                                                                          |
| :------------------------------ | :-------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Base Runtime & CUDA/PyTorch** | Python interpreter, PyTorch, CUDA toolkit, cuDNN, FFmpeg, system libs | Pinned Nix flake (`nixpkgs` + CUDA overlay) or locked OCI digest built via `nix2container` for fast layer caching.                                                                                       |
| **ComfyUI Core + Custom Nodes** | ComfyUI release tag (`v0.46.3`+) and vetted custom-node repos         | Lock every custom-node Git commit SHA and Python dependency wheel in Nix/lockfile; disable runtime `ComfyUI-Manager` auto-installs in headless worker mode (`--disable-auto-launch` + read-only `/app`). |
| **Model Weights & Checkpoints** | Multi-GB safetensors, LoRAs, VAEs, ControlNets                        | Decoupled from container image: mounted **read-only (`ReadOnlyMany`)** via LINSTOR/NFS/local NVMe cache into `/models` with content-hashed manifest paths.                                               |
| **Ephemeral Outputs & Scratch** | Generated images/videos/meshes                                        | Written to per-job scratch volume and uploaded to object storage / `id` blob store before worker completion.                                                                                             |

### 2.3 Kubernetes `DRA` (`v1.34+`) & `Kueue` GPU Scheduling

Kubernetes `DRA` replaces opaque integer counters (`nvidia.com/gpu: 1`) with structured hardware queries (`resource.k8s.io/v1`):

1. **`ResourceSlice`:** Published by the node's DRA driver (NVIDIA's DRA GPU driver moved under `kubernetes-sigs` community governance in 2026), advertising per-GPU attributes such as driver name, VRAM capacity, architecture, and NUMA topology.
2. **`DeviceClass`:** Defined by cluster admins by _workload intent_ (e.g., `inference-gpu`, `shared-gpu`, `gpu-high-memory`) using CEL selectors—for example: `device.driver == "gpu.nvidia.com" && device.attributes["gpu.nvidia.com"].memory.compareTo(quantity("40Gi")) >= 0`.
3. **`ResourceClaimTemplate`:** Referenced by ComfyUI worker Pods/Jobs so Kubernetes auto-generates a per-Pod `ResourceClaim` matching the required VRAM floor without hardcoding node labels or taints.
4. **Extended Resource Mapping & `Kueue` Quotas:** `DeviceClass` extended resource mapping (KEP-5004, GA in Kubernetes `v1.37`) bridges legacy manifests during migration, while **Kueue** enforces `ClusterQueue` quotas over `ResourceClaimTemplate` references (supporting device-count, counter-based, and Kubernetes `v1.36+` `DRAConsumableCapacity` capacity-based quotas).

## 3. Trade-Offs & Failure Modes

### Strengths

- **Intent-Based GPU Selection:** Heterogeneous homelab GPUs (e.g., 24 GB vs. 48 GB+ cards) are matched declaratively by VRAM CEL expressions rather than fragile manual node-selector labels.
- **Zero Drift Across Rebuilds:** Locking ComfyUI + custom nodes in a read-only Nix/OCI layer eliminates "worked yesterday, broke after `pip install`" failures.
- **Modular Workflow Reuse:** Subgraph Blueprints let operators version reusable upscaling, ControlNet, or 3D-mesh generation stages independently of individual job prompts.

### Operational Failure Modes

1. **No `DRA` Preemption (Yet):** Kubernetes `DRA` currently lacks scheduler preemption for allocated devices—if a low-priority background ComfyUI batch job holds a GPU claim, a higher-priority interactive Pod will stay `Pending` until the batch job finishes or is evicted externally (e.g., by `Kueue` admission policies).
2. **Kueue `DRA` Constraints & Limits:** Kueue only admits `ResourceClaimTemplate` references (not direct `ResourceClaim` references in Pod specs), supports `ExactCount` allocation (not `All` mode), and enforces a 1,000,000-device-visit CEL search limit—requiring clean, simple `DeviceClass` selectors.
3. **Subgraph Widget Promotion Churn:** ComfyUI developer docs explicitly warn that `widget-promoted` / `widget-demoted` behavior is still evolving and may change in future releases, and using the wrong node identifier type inside nested subgraphs causes silent failures—so headless workers must pin both frontend/backend schema versions and validate exported API graphs in CI.
4. **VRAM Fragmentation & Model Cold-Load Latency:** Swapping 10–30 GB checkpoints over slow NFS stalls GPU utilization; workers should mount local NVMe read-through caches or pin model families to warm worker pools.

## 4. Cross-Platform, Wasm & Android Implications

- **Thin Client Architecture:** Because ComfyUI workers run strictly on Linux GPU nodes, desktop, web/Wasm, and Android clients never need local GPU drivers or Python runtimes—they submit lightweight JSON workflow payloads (or trigger pre-published Subgraph Blueprints) over HTTP/Iroh and stream back rendered assets.
- **Homelab / Talos Linux Compatibility:** Running the `kubernetes-sigs` NVIDIA DRA driver on immutable Linux nodes (such as Talos Linux) alongside Nix-built OCI worker images keeps the entire stack declarative from host OS to GPU driver to Python wheel.

## 5. Epistemic Classification

### Verified Facts

- Kubernetes `DRA` core APIs (`ResourceClaim`, `ResourceClaimTemplate`, `DeviceClass`, `ResourceSlice` under `resource.k8s.io/v1`) graduated to GA in Kubernetes `v1.34`, NVIDIA's GPU DRA driver moved under `kubernetes-sigs` governance in 2026, and extended resource mapping (KEP-5004) reached GA in `v1.37` (`kubernetes.ae`, Sep 6, 2026; `medium.com/@vasanthank29`, Sep 9, 2026).
- `Kueue` integrates with `DRA` via `ResourceClaimTemplate` (not direct `ResourceClaim`) and `ExactCount` mode, with `DRAConsumableCapacity` beta enabled by default in Kubernetes `v1.36+` (`kueue.sigs.k8s.io`, Dec 15, 2026).
- `ComfyUI` Subgraphs require frontend `v1.24.3+`, represent each subgraph as an `LGraph` with a UUID, support nested subgraphs, port reordering, and publishing to the Node Library as Subgraph Blueprints, while `docs.comfy.org/custom-nodes/js/subgraphs` (Oct 23, 2026) explicitly warns that widget promotion behavior is still evolving.

### Vendor / Author Claims

- Kubernetes `DRA` guides recommend defining `DeviceClass` objects around workload intent (`inference-gpu`, `training-gpu`, `shared-gpu`) rather than per-SKU classes, and converting restartable batch workloads first before long-lived inference deployments.
- `Comfy-Org` documentation positions Subgraphs as a way to simplify complex workflows and publish reusable modular components across local and cloud executions.

### Open Questions & Speculation

- Exact cold-start time of a Nix-built `ComfyUI` + PyTorch/CUDA OCI image pulled from a local homelab registry vs. an upstream base image with mounted Nix store paths.
- Whether `DRAConsumableCapacity` (Kubernetes `v1.36+`) is mature enough on consumer NVIDIA homelab cards to safely share a single 24 GB GPU between a small ComfyUI inference worker and a lightweight LLM service without OOM kills.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet`:** Homelab GPU nodes managed by `Fleet` (Kubernetes `v1.34+` / Talos) can expose intent-based `DeviceClass` definitions (`comfyui-gpu-24g`, `comfyui-gpu-highmem`) via `DRA` and queue batch asset generation through `Kueue` without manual node-taint sprawl.
- **`Super`:** `Super` can orchestrate versioned ComfyUI Subgraph Blueprint jobs as asynchronous background tasks, routing job payloads to `Fleet` workers and surfacing progress/outputs without coupling the control plane to Python/CUDA dependencies.
- **`Launchpad` & `Roc`:** Asset pipelines for `ROC Arcade` titles (sprites, tilesets, cover art, 3D props via partner or local subgraphs) can invoke reproducible headless ComfyUI workers in CI or batch runs, storing content-addressed outputs for `Launchpad` packaging.
- **`id`:** `id` desktop, web, and Android clients act purely as thin submitters/viewers—requesting media generation from `Super`/`Fleet` and receiving finished blobs via `id`'s content-addressed store.

## 7. Primary Citations

- [ComfyUI Official Changelog](https://docs.comfy.org/changelog)
- [ComfyUI Docs — Subgraphs User Guide (Dec 2, 2026)](https://docs.comfy.org/interface/features/subgraph)
- [ComfyUI Docs — Subgraphs Developer Reference (`LGraph`, UUIDs, Widget Promotion, Oct 23, 2026)](https://docs.comfy.org/custom-nodes/js/subgraphs)
- [ComfyUI API Reference — Get a Specific Subgraph Blueprint](https://docs.comfy.org/api-reference/cloud/workflow/get-a-specific-subgraph-blueprint)
- [Kubernetes `DRA` GPU Guide (`resource.k8s.io/v1` GA in `v1.34`, `v1.37` Extended Resource Mapping, Sep 6, 2026)](https://kubernetes.ae/kubernetes-dra-gpu-guide/)
- [Kubernetes GPU Scheduling: `DRA` Reaches GA (CEL Selectors & Preemption Caveat, Sep 9, 2026)](https://medium.com/@vasanthank29/dra-graduates-to-ga-dynamic-resource-allocation-for-kubernetes-gpu-scheduling-1ddba2e483b2)
- [Kubernetes `Kueue` Docs — Dynamic Resource Allocation Integration (Dec 15, 2026)](https://kueue.sigs.k8s.io/docs/concepts/dynamic_resource_allocation/)
- Internal Repository Cross-Link: [`ComfyUI` Stack in 2025–2026 (`Subgraphs`, `v0.46.3`) Deep Dive](comfyui-subgraphs-comfy-cloud-desktop-v046-2026.md)
