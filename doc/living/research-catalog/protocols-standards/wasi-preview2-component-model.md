---
created: 2026-12-20
last-modified: 2026-12-23
revision: 2
---

# WASI Preview 2 & the WebAssembly Component Model

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28665, #28659, #28438, #28444`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`zkvm-lockstep-replay-formats.md`](../topics-concepts/zkvm-lockstep-replay-formats.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

WASI Preview 2 and the WebAssembly Component Model standardize typed cross-language module interfaces using WIT (WebAssembly Interface Types), enabling capability-based sandboxing with zero implicit ambient authority.

## 2. Architecture / Mechanics / Specification

- **WIT Contracts:** Define strongly typed records, variants, streams, and resources imported/exported between host and guest without hand-rolled linear-memory ABIs.
- **Capability Isolation:** A guest component receives only the virtualized handles explicitly linked by the host (no ambient filesystem, clock, or network).
- **Fuel & Memory Metering:** Hosts (e.g., Wasmtime) enforce deterministic instruction-fuel and linear-memory ceilings so untrusted validators terminate safely.

## 3. State of the Art & Prior Art

- **Strengths:** Language-neutral portability (Rust, Roc, Go, JS), explicit permission manifests, reproducible execution across server/browser/edge runtimes.
- **Trade-offs:** Component Canonical ABI adds lift/lower serialization overhead compared to raw Wasm core imports; older toolchains require `wasm-tools` adapters.

## 4. Related Entities for Recursive Discovery

- [`bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md`](../software-tools/bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md) — streaming verified Wasm validator binaries by hash.
- `wfp-dynamic-dispatch-isolation` (queued Pass 2 discovery) — multi-tenant isolate sandboxing tradeoffs.

## Supplemental: Relevance to `developing-today/code`

Directly informs `pkgs/id` pure Roc->Wasm guest validator contracts (`#28438`, `#28444`) and pinning exact validator object IDs so historical runs remain verifiable across upgrades. See `pkgs/id/platforms/fantasy-console/` (profile declarations), `pkgs/id/examples/roc-*/` (Roc host platforms such as `roc-world` and `roc-web-wasm`), `doc/roc-arcade-program/research/04-shared-libraries-and-utilities-gaps.md`, and [`id-run-v1.md`](id-run-v1.md).

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked existing Bao verified-streaming and `id-run-v1.md` entries and clarified `pkgs/id/platforms/fantasy-console/` vs. `pkgs/id/examples/roc-*/` host platforms.
