---
title: "Cloudflare 2026 Platform Shift: `cf` CLI (`cloudflare.config.ts`), Dynamic Workers Durable Object Facets, Containers & R2"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "cloudflare"
  - "workers"
  - "durable-objects"
  - "facets"
  - "cf-cli"
  - "containers"
  - "r2"
---

# Cloudflare 2026 Platform Shift: `cf` CLI (`cloudflare.config.ts`), Dynamic Workers Durable Object Facets, Containers & R2

## Executive Summary

Across 2026, Cloudflare reshaped its developer and stateful-edge platform around three major primitives:

1. **Cloudflare CLI (`cf`) & Typed `cloudflare.config.ts`** (Sep–Dec 2026): Now recommended over Wrangler for all new projects, unifying **2,900+ schema-generated Cloudflare API commands** (zones, DNS, storage, security, Workers, Containers) with a TypeScript config file (`defineConfig()`, `defineWorker()`, `defineContainer()`, `with { type: "cf-worker" }` import attributes, `cf cli search`, and `cf migrate`) ([Cloudflare CLI Docs](https://developers.cloudflare.com/cf/), [Programmatic Configuration Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/)).
2. **Dynamic Workers & Durable Object Facets** (Apr–Dec 2026): Enables safely executing untrusted or AI-generated dynamic code inside isolated **Facets** (`this.ctx.facets.get()`) backed by per-facet SQLite databases co-located inside a **Supervisor** Durable Object—without letting dynamic code read the supervisor's own SQLite database ([Durable Object Facets Docs](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/), [Cloudflare Blog, Apr 13, 2026](https://blog.cloudflare.com/durable-object-facets-dynamic-workers)).
3. **Cloudflare Containers + Workflows Durable Agents + R2 Operational Polish**: Tight coupling of Containers to Durable Object exports via `defineContainer()`, native static-asset subpath serving (`assets.basePath`, Nov 11, 2026 in `cf 1.0.0-beta.13+` / Wrangler `4.148.0+`), and R2 dashboard bulk bucket/folder deletion with bucket-lock enforcement ([Workers Changelog](https://developers.cloudflare.com/changelog/product/workers/2/), [Durable AI Agents Docs](https://developers.cloudflare.com/workflows/get-started/durable-agents/), [R2 Release Notes](https://developers.cloudflare.com/r2/platform/release-notes/)).

This builds directly on [Cloudflare Durable Objects SQLite & R2 Iceberg (2026)](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md) and [Crossplane v2.5 vs. OpenTofu & Flux for Fleet/Cloudflare](./crossplane-v25-vs-opentofu-and-flux-for-fleet-talos-and-cloudflare-infra-2026.md).

## Technical Deep Dive

### 1. Three-Layer Isolation in Durable Object Facets

Per [Cloudflare Dynamic Workers Docs](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/), a Facet architecture cleanly separates control plane from tenant/plugin code:

- **Supervisor Class**: A normal SQLite-backed Durable Object (`exports.durableObject({ storage: "sqlite" })`) deployed by the platform operator.
- **Dynamic Code**: Loaded at runtime via `bindings.workerLoader()`, exporting a class extending `DurableObject`.
- **Facet Instance**: Created via `this.ctx.facets.get()` inside the supervisor. Each facet receives its own isolated SQLite database stored alongside the supervisor inside the same Durable Object—the dynamic code **cannot read the supervisor's database**, giving strong multi-tenant sandboxing with sub-millisecond local SQLite access.

### 2. `cf` CLI & `cloudflare.config.ts` vs. Wrangler

- **Compile-Time Binding Safety**: Cross-Worker bindings (`bindings.durableObject()`, `bindings.workflow()`) import another Worker's `defineWorker()` definition to validate export names at TypeScript compile time; `cf workers types` generates `.cloudflare/types/index.d.ts` ([Programmatic Config](https://developers.cloudflare.com/cf/projects/cloudflare-config/), [Durable Agents Docs](https://developers.cloudflare.com/workflows/get-started/durable-agents/)).
- **Static Asset Subpaths (`Nov 11, 2026`)**: `worker.assets.basePath` (or Wrangler `assets.base_path`) serves static builds from prefixes like `/blog` without restructuring output directories (`_headers`, `_redirects`, and `run_worker_first` use the full public path) ([Workers Changelog](https://developers.cloudflare.com/changelog/product/workers/2/)).
- **Runtime Caveat**: `cloudflare.config.ts` loading currently requires Node.js and is **not supported on Bun** ([Programmatic Config](https://developers.cloudflare.com/cf/projects/cloudflare-config/)).

### 3. Edge State Routing Pattern (KV vs. D1 vs. Durable Objects)

- **KV**: Eventual-consistent global config and read-heavy metadata caching.
- **D1**: Structured relational queries, tenant dashboards, and multi-row SQL joins.
- **Durable Objects (+ Facets & Containers)**: Single-threaded strongly consistent state, distributed locks, real-time rooms, and per-tenant isolated SQLite sandboxes ([Edge State Routing Analysis, Dec 2026](https://www.fraoula.co/post/dec21b19-cloudflare-workers-kv-vs-durable-objects-state)).

## Concrete Relevance to `Launchpad`, `id`, `Fleet`, and Cloudflare/Nix

- **Sandboxed User/Plugin Execution (`Launchpad` & ROC Arcade Web)**: Durable Object Facets let `Launchpad` host isolated per-user or per-room dynamic Workers with private SQLite storage under a trusted Supervisor DO (see [Cloudflare `cf` CLI & DO Facets Starter](./cloudflare-cf-cli-and-durable-object-facets-sandbox-for-launchpad-starter.md)).
- **Infra Standardization**: Adopt `cf` + `cloudflare.config.ts` for all new `developing-today/code` Workers/Containers/R2 projects (pinning Node.js in Nix devShells due to the Bun loader caveat) and use `assets.basePath` for multi-app subpath routing.

## References

- [Cloudflare CLI (`cf`) Documentation](https://developers.cloudflare.com/cf/)
- [Programmatic Configuration (`cloudflare.config.ts`)](https://developers.cloudflare.com/cf/projects/cloudflare-config/)
- [Durable Object Facets — Dynamic Workers Docs](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/)
- [Durable Objects in Dynamic Workers (Cloudflare Blog, Apr 13, 2026)](https://blog.cloudflare.com/durable-object-facets-dynamic-workers)
- [Cloudflare Workers Changelog](https://developers.cloudflare.com/changelog/product/workers/2/)
- [Build a Durable AI Agent — Cloudflare Workflows Docs](https://developers.cloudflare.com/workflows/get-started/durable-agents/)
- [Cloudflare R2 Release Notes](https://developers.cloudflare.com/r2/platform/release-notes/)
