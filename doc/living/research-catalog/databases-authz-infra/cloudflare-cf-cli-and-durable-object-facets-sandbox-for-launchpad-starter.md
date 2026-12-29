---
title: "Cloudflare `cf` CLI (`cloudflare.config.ts`) & Durable Object Facets Sandbox for `Launchpad`"
lane: "databases-authz-infra"
batch: "lane4-b064"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# Cloudflare `cf` CLI (`cloudflare.config.ts`) & Durable Object Facets Sandbox for `Launchpad`

> **Status**: `r2` research article promoted from the `r1` starter draft seeded by [Cloudflare 2026 Platform Shift](./cloudflare-cf-cli-dynamic-workers-durable-object-facets-and-containers-2026.md) and extending [DO SQLite & R2 Iceberg Tiering](./do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter.md).

## Executive Summary

Cloudflare's typed **`cf` CLI (`cloudflare.config.ts`)** replaces unstructured Wrangler TOML/JSON files and fragile ordered Durable Object migration histories with strongly typed TypeScript configuration (`defineConfig`, `defineWorker`, `defineContainer`, `bindings.*`, `exports.durableObject({ storage: "sqlite" })`, and `triggers.*`) ([Cloudflare `cloudflare.config.ts` Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/)). Paired with **Durable Object Facets** (open beta on the Workers Paid plan), `Launchpad` can run untrusted user or plugin apps inside isolated child V8 isolates that each own a private co-located SQLite database under a **Supervisor Durable Object**, with egress disabled via `globalOutbound: null` and zero-data-loss hot code swaps via `ctx.facets.abort(name, reason)` ([Durable Object Facets Docs](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/), [Cloudflare DO Facets Blog](https://blog.cloudflare.com/durable-object-facets-dynamic-workers/)). Critically for our Nix flakes, **`cf` requires Node.js LTS or active Node.js releases and explicitly does not support Bun**—and because almost all `cf` commands load the nearest `cloudflare.config.ts`, Node.js LTS pinning is mandatory.

## Evidence Classification

### Verified Facts (Primary Sources)

