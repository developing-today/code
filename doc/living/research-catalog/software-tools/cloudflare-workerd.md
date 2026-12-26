---
created: 2026-12-20
last-modified: 2026-12-26
revision: 3
---

# Cloudflare `workerd` & Durable Objects Platform

- **Slug:** `cloudflare-workerd`
- **Category:** `software-tool`
- **Lane:** `lane-3-languages-apps-runtimes`
- **Status:** `Deep Research Complete`
- **Tracking Issue(s):** `#9935`, `#14866`, `#20785`, `#27686`, `#28444`
- **Related Entries:** [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md), [`declarative-cf-turso-deploy.md`](../crosscutting/declarative-cf-turso-deploy.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md), [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md)
- **Last Researched At:** `2026-12-21`
- **Last Updated:** `2026-12-26`
- **Next Refresh At:** `2027-03-20`

## 1. Overview

**`workerd`** is Cloudflare's open-source C++ / V8 JavaScript and WebAssembly isolate runtime (built on KJ and Cap'n Proto) powering Cloudflare Workers, **Durable Objects** (single-threaded stateful actors with embedded SQLite and WebSocket hibernation), **D1** (managed SQLite), **R2** (zero-egress S3-compatible object storage with jurisdiction constraints), KV, Queues, Workflows, Dynamic Worker Loaders, and Cron Triggers. It also runs standalone or as an experimental cluster over an object-store bucket for local development and self-hosting.

Unlike container-per-request serverless runtimes, `workerd` multiplexes thousands of untrusted JS/Wasm isolates inside a single OS process with sub-millisecond cold starts and deterministic API evolution governed by **Cap'n Proto compatibility dates** (`compatibility-date.capnp`).

## 2. Runtime Architecture, Compatibility Dates & Security Model

- **Zero-Breakage Runtime Pinning & API Footgun:** Every Worker pins a `compatibility_date` (mapped to feature flags in `src/workerd/io/compatibility-date.capnp`) so runtime upgrades never break older deployments. **Critical API footgun:** uploading a Worker via the Workers Script/Versions API _without_ an explicit `compatibility_date` silently defaults to `2021-11-02` (pre-flag baseline) — always pin a current `compatibility_date` in `wrangler.jsonc` and API metadata.
- **Default Node.js Compatibility (August 4, 2026 Milestone):** For `compatibility_date >= 2026-08-04`, `workerd` enables **`nodejs_compat` and `nodejs_compat_v2` by default** — combining native C++/V8 implementations of core Node.js APIs with Wrangler's `unenv` polyfills and explicit non-functional import stubs (opt-out requires `no_nodejs_compat` + `no_nodejs_compat_v2`).
- **Stateless Workers, RPC & Wasm Execution:** Supports strongly typed inter-Worker RPC (`WorkerEntrypoint`) and ahead-of-time compiled WebAssembly modules (`WebAssembly.Module` / `Instance`), while blocking dynamic `WebAssembly.compile` of arbitrary untrusted bytes at runtime for security/Spectre mitigation.
- **Stateful Actors & R2 Jurisdictions:** SQLite-backed Durable Objects (`"storage": "sqlite"` in `wrangler.json`) provide strongly consistent per-entity state co-located with compute and WebSocket hibernation; R2 supports jurisdiction headers (`eu`, `fedramp` where entitled) for regional data residency.
- **Self-Hosted Sandbox Boundary:** Upstream `cloudflare/workerd` explicitly warns that standalone `workerd` is **not a hardened sandbox** against V8/runtime implementation bugs; running untrusted user code in self-hosted `workerd` requires an outer VM or microVM isolation boundary.

## 3. Design Trade-Offs & Failure Modes

- **Comparable Systems:** Fly.io Machines, Deno Deploy, and AWS Lambda + DynamoDB. Strengths: sub-millisecond isolate warm starts, co-located DO SQLite + WebSockets, zero egress on R2, and browser-standard Wasm + JSPI alignment.
- **No Dynamic Runtime Wasm Compilation:** Because `workerd` prohibits runtime `WebAssembly.compile` of user-supplied bytes, dynamic user-authored Roc/Wasm validator execution must either run via pre-deployed Workers/Workers for Platforms dispatch namespaces (paid entitlement) or offload to a native [Wasmtime](../protocols-standards/wasi-preview2-component-model.md) host.
- **Storage & Bundle Ceilings:** Practical 10 GB per-DO SQLite/D1 shard ceiling; **Cloudflare Pages** enforces a **25 MiB per-file limit** (catching unstripped Godot 4.7.2 Wasm builds at 39.5 MB); non-functional Node.js stubs allow npm packages to import cleanly but throw at runtime if invoked.
- **Account Entitlement Gates:** Features such as Workers for Platforms (`dispatch_namespaces`) and `fedramp` R2 jurisdictions require explicit account-plan entitlements (fail-closed HTTP 403 otherwise).

## 4. Concrete Relevance to `developing-today/code`

- **Live Account Topology:** Account `234b866b99ce2b142d7963d8d139cbfa` runs 36 Workers (including `id-launchpad`, `id-explorer`, `atlas-search`, `fleet-hosted`, `pm-service`), 18 D1 DBs, 13 R2 buckets, 8 KV namespaces, and 3 Queues.
- **Entitlement Boundary Verified:** `dispatch_namespaces` (Workers for Platforms) returned HTTP 403 `code 10121` (not enabled on this account), reinforcing the decision to keep dynamic untrusted Roc validator execution in local/Fleet Wasmtime sandboxes rather than relying on dynamic Worker dispatch.
- **Compatibility Date Hygiene:** New Workers provisioned in Wave 3+ (including `id-hosted-worker`, `#27686`, with `id-hosted-tenancy` D1 and US/EU R2 buckets) should set `compatibility_date >= 2026-08-04` and omit redundant `nodejs_compat` flags.

## 5. Primary Sources

- [Cloudflare Changelog — Node.js compatibility is now enabled by default (2026-08-04)](https://developers.cloudflare.com/changelog/post/2026-08-04-nodejs-compat-default/)
- [Cloudflare Workers Docs — Node.js compatibility (updated 2026-08-12)](https://developers.cloudflare.com/workers/runtime-apis/nodejs/)
- [Cloudflare Workers Docs — Compatibility Dates & API Default Footgun (April 2026)](https://developers.cloudflare.com/workers/configuration/compatibility-dates/)
- [GitHub — `cloudflare/workerd` (Self-Hosting, SQLite DOs & Sandbox Boundary)](https://github.com/cloudflare/workerd)
- [`cloudflare/workerd` Source — `compatibility-date.capnp`](https://github.com/cloudflare/workerd/blob/main/src/workerd/io/compatibility-date.capnp)
- Related topics: Cloudflare Containers, Hyperdrive, Dynamic Worker Loaders, Workflows & Queues, WebSocket Hibernation API, and Wasm Component Model in the browser (`jco` & JSPI).

## Change log

- r1 (2026-12-20): Active baseline entry covering live account topology and Wave 3 deployment context.
- r2 (2026-12-21): Upgraded to `Deep Research Complete` with Cap'n Proto compatibility-date architecture, August 4, 2026 default `nodejs_compat`/`nodejs_compat_v2` milestone, `2021-11-02` API upload footgun, `workerd` self-hosted sandbox boundary warning, and `WorkerEntrypoint` RPC notes.
- r3 (2026-12-26): Consolidated duplicated metadata, sections 1–2, and split Change log blocks, and removed two broken links to nonexistent `rust-wasm-component-model-jco-browser-shims.md`.
