# `rust-bindgen 0.73.2` & `cbindgen 0.29.3` vs. Diplomat & UniFFI for `id` & Roc C ABI

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

Across `developing-today/code`, where should we use raw **`rust-bindgen 0.73.2` / `cbindgen 0.29.3`** versus **Diplomat (`0.15`)** or **UniFFI**?

## Boundary Matrix

- **`rust-bindgen 0.73.2`**: Importing C/Zig headers into Rust (`libghostty-vt`, OpenBLAS, SDL3) with Rust 2024 `unsafe extern`, Clang 22 support, and `0.73.2` alignment/bitfield fixes.
- **`cbindgen 0.29.3`**: Exporting flat Rust `#[unsafe(no_mangle)]` C23 headers (`enum` sizing, `C-unwind`) to Zig/C hosts (e.g., Roc platforms).
- **Diplomat / UniFFI**: High-level cross-language SDKs (Kotlin/Android `id-android`, Swift, TypeScript/Wasm) where lifetime-safe wrappers matter more than raw C struct layouts.

## Related Research

- Primary deep dive: [`rust-bindgen` (`0.71`–`0.73.2`) & `cbindgen` (`0.28`–`0.29.3`, 2025–2026)](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
- Companion FFI research: [Diplomat (`0.12`–`0.15`) Zero-IDL Rust C-ABI FFI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
