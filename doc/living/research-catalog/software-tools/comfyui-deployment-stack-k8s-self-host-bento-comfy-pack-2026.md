---
slug: comfyui-deployment-stack-k8s-self-host-bento-comfy-pack-2026
title: "The Comfy Stack (ComfyUI in Production, 2026): Self-Hosted GPU, Kubernetes (EKS/S3 CSI), BentoML comfy-pack & Air-Gapped Nodes"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - comfyui-homelab-kubernetes-talos-gpu-passthrough.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# The Comfy Stack (`ComfyUI` in Production, 2026): Self-Hosted GPU, Kubernetes (EKS/S3 CSI), BentoML `comfy-pack` & Air-Gapped Nodes

## Summary

In 2026 infrastructure parlance, the **"Comfy stack"** refers to deploying **ComfyUI**—the open-source node-graph workflow engine for diffusion/media models—from local laptop experimentation into reproducible API/GPU production. Teams choose among five architectures: **self-hosted GPU**, **serverless containers** (`runpod/worker-comfyui`), **managed platforms** (`Comfy Deploy`, `Salad`), **Workflow-as-a-Service** (BentoML **`comfy-pack`** exporting clean versioned REST APIs to Kubernetes), and **air-gapped on-prem nodes**.

## Architecture & Evolution

- **Same Binary, Different Surrounding Infrastructure (`runflow.io`, Apr 2026)**:
  - ComfyUI workflows serialize directly to API-callable JSON (`/prompt` endpoint).
  - **Self-Hosted GPU / Homelab**: Maximum control over custom nodes, LoRAs, and weights with zero vendor lock-in.
  - **BentoML `comfy-pack` (Kubernetes / BentoCloud)**: Wraps modified ComfyUI graphs (via `comfy-pack` input/output nodes) into standard versioned REST APIs with tracing and autoscaling so downstream callers never touch ComfyUI internals.
  - **Kubernetes Reference Architecture (`aws-samples/comfyui-on-eks`)**: Stores model weights in S3 mirroring `ComfyUI/models/` mounted via the **S3 CSI driver**, scales GPU nodes with **Karpenter**, pins ComfyUI commits + custom nodes in versioned container images, and fronts the UI/API with Ingress/CloudFront.
  - **Cloud Model Lifecycle Signal**: AWS Bedrock moved Stability AI's SD 3.5 Large, Stable Image Core, and Stable Image Ultra to Legacy on **November 9, 2026** (EOL May 9, 2027), underscoring why teams keep self-hosted open-weight ComfyUI pipelines.

## Design Trade-Offs & Failure Modes

- **Vendor API Lock-In vs. Ops Burden**: Managed hosts like `Comfy Deploy` eliminate GPU/queue ops but introduce proprietary APIs (requiring client rewrites if migrating off); `Salad`'s distributed consumer GPUs offer lower cost at higher latency/availability variance.
- **Custom-Node Supply-Chain & Reproducibility Risk**: Unpinned ComfyUI custom nodes frequently break across Python/PyTorch upgrades—production deployments must bake pinned Git commits + model digests into immutable container/Nix images.

## Cross-Platform, Wasm & Android Implications

- ComfyUI's browser UI + JSON API run over HTTP/WebSocket, decoupling heavy CUDA/ROCm GPU inference nodes from lightweight web/mobile clients.

## Concrete Relevance to `developing-today/code`

- **Homelab GPU & Asset Generation (`fleet`, ROC Arcade)**: Running pinned **[ComfyUI / `comfy-pack` on homelab GPU nodes](comfyui-homelab-kubernetes-talos-gpu-passthrough.md)** with S3/R2-mirrored model weights gives reproducible, air-gap-capable asset pipelines without cloud model deprecation risk.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Five ComfyUI deployment patterns (self-hosted, `runpod/worker-comfyui` `/run` & `/runsync`, `Comfy Deploy`, `Salad`, BentoML `comfy-pack` REST wrapper, local/on-prem/air-gapped), `aws-samples/comfyui-on-eks` S3 CSI + Karpenter + pinned Dockerfile architecture, and AWS Bedrock SD 3.5 / Stable Image Legacy date (`2026-11-09`, EOL `2027-05-09`) are verified from `runflow.io` (Apr 20, 2026) and `github.com/aws-samples/comfyui-on-eks`.

## Primary Citations

- [Runflow — ComfyUI Deploy: Self-Host vs. Serverless vs. Managed (`comfy-pack`, `Comfy Deploy`, `Salad`, Apr 20, 2026)](https://www.runflow.io/blog/comfyui-deploy-self-host-serverless-managed)
- [GitHub — `aws-samples/comfyui-on-eks`: S3 CSI Model Storage, Karpenter GPU Pools & Bedrock Legacy Note](https://github.com/aws-samples/comfyui-on-eks)
- [AWS Architecture Blog — Deploy ComfyUI on EKS Elastically](https://aws.amazon.com/blogs/architecture/deploy-stable-diffusion-comfyui-on-aws-elastically-and-efficiently/)
