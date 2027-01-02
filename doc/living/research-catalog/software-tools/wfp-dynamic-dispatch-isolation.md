---
created: 2026-12-23
last-modified: 2026-12-23
revision: 1
---

# Cloudflare Workers for Platforms Dynamic Dispatch Isolation

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#29321, #28659, #28660, #27686`
- **Related Entries:** [`cloudflare-workerd.md`](cloudflare-workerd.md), [`wasi-preview2-component-model.md`](../protocols-standards/wasi-preview2-component-model.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Cloudflare Workers for Platforms (WFP) uses dynamic dispatch namespaces to route requests from a trusted platform front-door Worker to thousands of isolated tenant/user Workers with per-dispatch CPU limits, custom outbound fetch interception, and separate secret/binding scopes.

## 2. Architecture / Mechanics / Specification

- **Dynamic Dispatch Binding:** The router Worker binds a `dispatch_namespace` (`env.DISPATCHER.get(userWorkerName, options, args)`), invoking each tenant script in its own V8 isolate with no shared memory or ambient credentials.
- **Outbound Worker Interception:** Attaching an `outbound` Worker to a dispatch call funnels every tenant `fetch()` through policy enforcement (allowlists, rate limits, auth injection, SSRF blocking).
- **Resource & Cost Controls:** Per-invocation `limits.cpuMs` and `limits.subRequests`, plus script tagging for batched updates, analytics, and per-tenant revocation.

## 3. State of the Art & Prior Art

- **Entitlement Gate:** Dynamic dispatch namespaces require the Workers for Platforms account entitlement (otherwise API calls return HTTP `403`, code `10121`).
- **Alternatives When Unentitled:** Sandboxed WebAssembly execution inside the host Worker (e.g., `roc-web-wasm` / WASI components with zero imports, matching `replay-worker`), or external container/microVM runners (Firecracker / Fly Machines) for untrusted native code.
- **Trade-offs:** V8 isolates offer millisecond cold starts and high density, but tie tenant code to the Workers runtime and paid WFP pricing tiers.

## 4. Related Entities for Recursive Discovery

- `v8-isolate-vs-wasm-sandbox` — threat-model and cold-start comparison for untrusted user validators and game scripts.
- `fedramp-r2-jurisdictions` — companion entitlement gate (`10003`) for compliant storage isolation.

## Supplemental: Relevance to `developing-today/code`

Directly tracks the live entitlement block recorded on `#28660` and `id-hosted-worker` (`https://id-hosted-worker.developing-today.workers.dev/v1/capabilities`, where `tenant_workers` fails closed on HTTP `403` code `10121`, alongside `fedramp` code `10003`). See `pkgs/id/hosted-worker/` and `doc/living/program-status-tracker/README.md`.

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).

## Living Roc Host ABI Cross-Reference

Sandboxed world execution and host-boundary isolation workloads under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `80dc417aff1d`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
