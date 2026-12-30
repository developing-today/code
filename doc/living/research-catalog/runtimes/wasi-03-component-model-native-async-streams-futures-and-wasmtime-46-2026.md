---
slug: wasi-03-component-model-native-async-streams-futures-and-wasmtime-46-2026
title: "WASI 0.3 Ratified (Jun 11, 2026) & Wasmtime 46: Completion-Based Canonical ABI Async (stream<T>, future<T>) vs. C-ABI DLL Boundaries"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - wasi-03-wasmtime-46-plugin-abi-for-fleet-and-roc-arcade.md
  - android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026.md
---

# `WASI 0.3` Ratified (Jun 11, 2026) & `Wasmtime 46`: Completion-Based Canonical ABI Async (`stream<T>`, `future<T>`) vs. C-ABI `DLL` Boundaries

## Summary

Ratified on **June 11, 2026** by the Bytecode Alliance WASI Subgroup, **`WASI 0.3.0`** promotes **`async func`**, **`stream<T>`**, and **`future<T>`** into first-class **WebAssembly Component Model Canonical ABI** primitives using a runtime-scheduled, **completion-based** model (mirroring Linux `io_uring` and Windows `IOCP`)—shipping by default in **`Wasmtime 46+`** with Rust **`wasip3`** bindings and offering a memory-safe, sub-millisecond-cold-start alternative to brittle native C-ABI `DLL`/`cdylib` plugin boundaries.

## Architecture & Evolution

- **From `WASI 0.2` `pollable` Dance to Native Canonical ABI Async**:
  - `WASI 0.2` forced awkward `start-foo`/`finish-foo`/`subscribe` (`wasi:io/pollable`) state machines.
  - **`WASI 0.3.0`** lets WIT interfaces declare `async func(...) -> ...` directly, returning owned, non-borrowable `stream<T>` and `future<T>` handles whose ownership transfers cleanly across component boundaries.
  - Stream status errors are solved cleanly via `tuple<stream<u8>, future<result<_, error-code>>>`, decoupling stream termination status from read consumption.
  - The **host runtime** drives task scheduling across arbitrarily composed polyglot components (Rust, Go, JS, Python).
- **Runtime & Toolchain Snapshot (Late 2026)**:
  - **`Wasmtime 46+`**: Runs `WASI 0.3.0` components with Component Model Async enabled by default.
  - **Rust**: `wasip3` crate provides `0.3` bindings (`wasm32-wasip2` remains widespread for `0.2`).
  - **JavaScript (`jco`)**: Ships experimental `0.3` shim for Node.js; `WasmEdge`/`wazero` have partial support.

## Design Trade-Offs & Failure Modes

- **Guest Toolchain Lag**: As of late 2026, `WASI 0.1` and `0.2` remain far more widely supported across non-Rust/JS guest languages; verify target-language `0.3` readiness before mandating `0.3` for external plugin authors.
- **Not a Full Container Replacement**: Despite `0.2–1 ms` cold starts and `1–10 MB` memory overhead (vs. `100 ms–2 s` and `50–200 MB` for containers), WASI `0.3` complements rather than replaces Kubernetes/Docker for legacy POSIX/GPU workloads.

## Cross-Platform, Wasm & Android Implications

- Eliminates per-OS dynamic-linking hazards (Windows `.dll`, macOS `.dylib`, Linux `.so`, Android `16 KB` ELF `LOAD` alignment) for sandboxed plugins and polyglot extensions.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & `#28437` ROC Arcade**: Evaluate **[`WASI 0.3` (`Wasmtime 46` + `wasip3`) as a portable async plugin ABI for `Fleet` & `#28437` ROC Arcade](wasi-03-wasmtime-46-plugin-abi-for-fleet-and-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `WASI 0.3.0` ratification date (Jun 11, 2026), Canonical ABI `async func`/`stream<T>`/`future<T>` completion-based (`io_uring`/`IOCP`-style) model, `Wasmtime 46+` default support, Rust `wasip3` crate, and `jco` experimental `0.3` shim are verified from `bytecodealliance.org/articles/WASI-0.3`, `wasi.dev/releases`, and `component-model.bytecodealliance.org`.
- **Reported Estimates**: `0.2–1 ms` cold starts and `1–10 MB` RAM overhead vs. containers are reported by `blog.codercops.com`.

## Primary Citations

- [Bytecode Alliance — `WASI 0.3` Launched (Jun 11, 2026, Canonical ABI Async & `Wasmtime 46`)](https://bytecodealliance.org/articles/WASI-0.3)
- [WASI.dev — Official Releases (`WASI 0.3`, `Wasmtime 46`, `wasip3`, `jco`)](https://wasi.dev/releases)
- [WebAssembly Component Model FAQ (`WASI 0.3` Canonical ABI Primitives)](https://component-model.bytecodealliance.org/reference/faq.html)
- [CoderCops — `WASI 0.3` Native Async I/O for Server-Side WebAssembly (Mar 7, 2026)](https://blog.codercops.com/blog/wasi-03-native-async-webassembly-server-2026)
