---
slug: rust-plugin-abi-wasm-component-model-wit-vs-stabby-abi-stable-2026
title: "Rust Plugin ABI Boundaries (2025–2026): Wasm Component Model (WIT & Splicer) vs. Native dlopen (stabby/abi_stable) & wasm-bindgen"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - wasm-component-model-wit-plugin-abi-for-id-and-roc.md
  - ../crosscutting/native-abi-and-simd-safety.md
---

# Rust Plugin ABI Boundaries (2025–2026): `Wasm Component Model` (`WIT` & `Splicer`) vs. Native `dlopen` (`stabby`/`abi_stable`) & `wasm-bindgen`

## Summary

Because Rust deliberately lacks a version-independent native ABI, teams building extensible hosts (`id`, `Super`, `#28437` ROC Arcade) face a sharp architectural fork: **native `dlopen` (`stabby` / `abi_stable`)** for trusted, zero-copy speed; **`wasm-bindgen`** for pragmatic Rust-to-JS browser modules; or the **`Wasm Component Model` (`WIT` + Canonical ABI + `resource` handles)** for sandboxed, language-neutral plugins—augmented in Oct 2026 by **`Splicer`** (`arXiv:2610.38682`) for semantically-typed component interposition.

## Architecture & Evolution

- **Native Rust `dlopen` (`stabby`, `abi_stable`)**:
  - Stabilizes selected Rust data layouts (`#[repr(C)]` / custom trait-object vtables) so a Rust host can `dlopen` a Rust `.so`/`.dll`. Best when host and plugins are trusted native code needing zero-copy pointers.
- **`wasm-bindgen` (Browser-Specific)**:
  - Deeply integrated Rust <-> JS tooling (`web-sys`) with mature production ergonomics, but uses its own JS-glue ABI rather than a cross-language standard.
- **`Wasm Component Model` (`WIT` + Canonical ABI)**:
  - Core Wasm modules still export numeric functions and linear memory (`i32` + `realloc`), while **`WIT`** declares rich typed worlds (`list<u8>`, `string`, `record`, `variant`, `result<T, E>`, and capability **`resource` handles** passed as opaque IDs without copying host objects).
  - The **Canonical ABI** mechanically lowers/lifts values identically across toolchains (`cargo-component`, `wasm-tools component wit`, `wasmtime` on native, `jco transpile` for JS), enabling ahead-of-time **hostless composition** of multi-language components.
  - **`Splicer` (Oct 28, 2026, `arXiv:2610.38682`)**: First interposition framework for Wasm components preserving rich WIT types for security policy enforcement, proxying, and observability—benchmarked on a Wasm component port of DeathStarBench Hotel Reservation.

## Design Trade-Offs & Failure Modes

- **Canonical ABI Copy Overhead**: Passing large byte slices (`list<u8>`) across component linear memories copies data unless mediated via opaque **`resource` handles**.
- **Browser Transpilation Step**: Browser deployments of Wasm components still require `jco` transpilation (unlike native `wasm-bindgen`).
- **Native `dlopen` Blast Radius**: A single UB bug in a `stabby`/`abi_stable` plugin crashes or compromises the entire host process.

## Cross-Platform, Wasm & Android Implications

- A single `WIT`-defined `.wasm` plugin runs sandboxed on Linux servers (`wasmtime`), Android hosts, and browsers (`jco`), making it ideal for untrusted third-party extensions and `#28437` ROC Arcade cartridges.

## Concrete Relevance to `developing-today/code`

- **`id` & `#28437` ROC Arcade**: Evaluate **[`Wasm Component Model` (`WIT` + `resource` handles) as the untrusted plugin ABI](wasm-component-model-wit-plugin-abi-for-id-and-roc.md)** while reserving native `dlopen`/static linking for trusted first-party engines.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `stabby`/`abi_stable` for Rust `dlopen`, `wasm-bindgen` vs. `Wasm Component Model` (`WIT` worlds, Canonical ABI lowering/lifting, `cargo-component`, `wasm-tools component wit`, `wasmtime`, `jco`, hostless composition), opaque `resource` handles, and `Splicer` (`arXiv:2610.38682`, Oct 28, 2026, DeathStarBench Hotel Reservation port) are verified from cited primary docs and arXiv.

## Primary Citations

- [arXiv `2610.38682` — `Splicer`: Portable, Sandboxed Tooling with WebAssembly Components (Oct 28, 2026)](https://arxiv.org/html/2610.38682)
- [WebAssembly-Wasm Guide — `Wasm Component Model` & `WIT` Bindings vs. `wasm-bindgen`](https://www.webassembly-wasm.com/js-wasm-interop-memory-management/wasm-component-model-and-wit-bindings/)
- [Enzo Lombardi / Rustaceans — A Plugin System for Rust Using WebAssembly Components (`WIT` + `wasmtime`, May 6, 2025)](https://medium.com/rustaceans/a-plugin-system-for-rust-but-not-only-using-webassembly-26bb3d327c10)