- **Typed `cloudflare.config.ts` Schema**: Updated `2026-09-29`, `cloudflare.config.ts` exports `defineConfig(...)` with `defineWorker`, `defineContainer`, typed `bindings.*` (including `bindings.workerLoader()`, `r2`, `d1`, `kv`, `durableObject`, `queue`, `workflow`, `secretsStoreSecret`, `vpcService`, and `flagship`), `triggers.*` (`fetch`, `queue`, `scheduled`, `email`, `connect` for TCP/UDP), and `with { type: "cf-worker" }` import attributes. `exports.durableObject({ storage: "sqlite" })` replaces sequential migration arrays with declarative lifecycle states: `created`, `deleted`, `renamed`, `expecting-transfer`, and `transferred` ([`cloudflare.config.ts` Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/)).
- **Runtime & Module Constraints (Answers Open Design Question #1)**: `cf` supports the latest **Node.js LTS** and active Node.js releases; **Bun is explicitly unsupported** (`cloudflare.config.ts` loading is not supported on Bun). Because most `cf` commands—including API commands—load the nearest `cloudflare.config.ts`, projects must:
  1. Pin Node.js LTS in Nix devShells and CI (`nodejs_22` or current LTS).
  2. Set `"type": "module"` in `package.json`.
  3. Use explicit `.ts` file extensions on local imports (otherwise Node throws `ERR_MODULE_NOT_FOUND`).
  4. Include `.cloudflare/types` and `"allowImportingTsExtensions": true` in `tsconfig.json` ([`cloudflare.config.ts` Docs](https://developers.cloudflare.com/cf/projects/cloudflare-config/)).
- **Three-Layer Durable Object Facets Sandbox**: Open beta on the Workers Paid plan (docs updated `2026-12-08`; announcement `2026-04-13`). A **Supervisor DO** (`storage: "sqlite"`) loads dynamic code via `this.env.LOADER.get(codeId, ...)` (setting `globalOutbound: null` to block arbitrary outbound network access) and instantiates a named child **Facet** via `this.ctx.facets.get(name, async () => ({ class: worker.getDurableObjectClass("App") }))`. Each named facet receives its own isolated SQLite database co-located inside the parent DO and cannot read the supervisor's or sibling facets' databases. Lifecycle control exposes `get(name, cb)`, `abort(name, reason)` (shuts down the facet and invalidates stubs while **preserving** its SQLite state—enabling safe hot code upgrades), and `delete(name)` (permanently wipes the facet's SQLite storage) ([Durable Object Facets Docs](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/), [Cloudflare DO Facets Blog](https://blog.cloudflare.com/durable-object-facets-dynamic-workers/)).
- **Cold-Storage SQLite Export**: Added `2026-12-22` in `cf` `v1.0.0+` (with `--bookmark` and `--timestamp` point-in-time recovery up to 30 days back in `v1.2.0+`), `cf durable-objects export` downloads a DO's SQLite database + WAL directly from cold storage **without waking the Durable Object**. Rate limits are **2 concurrent exports** and **10 exports per 60 seconds per account**, and automation scripts must inspect the `incomplete: true` response flag before trusting an export ([Durable Objects Changelog](https://developers.cloudflare.com/changelog/product/durable-objects/)).

### Vendor Claims

- Cloudflare's Facets announcement reports that V8 isolate facets load **~100x faster** and consume **~1/10th the memory** compared to container-based sandboxes ([Cloudflare DO Facets Blog](https://blog.cloudflare.com/durable-object-facets-dynamic-workers/)).

### Speculation & Unverified Local Assumptions

- Exact cold-start latency, memory ceiling, and maximum concurrent active facet count inside a single Supervisor DO under `Launchpad` multi-tenant workloads have **not** yet been measured in our Cloudflare account.
- Whether `cf durable-objects export` exports child facet SQLite tables alongside or separately from the parent Supervisor DO database requires direct verification against a live Workers Paid test deployment.

## Nix Flake & Sandbox Reference Pattern

### 1. Nix Flake Pinning Checklist for `cf`

- Export a dedicated Node.js LTS toolchain in `devShells` (do **not** route `cf` through Bun shims).
- Enforce `package.json` `"type": "module"`, `tsconfig.json` `"allowImportingTsExtensions": true` + `.cloudflare/types`, and lint against extensionless relative imports in `cloudflare.config.ts`.
- Keep `cf` CLI version pinned `>= 1.2.0` so point-in-time `cf durable-objects export --bookmark` / `--timestamp` works uniformly across backup jobs.

### 2. Supervisor DO + Facet Isolation Lifecycle

| Operation                      | API Call                                                 | Storage Effect                                  | Security / Isolation Property                                                             |
| ------------------------------ | -------------------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------- |
| Spawn / reuse tenant plugin    | `this.ctx.facets.get(name, loaderCb)`                    | Creates or attaches private per-facet SQLite DB | Co-located in parent DO; cannot access supervisor or sibling facet DBs                    |
| Block plugin network egress    | `this.env.LOADER.get(id, { ..., globalOutbound: null })` | None                                            | Prevents SSRF and arbitrary outbound fetches from untrusted plugin code                   |
| Hot-upgrade plugin code        | `this.ctx.facets.abort(name, "upgrade")` then `get(...)` | **Preserves** facet SQLite DB                   | Invalidates live stubs cleanly before loading new module version                          |
| Offboard / purge tenant plugin | `this.ctx.facets.delete(name)`                           | **Permanently deletes** facet SQLite DB         | Deterministic tenant data erasure without tearing down Supervisor DO                      |
| Cold backup / audit snapshot   | `cf durable-objects export --timestamp ...`              | Read-only cold SQLite + WAL dump                | Does not wake DO; must check `incomplete: true` and respect 2-concurrent / 10-per-60s cap |

## Open Verification Matrix (Answering Open Design Question #2)

1. **Fan-out & Cold-Start Benchmark**: Spawn `1`, `10`, `50`, and `100` distinct named facets under one Supervisor DO, measuring p50/p99 `facets.get()` latency, `abort()`-to-restart latency, and total DO memory pressure.
2. **SQLite Isolation & Export Check**: Confirm cross-facet SQLite isolation under adversarial queries and verify how `cf durable-objects export` captures (or excludes) child facet databases when `incomplete: false`.
3. **Egress Lockdown Verification**: Assert `globalOutbound: null` blocks `fetch()` and TCP `connect()` inside a facet while allowing capability-scoped RPC back to the Supervisor DO.

## Concrete Relevance to `developing-today/code`

- **Launchpad**: Primary target. Standardize new Workers, Containers, and R2 deployments on `cf` + `cloudflare.config.ts` with declarative `storage: "sqlite"` DO lifecycles, and build Launchpad's untrusted user/plugin app runtime on the Supervisor DO + Dynamic Worker (`globalOutbound: null`) + Facet pattern. Pair `cf durable-objects export` with [DO SQLite & R2 Iceberg Tiering](./do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter.md) for cold archival without waking idle tenant DOs.
- **`id`**: `id` services can consume `cf durable-objects export` snapshots (checking `incomplete: true`) for offline verification or backup auditing without disturbing live `Launchpad` edge state.
- **Roc**: Untrusted Roc-compiled WebAssembly modules hosted inside `Launchpad` Dynamic Worker facets can persist per-app state in isolated facet SQLite databases while remaining strictly egress-blocked (`globalOutbound: null`).
- **Super**: Super can orchestrate tenant rollout and revocation by issuing Supervisor DO `abort()` calls for atomic code upgrades and `delete()` calls for tenant offboarding, backed by typed `cloudflare.config.ts` infrastructure definitions.
- **Fleet**: `Fleet` batch jobs and Nix CI runners that deploy or back up `Launchpad` environments must pin Node.js LTS (never Bun) for `cf` commands and enforce rate-limit backoff around the 2-concurrent / 10-per-60s `cf durable-objects export` quota.

## Primary Sources

- [Cloudflare `cf` CLI `cloudflare.config.ts` Documentation](https://developers.cloudflare.com/cf/projects/cloudflare-config/)
- [Cloudflare Durable Object Facets Documentation](https://developers.cloudflare.com/dynamic-workers/usage/durable-object-facets/)
- [Cloudflare Blog: Durable Object Facets & Dynamic Workers](https://blog.cloudflare.com/durable-object-facets-dynamic-workers/)
- [Cloudflare Durable Objects Changelog (`cf durable-objects export`)](https://developers.cloudflare.com/changelog/product/durable-objects/)
