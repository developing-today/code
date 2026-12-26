---
created: 2026-12-20
last-modified: 2026-12-23
revision: 2
---

# WASI Preview 2 & the WebAssembly Component Model

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Lane:** `lane-3-languages-apps-runtimes`
- **Status:** `Deep Research Complete`
- **Last Researched At:** `2026-12-20`
- **Next Refresh At:** `2027-03-20`
- **Tracking Issue(s):** `#20785`, `#28665`, `#28659`, `#28438`, `#28444`
- **Related Entries:** [`roc.md`](../software-tools/roc.md), [`wasmtime-cranelift-runtime.md`](../software-tools/wasmtime-cranelift-runtime.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`zkvm-lockstep-replay-formats.md`](../topics-concepts/zkvm-lockstep-replay-formats.md)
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

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-20): Upgraded to `Deep Research Complete` in Lane 3 Batch 003 with ratified WASI 0.3.0 (June 2026) completion-based async, `stream<T>`/`future<T>` Canonical ABI, Wasmtime 46 support, and `pkgs/id` WIT boundary guidance.
- **Wasmtime:** Wasmtime 45 runs the WASI 0.3 release candidate; **Wasmtime 46** ships **WASI 0.3.0** with Component Model Async enabled by default (see [Wasmtime & Cranelift](../software-tools/wasmtime-cranelift-runtime.md)).
- **Language Bindings:** Because `async func`, `stream<T>`, and `future<T>` live in the Canonical ABI, bindings generators (`wit-bindgen`) map them directly to idiomatic Rust `async fn`, Go goroutines (parked at the ABI boundary without blocking other goroutines), and JS Promises.
- **Spec Stability:** WASI 0.3.0 is a ratified, stable release with bi-monthly patch releases (`0.3.x`); binaries compiled against 0.3.0 are guaranteed forward compatibility on 0.3+ hosts.

## 4. Design Trade-Offs & Failure Modes

- **Canonical ABI Serialization Overhead:** Lifting and lowering strings, lists, and nested records across component boundaries copies data between linear memories. Fine-grained chatty calls (e.g., per-pixel or per-matrix-element) regress badly; design WIT interfaces around coarse-grained batches or `stream<u8>` chunks.
- **Deterministic Fuel vs. Async Concurrency:** Native async improves I/O-bound workloads (HTTP middleware, streaming blobs), but pure deterministic validators (replay verification, game rules) should remain **synchronous pure-compute WIT worlds** with zero I/O imports so fuel metering and replay determinism stay trivial to audit.
- **Adapter & Binary Size Overhead:** Legacy WASI Preview 1 toolchains require adapter modules that inflate `.wasm` binary size; targeting native Component Model toolchains directly avoids adapter bloat.

## 5. Concrete Relevance to `developing-today/code`

- **Pure Roc → Wasm Validators (`#28438`, `#28444`, `#28665`):** Define a minimal, zero-I/O WIT world for `pkgs/id` validators so historical game/document runs remain deterministically verifiable by pinned validator object IDs across host upgrades (see `pkgs/id/platforms/`, `doc/roc-arcade-program/research/04-shared-libraries-and-utilities-gaps.md`, and [id-run-v1](id-run-v1.md)).
- **Streaming Local-First Tools & Middleware:** WASI 0.3's `stream<u8>` + terminal `future<result<_, error-code>>` maps cleanly onto streaming BLAKE3/Bao blob verification and Launchpad/Super plugin pipelines without buffering whole payloads in guest linear memory.
- **Cross-Runtime Portability:** Keeping `id` guest components strictly WIT-compliant allows identical binaries to run in [Wasmtime](../software-tools/wasmtime-cranelift-runtime.md), browser workers, and [Cloudflare `workerd`](../software-tools/cloudflare-workerd.md) (via JS/Component shims).

## 6. Related Entities for Recursive Discovery

