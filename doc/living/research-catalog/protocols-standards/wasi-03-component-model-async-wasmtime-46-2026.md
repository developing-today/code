---
slug: wasi-03-component-model-async-wasmtime-46-2026
title: "WASI 0.3 (Preview 3, Jun–Aug 2026) & Wasmtime 45/46: Completion-Based Canonical ABI Async"
category: protocols-standards
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - wasi-http-03-middleware-world-edge.md
  - ../crosscutting/latency-ladder.md
---

# WASI `0.3` (Preview 3, Jun–Aug 2026) & Wasmtime `45`/`46`: Completion-Based Canonical ABI Async

## Summary

Ratified on **June 11, 2026** (**`WASI 0.3.0`**) and extended on **August 11, 2026** (**`WASI 0.3.1`**, adding `map<K, V>`, `implements`, and `external-id`), **WASI 0.3** moves asynchronous I/O out of `wasi:io`'s clunky `pollable` readiness loop directly into the **WebAssembly Component Model Canonical ABI** (`async func`, owned `stream<T>`, and `future<T>`). With **Wasmtime `46`** shipping Component Model Async enabled by default (and `jco` right behind), polyglot Wasm components can compose natively async HTTP, socket, and filesystem pipelines with `0.2`–`1ms` cold starts.

## Architecture & Evolution

- **Completion-Based Canonical ABI Async**:
  - Adds `async func`, `stream<T>`, and `future<T>` as first-class Canonical ABI primitives. Unlike resource handles, `stream<T>` and `future<T>` are owned values transferred across component boundaries (never borrowed).
  - **Host-Driven Scheduling**: The host runtime—not individual guest components—schedules awaiting tasks across multi-hop component chains (`Component A -> Component B -> Host`) using a completion-based model matching Linux `io_uring` and Windows IOCP/IoRing (while allowing `epoll`/`kqueue` readiness emulation when needed).
  - **Reversed Write Direction**: Instead of WASI `0.2`'s `get-stdout() -> output-stream` + `subscribe`/`poll`, WASI `0.3` passes a `stream<u8>` into `write-via-stream` and returns a `future<result<_, error-code>>` that resolves on completion.
- **Dramatic Interface Simplification**:
  - **[`wasi:http`](wasi-http-03-middleware-world-edge.md)**: Eliminates 8 separate request/response/body/trailer/outparam resources in favor of unified `request` and `response` with `stream<u8>` bodies and `future` trailers; `handle: async func(request) -> result<response, error-code>`; replaces `proxy` with `service` plus a first-class **`middleware`** world (both importing and exporting the handler).
  - **Sockets & CLI**: Consolidates 7 socket interfaces into 2 (`types` containing `tcp-socket`/`udp-socket` + `ip-name-lookup`), drops the `network` resource (world-level capability), and stabilizes `wasi:cli/exit-with-code`.
- **Runtime & Toolchain Readiness (H2 2026)**:
  - **Wasmtime `45`** runs the RC; **Wasmtime `46`** enables WASI `0.3.0` Component Model Async by default. `jco` (JS) has full support; guest toolchains (Rust, Go, JS, Python) are rolling out native `async` bindings.

## Design Trade-Offs & Failure Modes

- **Guest Toolchain Lag**: While the spec and Wasmtime `46` are stable, idiomatic `0.3` guest bindings across every language are still rolling out through late 2026—expect brief dual-targeting with `wasm32-wasip2`.
- **Not a Container Replacement**: Wasm components excel at `0.2`–`1ms` cold-start, `1`–`10 MB` RAM plugins, edge middleware, and polyglot sandboxes (vs. `100ms`–`2s` / `50`–`200 MB` containers), not arbitrary legacy Linux daemons.

## Cross-Platform, Wasm & Android Implications

- One compiled WASI `0.3` component runs identically in Rust/Wasmtime Linux/macOS/Android hosts, `jco` Node/browser runtimes, and Kubernetes (`SpinKube` / `WasmCloud`).

## Concrete Relevance to `developing-today/code`

- **Plugin & Agent Sandbox ABI (`launchpad`, `super`, `id`, ROC Arcade)**: WASI `0.3`'s `middleware` world and owned `stream<T>`/`future<T>` ABI provide a clean, memory-safe, sub-millisecond sandbox boundary for user plugins, untrusted agent tools, and polyglot Roc/Rust/TS modules.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASI 0.3.0` (`2026-06-11`) and `0.3.1` (`2026-08-11`) release dates, Canonical ABI `async func`/`stream<T>`/`future<T>` semantics, completion-based scheduling, `wasi:http` `service`/`middleware` worlds, socket consolidation, `Wasmtime 45`/`46` and `jco` support are verified from `wasi.dev` and `bytecodealliance.org`. Cold-start/memory comparison figures (`0.2`–`1ms`, `1`–`10 MB`) are secondary benchmark ranges from CoderCops (Mar 2026) and should be measured on our own components.

## Primary Citations

- [WASI.dev — WASI 0.3 Release Notes (`0.3.0` & `0.3.1`)](https://wasi.dev/releases/wasi-p3)
- [Bytecode Alliance — WASI 0.3 Launched (Jun 11, 2026)](https://bytecodealliance.org/articles/WASI-0.3)
- [WebAssembly Component Model FAQ](https://component-model.bytecodealliance.org/reference/faq.html)
- [CoderCops — WASI 0.3 Server-Side WebAssembly Overview (Mar 7, 2026)](https://blog.codercops.com/blog/wasi-03-native-async-webassembly-server-2026)
