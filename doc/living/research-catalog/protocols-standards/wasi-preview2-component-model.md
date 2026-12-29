---
created: 2026-12-20
last-modified: 2026-12-26
revision: 3
---

# WASI 0.2 / 0.3 & the WebAssembly Component Model

- **Status:** `Deep Research Complete`
- **Category:** `protocol-standard`
- **Lane:** `lane-3-languages-apps-runtimes`
- **Slug:** `wasi-preview2-component-model`
- **Tracking Issue(s):** `#20785`, `#28438`, `#28444`, `#28659`, `#28665`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`zkvm-lockstep-replay-formats.md`](../topics-concepts/zkvm-lockstep-replay-formats.md), [`bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md`](../software-tools/bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md)
- **Last Researched At:** `2026-12-20`
- **Last Updated:** `2026-12-26`
- **Next Refresh At:** `2027-03-20`

## 1. Overview

The **WebAssembly Component Model** and **WASI (WebAssembly System Interface)** standardize typed, language-neutral module composition and capability-based sandboxing. Using **WIT (WebAssembly Interface Types)** and the **Canonical ABI**, components written in Rust, Roc, Go, Python, or JS exchange rich values (records, variants, lists, resources, streams, and futures) across strict memory-isolation boundaries with zero implicit ambient authority. On **June 11, 2026**, the WASI Subgroup formally ratified **WASI 0.3.0**, rebasing WASI onto native Component Model async primitives (`async func`, `stream<T>`, `future<T>`) and resolving the ergonomic and performance bottlenecks of WASI 0.2's poll-based `wasi:io` layer.

## 2. Architecture & Specification Evolution (WASI 0.2 -> WASI 0.3)

### Core Component Model Guarantees

- **WIT Contracts & Shared-Nothing Composition:** Define strongly typed records, variants, streams, and resources imported/exported between host and guest without hand-rolled linear-memory ABIs. Each component encapsulates its own linear memory and tables, preventing cross-module memory corruption.
- **Explicit Capability Virtualization:** A guest component receives only the exact WIT interfaces linked by the host (no ambient filesystem, clock, random, or network access).
- **Fuel & Memory Metering:** Hosts (e.g., Wasmtime) enforce deterministic instruction-fuel and linear-memory ceilings so untrusted validators terminate safely.
- **Incremental Migration:** WASI 0.3 builds directly on WASI 0.2 rather than breaking it; a 0.3 host can run both versions side by side and polyfill 0.2 imports at the boundary.

### What Changed in WASI 0.3 (Ratified June 11, 2026)

| Dimension                 | WASI 0.2 (`wasi:io` / Preview 2)                                  | WASI 0.3 (Component Model Async)                                                                                                   |
| :------------------------ | :---------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------- |
| **Async Execution Model** | Readiness-based (`resource pollable`, `epoll`/`kqueue` emulation) | **Completion-based** (analogous to Linux `io_uring` & Windows `IOCP`/`IoRing`)                                                     |
| **WIT Signatures**        | Three-step `start-foo` / `subscribe` / `finish-foo` ceremony      | Native `async func`, `stream<T>`, and `future<T>` in the Canonical ABI                                                             |
| **Ownership Semantics**   | Borrowable `pollable` handles                                     | `stream<T>` and `future<T>` are **owned handles** (transfer ownership across boundaries; cannot be borrowed)                       |
| **Stream Error Status**   | Ambiguous terminal error reporting on partial reads               | `tuple<stream<u8>, future<result<_, error-code>>>` — terminal future resolves independently of how much of the stream was consumed |
| **Scheduling Authority**  | Guest-side poll loops                                             | **Host runtime drives scheduling** across arbitrarily chained component boundaries                                                 |
| **HTTP Worlds**           | Single incoming/outgoing handler shape                            | Reorganized into `wasi:http/service` and `wasi:http/middleware`                                                                    |

## 3. Runtime & Toolchain Status (Late 2026)

