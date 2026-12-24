---
slug: wasi-03-and-031-jun-to-aug-2026-component-model-native-async-streams-futures-middleware-world-and-wasmtime-46-2026
title: "WASI 0.3 & 0.3.1 (Jun–Aug 2026): Native Async stream<T>/future<T> in the Component Model Canonical ABI, wasi:io Removal, HTTP middleware World & Wasmtime 46+ Default Support"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - wasi-03-wasmtime-46-middleware-plugins-for-launchpad-and-super.md
  - rust-190-to-193-sep-2025-to-jan-2026-default-lld-workspace-publish-musl-125-and-tls-global-allocators-2026.md
---

# `WASI 0.3` & `0.3.1` (Jun–Aug 2026): Native Async `stream<T>`/`future<T>` in the Component Model Canonical ABI, `wasi:io` Removal, HTTP `middleware` World & `Wasmtime 46+` Default Support

## Summary

Released on **June 11, 2026** (`WASI 0.3.0`) and **August 11, 2026** (`WASI 0.3.1`, adding `map<K, V>` and `implements`/`external-id`), **`WASI 0.3`** solved the `WASI 0.2` **"sandwich problem"** by pushing **`async func`, `stream<T>`, and `future<T>`** natively into the **WebAssembly Component Model Canonical ABI**—removing the entire `wasi:io` package, dramatically simplifying `wasi:http` (introducing composable **`service`** and **`middleware`** worlds), consolidating sockets from 7 interfaces to 2, and shipping **enabled by default in `Wasmtime 46+`** and `jco`. For polyglot plugin boundaries (`Rust` + `Roc` + `Zig`), `WASI 0.3` offers a memory-safe, async-composable alternative to fragile native `.so`/`.dll` ABIs.

## Architecture & Evolution

- **Solving the `WASI 0.2` "Sandwich Problem"**:
  - In `WASI 0.2`, async lived in `wasi:io/poll`; an intermediate component sitting between a producer and consumer had to actively poll to relay readiness, breaking wake-up chains.
  - In `WASI 0.3`, the host runtime owns scheduling and wake-up propagation via Canonical ABI `async lift`/`lower`, `stream<T>` (incremental byte/item delivery), and `future<result>` (completion status), cleanly supporting arbitrary multi-component chains.
- **Streamlined Standard Worlds (`0.3.0` -> `0.3.1`)**:
  - **`wasi:http`**: Replaced 8 verbose request/response/body resources with unified `request`/`response` (`stream<u8>` bodies + `future` trailers), replaced `proxy` with **`service`**, and added a first-class **`middleware`** world (both importing and exporting the async handler).
  - **`wasi:sockets`**: Consolidated 7 interfaces into `types` (`tcp-socket`, `udp-socket`) + `ip-name-lookup`, granted network access at the world level, replaced `start-*/finish-*` pairs with single `async func` calls, and added `connection-broken` (`EPIPE`).
  - **`wasi:cli`**: Promoted `exit-with-code(status-code: u8)` to stable `0.3`.

## Design Trade-Offs & Failure Modes

- **Component Boundary Copy Overhead vs. Native `.so`/`.dll`**: Crossing the Canonical ABI marshals typed values across isolated linear memories (safe, sandboxed, zero-UB, polyglot), which is ideal for HTTP middleware, auth plugins, and untrusted user extensions—whereas inner-loop SIMD math (`OpenBLAS`) or tight 60 FPS GPU loops still belong in native Rust/Zig or shared-memory buffers.
- **Breaking Jump from `WASI 0.2`**: Removing `wasi:io` and renaming `proxy` -> `service` means upgrading `WIT` bindings and pinning `Wasmtime >= 46`.

## Cross-Platform, Wasm & Android Implications

- Write a plugin once in Rust, Zig, Go, or Roc (targeting Component Model) and run it identically inside `Wasmtime 46+` on Linux/macOS/Windows/Android or `jco` in JavaScript/Cloudflare Workers.

## Concrete Relevance to `developing-today/code`

- **Safe Polyglot Plugins**: Design **[`WASI 0.3` (`Wasmtime 46+`) `middleware` plugins for `Launchpad` & `Super`](wasi-03-wasmtime-46-middleware-plugins-for-launchpad-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASI 0.3.0` (Jun 11, 2026) and `0.3.1` (Aug 11, 2026) release dates, removal of `wasi:io`, Canonical ABI `async lift`/`lower` + `stream<T>` + `future<T>`, `wasi:http` `service` & `middleware` worlds, `wasi:sockets` 7->2 consolidation + `connection-broken`, `wasi:cli/exit` `exit-with-code`, `0.3.1` `map<K, V>`, and default support in `Wasmtime 46+` & `jco` are verified directly from `wasi.dev/releases/wasi-p3`.

## Primary Citations

- [WASI Official — `WASI 0.3` & `0.3.1` Release Specification (Jun–Aug 2026, `Wasmtime 46+`)](https://wasi.dev/releases/wasi-p3)
- [WASI Official — Roadmap (`WASI 0.3` Native Async Overview)](https://wasi.dev/roadmap)
