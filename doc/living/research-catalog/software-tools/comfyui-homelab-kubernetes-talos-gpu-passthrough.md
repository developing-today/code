---
slug: comfyui-homelab-kubernetes-talos-gpu-passthrough
title: "Running ComfyUI & comfy-pack on Homelab Talos Linux / XCP-ng GPU Nodes with Nix"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - comfyui-deployment-stack-k8s-self-host-bento-comfy-pack-2026.md
  - comfyui-subgraphs-headless-gpu-worker-nix-homelab.md
  - kueue-dra-gpu-partitioning-homelab.md
  - ../infra-and-databases/comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md
  - ../infra-and-databases/talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md
---

# Running `ComfyUI` & `comfy-pack` on Homelab `Talos Linux` / `XCP-ng` GPU Nodes with Nix

## Summary

Deploying **`ComfyUI`** and BentoML's **`comfy-pack`** onto a self-hosted **`Talos Linux`** (bare-metal or `XCP-ng` PCIe-passthrough VM) GPU node turns fragile, ad-hoc Python environments into a reproducible, air-gap-capable media/asset generation service. With cloud model deprecations accelerating—AWS Bedrock moved Stability AI's SD 3.5 Large and Stable Image models to Legacy on **November 9, 2026** (EOL May 9, 2027)—owning an immutable homelab GPU pipeline avoids vendor API churn while keeping zero-trust control over weights and LoRAs. On **`Talos Linux v1.14`**, the cleanest container path uses lockstepped `nvidia-open-gpu-kernel-modules` and `nvidia-container-toolkit` system extensions plus the NVIDIA GPU Operator (`>= v26.3.1`), paired with Nix-built OCI images, `.cpack.zip` workflow locks, and a two-tier **S3/R2 source-of-truth + local NVMe PVC** weight cache.

## Architecture & Evolution

- **Talos Linux GPU Attachment Models (2026)**:
  - **Containerized GPU Workloads (Recommended for ComfyUI)**: Install `nvidia-open-gpu-kernel-modules` (`<driver>-<talos-ver>`) and `nvidia-container-toolkit` (`<driver>-<toolkit-ver>`) via Talos Image Factory schematics, load `nvidia`, `nvidia_uvm`, `nvidia_drm`, and `nvidia_modeset` in `machine.kernel.modules`, and deploy the NVIDIA GPU Operator (`>= v26.3.1`) or NVIDIA Device Plugin with a `nvidia` `RuntimeClass` (`docs.siderolabs.com/talos/v1.14/.../nvidia-gpu`).
  - **VFIO Whole-GPU Passthrough (`XCP-ng` / `KubeVirt`)**: Binds the GPU to `vfio-pci` on the hypervisor and passes the full PCIe device to a Talos worker VM; requires no proprietary host driver on the hypervisor (`cozystack.io/docs/v1.7/virtualization/vgpu/`). Note that Talos `container` mode and `vfio-pci` VM passthrough are mutually exclusive on the same GPU.
  - **Hardware Exception**: ARM64 Grace Blackwell (`GB10`, e.g., NVIDIA DGX Spark) requires NVIDIA's _proprietary_ kernel module flavor rather than the OSS modules (`docs.siderolabs.com`).
- **Declarative Packaging with `comfy-pack` + Nix**:
  - **`bentoml/comfy-pack`** snapshots a ComfyUI graph into a lightweight `.cpack.zip` archive recording exact Python package versions, ComfyUI core commit, custom-node Git revisions, and **SHA-256 model hashes** (without embedding multi-GB weights in the zip).
  - Annotating graphs with `comfy-pack` I/O nodes (`ImageInput`, `StringInput`, `IntInput`, `AnyInput`, `ImageOutput`, `FileOutput`) exposes a typed HTTP `POST /generate` endpoint via BentoML (`127.0.0.1:3000` by default), isolating callers from ComfyUI's internal `/prompt` graph JSON.
  - Wrapping the unpacked lockfile inside a **Nix flake** (`nix build .#comfyui-worker-oci`) bakes Python, PyTorch, CUDA/ROCm userland, and pinned custom nodes into an immutable OCI image—eliminating runtime `pip install` or `git clone` drift on pod restart.

## Mechanics, State Models & Weight Caching

