---
slug: rust-zig-roc-stable-abi-dll-boundaries
title: "DLL Dynamic Linking & Stable ABI Boundaries for Rust, Zig, and Roc (extern C, crABI, stabby, WASI)"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - ../protocols-standards/crabi-stabby-safe-rust-abi.md
  - ../protocols-standards/wasi-preview2-component-model.md
  - roc-2026-zig-compiler-rewrite-platform-abi.md
  - openblas-0333-vs-faer-oxiblas-2026.md
---

# DLL Dynamic Linking & Stable ABI Boundaries for Rust, Zig, and Roc (`extern "C"`, `crABI`, `stabby`, WASI)

## Summary

Across **Rust**, **Zig**, and **Roc**, dynamic linking (`.so`, `.dylib`, `.dll`) and plugin boundaries remain anchored on the **C ABI (`extern "C"`)**. Rust intentionally keeps `extern "Rust"` unstable to preserve struct-field reordering, niche optimizations, and MIR-to-LLVM lowering freedom; meanwhile, ecosystem crates (**`stabby`**, **`abi_stable`**) and the **`crABI`** research effort target safer Rust-to-Rust `dlopen` plugins, while **WASI Preview 2 (WIT Component Model)** increasingly replaces native `dlopen` for untrusted or cross-language extensions.

## Architecture & Evolution

- **Why `extern "Rust"` Remains Unstable**: Freezing Rust's default ABI would permanently block layout optimizations (such as enum niche packing and field reordering) and standard-library internal evolution. Even with `#[repr(C)]`, generics monomorphize at compile time, meaning dynamic linking cannot eliminate generic instantiation overhead the way incremental compilation and fast linkers (`wild`, `mold`, `rust-lld`) do.
- **The C ABI Lingua Franca**:
  - **Zig**: Shares the C ABI natively, imports C headers directly, and exports C-ABI functions with zero glue—making it ideal for cross-compiling shared libraries across 40+ targets without Docker.
  - **Roc**: Uses a strict C ABI boundary between pure Roc application code (`roc_app_main`) and imperative Rust/Zig/C hosts (see [Roc 2026 Zig Rewrite](roc-2026-zig-compiler-rewrite-platform-abi.md)).
  - **Rust**: Exposes `cdylib` targets via `#[repr(C)]` + `extern "C"`, or uses **`abi_stable`** / **`stabby`** for ergonomic `dlopen` plugins with ABI-checked vtables, tagged unions, and safe trait objects (see [`crABI` & `stabby` starter draft](../protocols-standards/crabi-stabby-safe-rust-abi.md)).
- **`crABI` Research Track**: Led by Mara Bos and Jonathan Dönszelman, `crABI` explores an opt-in, safe-language ABI richer than C (supporting slices, niche-aware enums, and explicit ownership conventions) without freezing `extern "Rust"` or `std` internals.

## Design Trade-Offs & Failure Modes

- **Cross-DLL Allocator & Panic UB**: Allocating memory in one `.so`/`.dll` and freeing it in another (with different allocators or CRT runtimes) causes heap corruption; unwinding a Rust panic across an `extern "C"` boundary is Undefined Behavior (use `extern "C-unwind"` only when both sides agree, or catch panics at the FFI boundary and return status codes).
- **Symbol Collisions & `DllMain` Hazards**: Static-linking C/Assembly libraries into multiple plugins can collide on global symbols or Windows `DllMain` (as seen in [OpenBLAS 0.3.33](openblas-0333-vs-faer-oxiblas-2026.md) renaming its static `DllMain` to `OpenBLASDllMain`). Always control symbol visibility (`-fvisibility=hidden`, linker version scripts) and explicit `soname` versioning.
- **Native `dlopen` vs. WASI Component Model**: Native `dlopen` gives zero-overhead shared memory and SIMD access (essential for GPU drivers, audio plugins, and BLAS), but offers **zero fault or security isolation**—a single null dereference crashes the host process. For untrusted plugins or cross-language extensions, [WASI Preview 2 Component Model](../protocols-standards/wasi-preview2-component-model.md) provides memory isolation and typed WIT interfaces at a modest call-boundary cost.

## Cross-Platform, Wasm & Android Implications

- **Android**: Native Rust/Zig/Roc libraries ship as `.so` files loaded via JNI (`System.loadLibrary`) or UniFFI; keeping the exported C/JNI surface minimal reduces both R8 keep-rule bloat and ABI maintenance across `arm64-v8a` / `x86_64`.
- **Wasm**: Dynamic linking in Wasm (`dylink.0`) is still niche compared to static linking or WIT component composition.

## Concrete Relevance to `developing-today/code`

- **Plugin Boundary Policy (`id`, `fleet`, `launchpad`)**: Use **WASI/WIT** for untrusted or multi-language extensions; use a minimal **`extern "C"` + handle/slice** boundary (with explicit `free` callbacks and panic catching) for trusted in-process native hosts (Roc arcade platforms, audio/GPU backends, Android JNI/UniFFI). Avoid relying on `extern "Rust"` dynamic linking across separately compiled binaries.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Rust's deliberately unstable `extern "Rust"` ABI, `abi_stable`/`stabby` crates for `dlopen` plugins, Mara Bos / Jonathan Dönszelman's `crABI` research project, Zig's first-class C ABI sharing, and OpenBLAS's `OpenBLASDllMain` rename are documented in Rust/Zig/OpenBLAS community and release sources.
- **Open / Speculative**: Whether `crABI` reaches formal Rust RFC stabilization within the next 2–3 years vs. WIT/Component Model absorbing most cross-language plugin use cases.

## Primary Citations

- [Status of the Rust ABI & crABI Discussion](https://www.reddit.com/r/rust/comments/1hnblpt/status_of_the_rust_abi_and_what_is_going_to/)
- [Rust Dynamic Linking (`stabby`, `abi_stable`, `crABI`) Discussion](https://news.ycombinator.com/item?id=44925466)
- [Zig 0.16 C Interop & ABI Sharing](https://blog.codercops.com/blog/zig-0-16-language-replacing-c-2026)
- [OpenBLAS Releases (`OpenBLASDllMain` Symbol Collision Fix)](https://github.com/OpenMathLib/OpenBLAS/releases)
