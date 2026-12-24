---
slug: comfyui-headless-linux-rocm-and-nix-deployment-for-homelab
title: "Reproducible Headless Linux ComfyUI (v0.45+, ROCm/CUDA, extra_model_paths.yaml) Nix/K8s Deployment for Homelab"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-org-stack-2026-exact-naming-comfyui-v045-comfy-desktop-v119-comfy-cli-v124-and-comfy-registry-2026.md
---

# Reproducible Headless Linux `ComfyUI` (`v0.45+`, ROCm/CUDA, `extra_model_paths.yaml`) Nix/K8s Deployment for Homelab

## Starter Summary

Applies [the verified Nov 2026 `Comfy Org` stack (`ComfyUI v0.45.0`, `comfy-cli v1.24.0`, `Comfy Registry`, `ROCm 7.2`, `extra_model_paths.yaml`)](comfy-org-stack-2026-exact-naming-comfyui-v045-comfy-desktop-v119-comfy-cli-v124-and-comfy-registry-2026.md) to a locked-down headless homelab GPU service.

## Key Questions for `r2` Promotion

1. **Pinned Custom Nodes**: Lock `Comfy Registry` node versions & hashes so container rebuilds never drift.
2. **Reverse-Proxy Auth & NetworkPolicy**: Keep `ComfyUI` bound to loopback/pod-local and front it with mTLS/OIDC.

## Primary Citations

- [BFWR — `ComfyUI` Install Guide 2026](https://www.bestfreewebresources.com/comfyui-install-guide-2026)