| Storage Strategy                                                      | Cold-Start Load Latency                                           | Multi-Node Scaling                                               | Air-Gap & Integrity                                       | Homelab Verdict                                                  |
| :-------------------------------------------------------------------- | :---------------------------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------------------- | :--------------------------------------------------------------- |
| **Local NVMe `ReadWriteOnce` PVC**                                    | Lowest (`3–7 GB/s` sequential read for 12–24 GB FLUX checkpoints) | Single-node affinity (or manual sync per GPU node)               | High (local BLAKE3/SHA-256 verified)                      | **Best primary runtime mount** for 1–3 homelab GPU nodes         |
| **S3 / Cloudflare R2 / MinIO via S3 CSI**                             | Higher (network-bound; 1–10 Gbps LAN/WAN)                         | Seamless across elastic GPU pools (`aws-samples/comfyui-on-eks`) | Medium–High (depends on local MinIO vs. WAN R2)           | **Best canonical weight registry**, not direct hot-path on 1 GbE |
| **Hybrid: R2/MinIO Registry + Init-Container Sync to Local NVMe PVC** | Fast after first sync; bounded one-time fetch                     | Clean across multiple Talos GPU workers                          | High (hash-verified sync by `.cpack.zip` digest manifest) | **Recommended homelab default**                                  |

### Immutable Custom-Node Pinning Workflow

1. **Author & Export**: Develop the workflow interactively on a dev workstation, add `comfy-pack` I/O nodes, and export `workflow.cpack.zip`.
2. **Lock in Git**: Commit the extracted lockfile (ComfyUI SHA, custom-node SHAs, `uv`/`pip` hashes, and model SHA-256/BLAKE3 manifest) into the repo—never run `ComfyUI-Manager` auto-update inside Kubernetes pods.
3. **Build Immutable OCI via Nix**: Build a read-only rootfs OCI image containing Python + PyTorch + pinned custom nodes, mounting `/models` (local NVMe PVC) and `/tmp/output` (`emptyDir`) as writable volumes.
4. **Sync Weights by Digest**: Run an init container that verifies local NVMe files against the workflow's digest manifest and fetches missing checkpoints from local MinIO or Cloudflare R2 before starting the `comfy-pack` BentoML server.

## Benchmarks, Performance & Operational Constraints

- **Model Footprint**: Modern 2026 diffusion stacks (e.g., FLUX.2 4B/9B, SDXL, Wan 2.1/2.2 video) range from `6 GB` to `24+ GB` per checkpoint+encoder bundle. Loading a `20 GB` checkpoint over `1 GbE` S3 CSI takes `~170 s` vs. `~4–6 s` from local PCIe Gen4 NVMe.
- **Talos Extension Lockstep**: Both `nvidia-open-gpu-kernel-modules` and `nvidia-container-toolkit` must match the exact NVIDIA driver version _and_ the exact Talos release tag; upgrading Talos without regenerating the Image Factory schematic breaks GPU scheduling until both extensions match.
- **Pod Security Admission**: The `gpu-operator` namespace requires `pod-security.kubernetes.io/enforce=privileged` on Talos, while the `comfyui` workload namespace itself can remain `baseline` or `restricted` (requesting only `nvidia.com/gpu: 1` via `runtimeClassName: nvidia`).

## Design Trade-Offs & Failure Modes

- **Custom-Node ABI Drift**: Unpinned custom nodes routinely break across PyTorch/CUDA minor bumps (`libcudart` / `xformers` / `triton` mismatches). Baking custom nodes into immutable Nix OCI layers shifts failures to CI build time instead of runtime pod crash-loops.
- **VRAM Fragmentation & OOM Kills**: Serving multiple `comfy-pack` workflows on a single 16–24 GB consumer GPU without queuing causes CUDA OOMs. Enforce `concurrency = 1` per GPU replica (or gate jobs through `Kueue` / `NATS JetStream`) and configure ComfyUI's `--lowvram` / `--reserve-vram` flags explicitly.
- **Talos Debuggability**: Because Talos has no SSH shell, capturing `nvidia-bug-report.sh` requires a privileged ephemeral debug pod (`docs.siderolabs.com`), and driver inspection relies on `talosctl get modules` and `talosctl dmesg`.
- **VRAM / GPU Sharing Limits**: Consumer NVIDIA cards lack official SR-IOV vGPU licensing; for multi-tenant homelab sharing, use time-slicing or job-level queuing (`Kueue`) rather than attempting unsupported vGPU host drivers on Talos.

