# `rust-bindgen` (`0.71`–`0.73.2`) & `cbindgen` (`0.28`–`0.29.3`, 2025–2026): Rust 2024, C23 Enums, Opaque Layout Guarantees & Dynamic-Linking FFI Soundness

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [rust-lang/rust-bindgen `CHANGELOG.md` (`0.72.1`–`0.73.2`, Sep 8, 2026)](https://github.com/rust-lang/rust-bindgen/blob/main/CHANGELOG.md)
  - [rust-lang/rust-bindgen GitHub Releases (`0.71.0`–`0.73.2`)](https://github.com/rust-lang/rust-bindgen/releases)
  - [mozilla/cbindgen GitHub Releases (`0.28.0`–`0.29.3`, May 28, 2026)](https://github.com/eqrion/cbindgen/releases)

## Executive Summary

**`rust-bindgen`** (C/C++ -> Rust bindings) and **`cbindgen`** (Rust -> C/C++ headers) remain the bedrock tooling for raw C-ABI and DLL/shared-library boundaries across the Rust ecosystem. Across 2025–2026, **`rust-bindgen` (`0.71.0` -> `0.73.2`, Sep 8, 2026)** modernized generated code for **Rust 2024** (`unsafe extern`, `unsafe_op_in_unsafe_fn`, `gen` keyword mangling), guaranteed cross-architecture opaque-type layouts, optimized bitfields with const-generic byte-wise accessors, and hardened dynamic library loading (`libloading` / `OsStr` paths). In parallel, **`cbindgen` (`0.28.0` -> `0.29.3`, May 28, 2026)** added Rust 2024 `unsafe(no_mangle)` attribute parsing, `C-unwind` ABI support, `bitflags 2.0`, CMSE ABI checks, and **C23 native sized enums**.

## `rust-bindgen` (`0.71.0` -> `0.73.2`) Key Changes

| Release               | Date          | ABI, Soundness & Ergonomics Upgrades                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| :-------------------- | :------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.71.0`–`0.71.1`** | Dec 2024      | Emits `unsafe extern` for Rust `>= 1.82`; `--rust-edition`; C-string literals; stabilized `--wrap-static-fns`; FFI-safe opaque types (`#2880`); wrapped dynamic `libloading` calls in `unsafe` (`#2961`); dropped Clang `< 9.0`                                                                                                                                                                                                                                                                                                              |
| **`0.72.0`–`0.72.1`** | Jun–Aug 2025  | Generates bindings matching current `rustc` by default; `link_name` for dynamic library loading; `gen` added to Rust 2024 mangled keywords; **Clang 22 compatibility fix** (`#3278`)                                                                                                                                                                                                                                                                                                                                                         |
| **`0.73.0`–`0.73.2`** | Sep 5–8, 2026 | Guaranteed opaque-type layout across all architectures (`#3280`); `NonNull` for C++ references (`#3292`); Rust 2024 `unsafe_op_in_unsafe_fn` & `const __BindgenUnionField` (`#3337`); const-generic byte-wise bitfield accessors (`#3325`/`#3374`); nested flexible array members (`#3306`); `C-unwind` mangling parity (`#3156`); `dyngen` `OsStr` path fix (`#3315`); `aarch64` Linux prebuilts (`#3217`); MSRV `1.71` & `syn v3`; **`0.73.2`** fixed over/underaligned type & enum-bitfield regressions (`#3449`/`#3453`/`#3455`/`#3458`) |

## `cbindgen` (`0.28.0` -> `0.29.3`) Key Changes

- **Rust 2024 & ABI Parity (`0.28.0`–`0.29.0`, May 2025)**: Parses `unsafe(...)` attributes including `unsafe(no_mangle)` (`#1020`), supports `C-unwind` ABI, `bitflags 2.0`, `no-export` annotations, and optional `nullable` pointer annotations.
- **C23 & Embedded (`0.29.3`, May 28, 2026)**: In **C23 mode**, emits sized enums as native C23 `enum` types instead of `typedef` workarounds; adds CMSE ABI checks for Arm TrustZone targets and exposes `line_endings` on the builder API.

## Failure Modes & When to Use Diplomat / UniFFI Instead

1. **Bitfield & Alignment Fragility**: Even in `0.73.0`, bitfield/alignment edge cases triggered three regression fixes in `0.73.2`—always pin exact patch versions and run layout tests on every target architecture (`x86_64`, `aarch64`, `wasm32`).
2. **Low-Level vs. High-Level FFI**: Use `rust-bindgen`/`cbindgen` for **zero-overhead C/Zig DLL boundaries** (e.g., `libghostty-vt`, OpenBLAS, SDL3, Roc platform C ABI). Use **Diplomat** or **UniFFI** when exposing ergonomic object lifetimes across Kotlin/Swift/TypeScript.

## Relevance to `developing-today/code`

Across `developing-today/code`, `rust-bindgen 0.73.2` and `cbindgen 0.29.3` govern our raw C/Zig/Rust DLL boundaries—providing Rust 2024 `unsafe extern` / `unsafe(no_mangle)` compliance, `C-unwind` parity, and Clang 22 compatibility for Nix toolchains.

## Related Research

- Starter synthesis: [`rust-bindgen 0.73.2` & `cbindgen 0.29.3` vs. Diplomat & UniFFI for `id` & Roc C ABI](./rust-bindgen-0732-and-cbindgen-0293-vs-diplomat-and-uniffi-for-id-and-roc-c-abi-2026.md)
- Companion FFI & C-ABI docs: [Diplomat (`0.12`–`0.15`) Zero-IDL Rust C-ABI FFI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md) and [`libghostty-vt 1.0` Stable C ABI](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)
