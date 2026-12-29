# WASI 0.3.0 Native Async, Wasmtime 46+, `jco` & Rust 1.100 `wasm32-wasip3` (Late-2026 Refresh)

- **Slug**: `wasmtime-component-model-wasi-03-async-and-jco-2026-refresh`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Extism v1.12 to Wasmtime 48 LTS (2025-2026): Plugin Pool, Fuel & Component Model](./extism-v112-to-wasmtime-48-lts-2025-2026-wasm-plugin-pool-fuel-helm4-and-component-model-tradeoffs-2026.md)
  - [wasm-tools, wasm-smith & Wasmtime Component Model Linker Pipeline (2026)](./wasm-tools-wasm-smith-and-wasmtime-component-model-linker-pipeline-2026.md)
  - [Rust 1.95 to 1.100.1 (2026 Refresh): Never Type, Cargo Publish Age & Parallel Frontend](./rust-195-to-1100-1-2026-refresh-never-type-cargo-publish-age-c-variadics-algebraic-fp-and-parallel-frontend-2026.md)
  - [Starter: WASI 0.3.0 Completion-Based Async & `wasm32-wasip3` Plugin ABI for id & Fleet](./wasi-03-completion-async-and-wasip3-plugin-abi-starter.md)

## Executive Summary

On **June 11, 2026**, the WASI Subgroup formally ratified **WASI `0.3.0`** — rebasing WASI onto **Component Model Native Async** with `stream<T>`, `future<T>`, and `async func` as first-class Canonical ABI primitives ([WASI 0.3 Launched](https://bytecodealliance.org/articles/WASI-0.3), [Migrating from WASI 0.2 to WASI 0.3](https://component-model.bytecodealliance.org/design/migrating-to-p3.html), [Component Model FAQ](https://component-model.bytecodealliance.org/reference/faq.html)).

By December 2026, the full toolchain is now usable without Nightly hacks: **Wasmtime 46+** ships WASI `0.3.0` and `component-model-async` enabled by default, **`wit-bindgen 0.46+`** generates native async bindings via its `async` feature, **`jco`** supports all of WASI `0.3` for browser/JS hosting, and **Rust `1.100`** (released November 12, 2026) ships the Tier 2 `wasm32-wasip3` target on stable Rust ([Migrating to P3](https://component-model.bytecodealliance.org/design/migrating-to-p3.html)).

## Architecture & WASI 0.2 -> 0.3 Interface Shifts (Verified)

### Completion-Based Async & Runtime-Driven Scheduling

- **Owned Handles (`stream<T>`, `future<T>`)**: Passing a `stream<T>` or `future<T>` across a component boundary transfers ownership (unlike WIT resources, they cannot be borrowed).
- **Completion-Based Model**: Mirrors Linux `io_uring` and Windows IOCP/IoRing rather than `epoll`/`kqueue` readiness polling; the **host runtime** drives task scheduling across arbitrarily many composed component boundaries, eliminating the WASI 0.2 "async sandwich problem" ([WASI 0.3 Launched](https://bytecodealliance.org/articles/WASI-0.3)).
- **Independent Stream Status**: Reads return `tuple<stream<u8>, future<result<_, error-code>>>`, so callers learn whether a stream completed cleanly even without draining every byte.

| WASI 0.2 (`wasi:io`)                                                                   | WASI 0.3 (Component Model Native Async)                                            | Impact                                         |
| -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------- |
| `resource pollable` + `poll(list<pollable>)`                                           | `future<T>` + runtime `await`                                                      | **`wasi:io` package removed entirely**         |
| `resource input-stream` / `output-stream`                                              | `stream<u8>` (read or write end)                                                   | Zero boilerplate `subscribe()` loops           |
| `start-foo` / `finish-foo`                                                             | `foo: async func(...)`                                                             | Direct idiomatic `async fn` in Rust/JS/Go      |
| `wasi:http` (9 resources: incoming/outgoing request/response/body, trailers, outparam) | **2 resources (`request`, `response`)** with `stream<u8>` bodies + trailers future | Dramatic reduction in WIT & adapter complexity |
| `wasi:sockets` (`network` resource + 7 interfaces + accept loop)                       | Consolidated `types` + `ip-name-lookup`; TCP listen returns `stream<tcp-socket>`   | Cleaner composable networking                  |
| `wasi:clocks` (`wall-clock`, `datetime`)                                               | Renamed to `system-clock`, `instant`                                               | Minor mechanical rename                        |

## Design Trade-Offs & Relevance to `developing-today/code` (`id`, Fleet, ROC Arcade)

- **Cleanest Plugin & Sandbox ABI Yet**: For **id** and **Fleet** extensions that perform streaming HTTP, Iroh/NATS I/O, or long-running tool calls, WASI `0.3.0` removes the manual `pollable` multiplexing boilerplate that made WASI `0.2` async plugins painful, while running identically in **Wasmtime 46+** (server/desktop) and **`jco`** (browser).
- **Stay Lean for ROC Arcade**: Real-time 60 Hz deterministic game cartridges do **not** need async I/O inside their frame step; keep ROC Arcade's hot-loop cartridge ABI synchronous and reserve WASI `0.3.0` for asynchronous host plugins, asset fetchers, and agent tools.

## Primary Citations

1. [WASI 0.3 Launched (Bytecode Alliance, June 11, 2026)](https://bytecodealliance.org/articles/WASI-0.3) — Ratification of WASI `0.3.0`, `stream<T>`/`future<T>`/`async func`, completion-based scheduling, Wasmtime 46+ and `jco` support.
2. [Migrating from WASI 0.2 to WASI 0.3 (Component Model Docs)](https://component-model.bytecodealliance.org/design/migrating-to-p3.html) — Removal of `wasi:io`, `wasi:http` 9 -> 2 resource collapse, `wasi:sockets` `stream<tcp-socket>`, `wit-bindgen 0.46+`, Rust `1.100` stable `wasm32-wasip3` (Nov 12, 2026).
3. [Component Model FAQ (Bytecode Alliance)](https://component-model.bytecodealliance.org/reference/faq.html) — Canonical ABI async primitives overview.
