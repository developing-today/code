---
title: "Cloudflare `cf` CLI (`cloudflare.config.ts`) & Durable Object Facets Sandbox for `Launchpad` (Starter)"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
---

# Cloudflare `cf` CLI (`cloudflare.config.ts`) & Durable Object Facets Sandbox for `Launchpad` (Starter)

> **Status**: `r1` starter draft seeded from [Cloudflare 2026 Platform Shift](./cloudflare-cf-cli-dynamic-workers-durable-object-facets-and-containers-2026.md).

## Goal
Standardize new `developing-today/code` Cloudflare Workers/Containers/R2 deployments on **`cf` + `cloudflare.config.ts`** and prototype a **Supervisor Durable Object + Facet** sandbox (`bindings.workerLoader()`, isolated per-facet SQLite) for untrusted user/plugin apps in `Launchpad` (extending [DO SQLite & R2 Iceberg Tiering](./do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter.md)).

## Open Design Questions
- Verify Node.js toolchain pinning in Nix flakes for `cloudflare.config.ts` (given Bun is unsupported).
- Measure cold-start and SQLite isolation limits when spawning multiple Dynamic Worker Facets under a single Supervisor DO.