- **Wasmtime:** Wasmtime 45 runs the WASI 0.3 release candidate; **Wasmtime 46** ships **WASI 0.3.0** with Component Model Async enabled by default.
- **Language Bindings:** Because `async func`, `stream<T>`, and `future<T>` live in the Canonical ABI, bindings generators (`wit-bindgen`) map them directly to idiomatic Rust `async fn`, Go goroutines (parked at the ABI boundary without blocking other goroutines), and JS Promises.
- **Spec Stability:** WASI 0.3.0 is a ratified, stable release with bi-monthly patch releases (`0.3.x`); binaries compiled against 0.3.0 are guaranteed forward compatibility on 0.3+ hosts.

## 4. Design Trade-Offs & Failure Modes

- **Canonical ABI Serialization Overhead:** Lifting and lowering strings, lists, and nested records across component boundaries copies data between linear memories. Fine-grained chatty calls (e.g., per-pixel or per-matrix-element) regress badly; design WIT interfaces around coarse-grained batches or `stream<u8>` chunks.
- **Deterministic Fuel vs. Async Concurrency:** Native async improves I/O-bound workloads (HTTP middleware, streaming blobs), but pure deterministic validators (replay verification, game rules) should remain **synchronous pure-compute WIT worlds** with zero I/O imports so fuel metering and replay determinism stay trivial to audit.
- **Adapter & Binary Size Overhead:** Legacy WASI Preview 1 toolchains require `wasm-tools` adapter modules that inflate `.wasm` binary size; targeting native Component Model toolchains directly avoids adapter bloat.

## 5. Concrete Relevance to `developing-today/code`

- **Pure Roc -> Wasm Validators (`#28438`, `#28444`, `#28665`):** Define a minimal, zero-I/O WIT world for `pkgs/id` validators so historical game/document runs remain deterministically verifiable by pinned validator object IDs across host upgrades. See `pkgs/id/platforms/fantasy-console/` (profile declarations), `pkgs/id/examples/roc-*/` (Roc host platforms such as `roc-world` and `roc-web-wasm`), `doc/roc-arcade-program/research/04-shared-libraries-and-utilities-gaps.md`, and [`id-run-v1.md`](id-run-v1.md).
- **Streaming Local-First Tools & Middleware:** WASI 0.3's `stream<u8>` + terminal `future<result<_, error-code>>` maps cleanly onto streaming BLAKE3/Bao blob verification and Launchpad/Super plugin pipelines without buffering whole payloads in guest linear memory.
- **Cross-Runtime Portability:** Keeping `id` guest components strictly WIT-compliant allows identical binaries to run in Wasmtime, browser workers, and [Cloudflare `workerd`](../software-tools/cloudflare-workerd.md) (via JS/Component shims).

## 6. Related Entities for Recursive Discovery

- [`bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md`](../software-tools/bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md) — streaming verified Wasm validator binaries by hash.
- `wfp-dynamic-dispatch-isolation` (queued Pass 2 discovery) — multi-tenant isolate sandboxing tradeoffs.
- `nix-cross-compilation-sysroots` — reproducible `wasm32-wasip2` / `wasm32-wasip3` builds in Nix.

## 7. Primary Sources

- Bytecode Alliance, _WASI 0.3 Launched_ by Bailey Hayes & Yosh Wuyts (2026-06-11): https://bytecodealliance.org/articles/WASI-0.3
- WebAssembly Component Model Book, _Async, Streams, and Futures_: https://component-model.bytecodealliance.org/design/async.html
- VaultTools, _WASI 0.3 Ships Native Async for WebAssembly_ (2026-03-20): https://vault-tools.com/news/wasi-03-webassembly-native-async-local-processing-2026/

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-23): Upgraded to `Deep Research Complete` with ratified WASI 0.3.0 (June 2026) completion-based async, linked Bao verified-streaming and `id-run-v1.md`, and clarified `pkgs/id/platforms/fantasy-console/` vs. `pkgs/id/examples/roc-*/`.
- r3 (2026-12-26): Deduplicated conflicting status/metadata headers, consolidated reversed duplicate sections and duplicate H1, and removed broken relative links to nonexistent `wasmtime-cranelift-runtime.md`.