- `wasmtime-cranelift-runtime` (researched in Lane 3 Batch 003) — host embedding, Cranelift/Winch, pooling allocator.
- `nix-cross-compilation-sysroots` (starter draft in Lane 3 Batch 003) — reproducible `wasm32-wasip2` / `wasm32-wasip3` builds in Nix.
- `content-addressed-bao-merkle` (queued) — streaming verified Wasm validator binaries by hash.

## 7. Primary Sources

- Bytecode Alliance, _WASI 0.3 Launched_ by Bailey Hayes & Yosh Wuyts (2026-06-11): https://bytecodealliance.org/articles/WASI-0.3
- WebAssembly Component Model Book, _Async, Streams, and Futures_: https://component-model.bytecodealliance.org/design/async.html
- VaultTools, _WASI 0.3 Ships Native Async for WebAssembly_ (2026-03-20): https://vault-tools.com/news/wasi-03-webassembly-native-async-local-processing-2026/

## 3. Runtime & Toolchain Status (Late 2026)

| Dimension                 | WASI 0.2 (`wasi:io` / Preview 2)                                  | WASI 0.3 (Component Model Async)                                                                                                   |
| :------------------------ | :---------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------- |
| **Async Execution Model** | Readiness-based (`resource pollable`, `epoll`/`kqueue` emulation) | **Completion-based** (analogous to Linux `io_uring` & Windows `IOCP`/`IoRing`)                                                     |
| **WIT Signatures**        | Three-step `start-foo` / `subscribe` / `finish-foo` ceremony      | Native `async func`, `stream<T>`, and `future<T>` in the Canonical ABI                                                             |
| **Ownership Semantics**   | Borrowable `pollable` handles                                     | `stream<T>` and `future<T>` are **owned handles** (transfer ownership across boundaries; cannot be borrowed)                       |
| **Stream Error Status**   | Ambiguous terminal error reporting on partial reads               | `tuple<stream<u8>, future<result<_, error-code>>>` — terminal future resolves independently of how much of the stream was consumed |
| **Scheduling Authority**  | Guest-side poll loops                                             | **Host runtime drives scheduling** across arbitrarily chained component boundaries                                                 |
| **HTTP Worlds**           | Single incoming/outgoing handler shape                            | Reorganized into `wasi:http/service` and `wasi:http/middleware`                                                                    |

### What Changed in WASI 0.3 (Ratified June 11, 2026)

- **Shared-Nothing Composition:** Each component encapsulates its own linear memory and tables. Cross-component calls lift/lower values through the Canonical ABI rather than sharing raw pointers, preventing cross-module memory corruption.
- **Explicit Capability Virtualization:** A guest component imports only the exact WIT interfaces linked by the host (no ambient filesystem, clock, random, or network access).
- **Incremental Migration:** WASI 0.3 builds directly on WASI 0.2 rather than breaking it; a 0.3 host can host both versions side by side and polyfill 0.2 imports at the boundary.

### Core Component Model Guarantees

## 2. Architecture & Specification Evolution (WASI 0.2 → WASI 0.3)

On **June 11, 2026**, the WASI Subgroup formally ratified **WASI 0.3.0**, rebasing WASI onto native Component Model async primitives (`async func`, `stream<T>`, `future<T>`) and resolving the ergonomic and performance bottlenecks of WASI 0.2's poll-based `wasi:io` layer.
The **WebAssembly Component Model** and **WASI (WebAssembly System Interface)** standardize typed, language-neutral module composition and capability-based sandboxing. Using **WIT (WebAssembly Interface Types)** and the **Canonical ABI**, components written in Rust, Roc, Go, Python, or JS can exchange rich values (records, variants, lists, resources, streams, and futures) across strict memory-isolation boundaries with zero ambient authority.

- **Slug:** `wasi-preview2-component-model`

# WASI 0.2 / 0.3 & the WebAssembly Component Model

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked existing Bao verified-streaming and `id-run-v1.md` entries and clarified `pkgs/id/platforms/fantasy-console/` vs. `pkgs/id/examples/roc-*/` host platforms.