## Cross-Platform, Wasm & Android Implications

- Because `comfy-pack` exposes a clean HTTP/JSON `POST /generate` API (and optional webhook/async job status), heavy CUDA/ROCm inference remains strictly on Linux/Talos GPU workers while **Wasm browser apps**, **Android**, and CLI tools invoke the same thin REST contract without any Python or GPU runtime locally.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Cluster**: Run `ComfyUI` + `comfy-pack` as a declarative Kubernetes deployment on Talos GPU nodes with local NVMe PVCs backed by Cloudflare R2 / MinIO weight mirrors, keeping GPU workers reproducible via Nix flakes and Talos Image Factory schematics.
- **`ROC Arcade` & `Super`**: Generate sprite sheets, concept art, and tile textures reproducibly from versioned `.cpack.zip` workflows with deterministic seeds and BLAKE3-hashed outputs stored in `id` / `iroh-blobs`.
- **`Launchpad` & `id`**: Expose `comfy-pack` behind `Launchpad` auth/quotas (and `id` identity tokens) so creative tools and agents call a stable, typed `/generate` endpoint rather than raw ComfyUI WebSockets.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Talos v1.14 NVIDIA OSS extension names (`nvidia-open-gpu-kernel-modules`, `nvidia-container-toolkit`), version lockstep requirement, GPU Operator `>= v26.3.1` floor, `gpu-operator` privileged PSA label, and GB10 proprietary requirement are verified from `docs.siderolabs.com`. `comfy-pack` `.cpack.zip` format, I/O node types, and BentoML `/generate` endpoint are verified from `github.com/bentoml/comfy-pack`. AWS Bedrock SD 3.5 Legacy (`2026-11-09`) / EOL (`2027-05-09`) and `aws-samples/comfyui-on-eks` S3 CSI architecture are verified from `github.com/aws-samples/comfyui-on-eks` and `runflow.io`.
- **Vendor Claims**: `comfy-pack`'s "single-click" environment restoration assumes upstream PyPI/Hugging Face/Civitai URLs remain reachable; in air-gapped homelabs, an explicit local mirror is required.
- **Speculation / Design Targets**: The `~170 s` vs. `~4–6 s` checkpoint load comparison is a first-principles bandwidth calculation (`20 GB` at `1 GbE` vs. `4–5 GB/s` NVMe) that should be measured on actual homelab hardware with real safetensors mmap behavior.

## Primary Citations

- [Talos Documentation — NVIDIA GPU (OSS Drivers, Talos `v1.14`)](https://docs.siderolabs.com/talos/v1.14/configure-your-talos-cluster/hardware-and-drivers/nvidia-gpu)
- [GitHub — `bentoml/comfy-pack`: Locking, Packing & Deploying ComfyUI Workflows as REST APIs](https://github.com/bentoml/comfy-pack)
- [Runflow — ComfyUI Deploy: Self-Host vs. Serverless vs. Managed (Apr 20, 2026)](https://www.runflow.io/blog/comfyui-deploy-self-host-serverless-managed)
- [GitHub — `aws-samples/comfyui-on-eks`: S3 CSI Model Storage & Karpenter GPU Pools](https://github.com/aws-samples/comfyui-on-eks)
- [Cozystack Docs — NVIDIA vGPU & `vfio-pci` Passthrough vs. Container GPU Variants (Oct 29, 2026)](https://cozystack.io/docs/v1.7/virtualization/vgpu/)

## Related Research Catalog Entries

- [The Comfy Stack (`ComfyUI` in Production, 2026)](comfyui-deployment-stack-k8s-self-host-bento-comfy-pack-2026.md)
- [`ComfyUI` Subgraphs & Headless GPU Worker on Nix Homelab](comfyui-subgraphs-headless-gpu-worker-nix-homelab.md)
- [`Kueue` & DRA GPU Partitioning on Homelab](kueue-dra-gpu-partitioning-homelab.md)
- [Comfy-Org Headless GPU Worker Packaging on NixOS & Talos](../infra-and-databases/comfy-org-headless-gpu-worker-packaging-on-nixos-and-talos.md)
- [`Talos Linux` `v1.12`–`v1.14` Immutable K8s OS (2026)](../infra-and-databases/talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md)
