---
slug: comfy-cli-and-mcp-workflow-reproducibility-for-homelab-gpus
title: "Running Reproducible comfy-cli & Comfy MCP Subgraph Pipelines on Homelab GPUs"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - comfy-stack-exact-naming-and-architecture-2025-2026-comfyui-comfy-desktop-133-comfy-cli-mcp-subgraphs-and-agpl-licensing-2026.md
---

# Running Reproducible `comfy-cli` & `Comfy MCP` `Subgraph` Pipelines on Homelab GPUs

## Starter Summary

Applies [the verified `Comfy-Org` stack (`ComfyUI`, `Comfy Desktop`, `comfy-cli`, `Comfy MCP`, `Subgraphs`)](comfy-stack-exact-naming-and-architecture-2025-2026-comfyui-comfy-desktop-133-comfy-cli-mcp-subgraphs-and-agpl-licensing-2026.md) to git-versioned GPU asset pipelines on the Threadripper homelab cluster.

## Key Questions for `r2` Promotion

1. **Shared Model Storage**: Mount checkpoints once over `LINSTOR`/NFS so isolated `4.85 GB+` `ComfyUI` builds avoid duplicating multi-GB weights.
2. **CI Determinism**: Verify `comfy-cli --json` + pinned seeds produce reproducible outputs across local GPUs and `--where` cloud runs.

## Primary Citations

- [Comfy Official — `comfy-cli` & `Comfy MCP`](https://comfy.org/cli/)
