---
slug: wasi-03-and-031-jun-aug-2026-component-model-native-async-streams-futures-and-http-middleware-2026
title: "WASI 0.3.0 & 0.3.1 (Jun–Aug 2026): Component Model Native async func, stream<T>/future<T> Canonical ABI, Solving the Sandwich Problem & HTTP middleware World"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - wasi-03-wit-middleware-and-plugin-abi-for-launchpad-and-super.md
---

# `WASI 0.3.0` & `0.3.1` (Jun–Aug 2026): Component Model Native `async func`, `stream<T>`/`future<T>` Canonical ABI, Solving the Sandwich Problem & HTTP `middleware` World

## Summary

Released on **June 11, 2026** (`0.3.0`) and **August 11, 2026** (`0.3.1`), **`WASI 0.3`** rebases WebAssembly System Interface onto the **Component Model's native Canonical ABI async primitives** (`async func`, `stream<T>`, `future<T>`), finally solving `WASI 0.2`'s cross-component **"sandwich problem"** (`A -> B -> Host` dropped readiness wake-ups). Together with a dramatically simplified **`wasi:http`** (unified `request`/`response` + first-class **`service`** and **`middleware`** worlds), consolidated **`wasi:sockets`** (7 interfaces -> 2), and `0.3.1`'s **`map<K, V>`** type, `WASI 0.3` offers a typed, sandboxed, cross-language ABI boundary that eliminates raw C `dlopen`/DLL plugin fragility across Rust, Zig, and Roc.

## Architecture & Evolution

- **Canonical ABI Native Async (`WASI 0.3.0`, Jun 11, 2026)**:
  - Replaces `WASI 0.2`'s `wasi:io` pollable resources with first-class **`future<T>`** and **`stream<T>`** values in the Component Model itself, enabling zero-boilerplate async composition across nested components (`A -> B -> Host`).
  - **Write Direction Flip**: Instead of obtaining an `output-stream` to push into, callers pass a `stream<u8>` directly to `write-via-stream(data: stream<u8>) -> future<result<_, error-code>>` across `stdout`, `stderr`, files, and TCP.
- **Simplified `wasi:http`, `wasi:sockets` & `wasi:cli`**:
  - **`wasi:http`**: Eliminated 8 separate incoming/outgoing request/response/body/trailer resources in favor of unified `request`/`response` with `stream<u8>` bodies + `future` trailers, `handle: async func(request) -> result<response, error-code>`, and **`service`** + **`middleware`** worlds (importing and exporting the handler for composable request pipelines).
  - **`wasi:sockets`**: Consolidated 7 interfaces into 2 (`types` with `tcp-socket`/`udp-socket` + `ip-name-lookup`), removed the `network` resource (granted at world level), collapsed `start-connect`/`finish-connect` into single `async func` calls, and added `connection-broken` (`EPIPE`).
  - **`wasi:cli`**: Promoted `exit-with-code(u8)` to stable.
- **`WASI 0.3.1` (Aug 11, 2026)**:
  - Adopted Component Model **`map<K, V>`**, `implements`, and `external-id` annotations.

## Design Trade-Offs & Failure Modes

- **Ecosystem Migration Lag (`0.2` -> `0.3`)**: Production runtimes (`Wasmtime`, Cloudflare Workers, Spin) and guest toolchains (`wit-bindgen`, `cargo-component`, Zig/Roc) transition incrementally—target `WASI 0.2` for immediate production deploys while designing new WIT plugin interfaces for `0.3` `async func` + `stream<T>`.
- **Not a Drop-In Replacement for Zero-Copy Shared Memory**: Component Model isolation copies/lifts values across linear memories; keep ultra-hot inner loops (`OpenBLAS` GEMM, `60 Hz` pixel framebuffers) inside a single component or memory-mapped host buffer.

## Cross-Platform, Wasm & Android Implications

- A single `.wasm` `WIT` component runs sandboxed identically on Linux servers (`Launchpad`/`Super`), macOS/Windows desktops, Android (`Wasmtime`), and edge workers—without platform-specific `.so`/`.dll`/`.dylib` ABI mismatches or `16 KB` ELF page-size pitfalls.

## Concrete Relevance to `developing-today/code`

- **Safe Plugin & Middleware ABI**: Design **[a `WASI 0.3` `WIT` `middleware` & plugin ABI for `Launchpad` and `Super`](wasi-03-wit-middleware-and-plugin-abi-for-launchpad-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASI 0.3.0` (Jun 11, 2026) and `WASI 0.3.1` (Aug 11, 2026) release dates, native Canonical ABI `async func`/`stream<T>`/`future<T>`, sandwich problem resolution, write-direction flip, `wasi:http` (`service` & `middleware` worlds, `size-exceeded` header error), `wasi:sockets` (7 -> 2 consolidation, `connection-broken` `EPIPE`), `wasi:cli/exit-with-code`, and `0.3.1` `map<K, V>`/`implements`/`external-id` are verified directly from `wasi.dev/releases/wasi-p3`.

## Primary Citations

- [WASI Official Release Notes — `WASI 0.3.0` (Jun 11, 2026) & `WASI 0.3.1` (Aug 11, 2026)](https://wasi.dev/releases/wasi-p3)
