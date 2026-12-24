# UniFFI 0.32 (`uniffi_parse_rs`, Experimental Kotlin JNI, `oxikt`) and Diplomat 0.17 (2026 Rust FFI Refresh)

- **Slug**: `uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Diplomat 0.12 to 0.15: Zero-IDL Rust C-ABI FFI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [Diplomat vs. UniFFI for Rust Android Kotlin & Wasm FFI](./diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md)
  - [rust-bindgen 0.71–0.73.2 & cbindgen 0.28–0.29.3](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [Tauri 2 Capability ACLs vs. Native Kotlin UniFFI for `id` Android](./tauri-2-capability-acls-vs-native-kotlin-uniffi-for-id-android.md)
  - [Starter: UniFFI 0.32 Kotlin JNI & `oxikt` vs. Diplomat 0.17 for `id` Android](./uniffi-032-kotlin-jni-and-oxikt-vs-diplomat-017-for-id-android.md)

## Executive Summary

Late 2026 brought major ergonomic and performance leaps to both leading multi-language Rust FFI generators:

1. **Mozilla UniFFI `0.32.x`** ([CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)): Eliminates two historic bottlenecks — **`uniffi_parse_rs`** (`#2841`) generates binding metadata directly from Rust source without compiling the cdylib first, and **`uniffi-bindgen-kotlin-jni`** (`#2911`) introduces an experimental **JNI-based Kotlin backend** alongside a JNA per-thread call-status buffer optimization (`#3011`) and zero-copy `[ByRef]` `&[u8]` -> Kotlin `java.nio.ByteBuffer` (`#2878`). In December 2026, **`UbiqueInnovation/oxikt`** also reached production readiness as a Kotlin Multiplatform Gradle plugin targeting `uniffi-rs 0.32.0` ([oxikt GitHub](https://github.com/UbiqueInnovation/oxikt)).
2. **Diplomat `0.17.0`** (`diplomat-runtime 0.16.1`, [rust-diplomat/diplomat](https://github.com/rust-diplomat/diplomat), [Manish Goregaokar June 2026](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/)): Expanded its zero-IDL, lifetime-preserving C-ABI hub to **C, C++, Dart, JS/TS (Wasm), .NET (C#), Kotlin (JNA), and Python (`nanobind`)**, supporting `-Zwasm-c-abi=spec` for `wasm32-unknown-unknown` and fine-grained `#[diplomat::cfg(...)]` per-backend attributes.

## Architecture & Evolution

### UniFFI `0.32` Highlights (Verified)

- **Source-Only Metadata (`uniffi_parse_rs`, `#2841`)**: Run `uniffi-bindgen [options] src:<rust-crate-name>` to extract proc-macro metadata directly from Rust source without building a `.so`/`.dylib` first — dramatically speeding up Android/iOS CI and Nix codegen pipelines. Also supports building `uniffi-bindgen` without `cargo-metadata` (`#2746`).
- **Kotlin Performance Leap (`#2911`, `#3011`, `#2878`)**:
  - _Experimental JNI Backend (`uniffi-bindgen-kotlin-jni`)_: Replaces JNA marshaling with direct JNI calls; Mozilla reports large benchmark improvements and expects better stability than JNA once matured.
  - _JNA Allocation Removal (`#3011`)_: Existing JNA bindings now pass call status via a pointer into a reusable per-thread buffer instead of allocating a JNA `Structure` on every FFI call (allocating only on error).
  - _Direct `ByteBuffer` (`#2878`)_: `[ByRef]` UDL bytes now map to `&[u8]` in Rust (previously `&Vec<u8>`) and require direct `java.nio.ByteBuffer` in Kotlin.
- **Expressiveness & Breaking Changes**: Added **remote trait interfaces** (`#[uniffi::export(remote)]`), methods on records/enums (`#2706`, `#2724`, `#2739`), TOML-driven interface renaming (`#2715`), and programmatic `uniffi::generate`. Breaking: `--lib-file` removed, `--config` now requires a global config file (`#2866`), and Kotlin/Python now error on async primary constructors unless excluded in `uniffi.toml`.

### Diplomat `0.17.0` Architecture (Verified)

- **Neutral C-ABI Hub**: Rather than serializing complex objects over a byte buffer like UniFFI's `RustBuffer`, Diplomat generates idiomatic, lifetime-aware wrappers over a flat `extern "C"` ABI (built for ICU4X).
- **Lifetime-Safe Borrowing**: Supports `fn get_foo(&self) -> &Foo`, generating borrow-aware bindings across C++, JS/TS, Kotlin, Dart, .NET, and Python (`nanobind`), plus backend-conditional `#[diplomat::cfg(...)]`, constructors, iterators, getters/setters, and operator overloading.

## Design Trade-Offs & Failure Modes

| Dimension                   | UniFFI `0.32.x`                                                                  | Diplomat `0.17.0`                                                        |
| --------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| **Wire / Marshaling Model** | `RustBuffer` serialization + object handles (plus new JNI / direct `ByteBuffer`) | Direct flat C-ABI structs & opaque pointers with borrowed lifetimes      |
| **Target Languages**        | Kotlin (JNA + exp JNI), Swift, Python, Ruby (+ `oxikt` KMP)                      | C, C++, JS/TS (Wasm), Dart, .NET (C#), Kotlin (JNA), Python (`nanobind`) |
| **Async & Traits**          | Native async/Future & callback/remote traits                                     | Sync-first (no native async Future bridge)                               |
| **Codegen Speed**           | Fast via `uniffi_parse_rs` (no compile needed)                                   | Fast CLI `diplomat-tool` (AST/HIR per module, no whole-program build)    |

- **Failure Modes to Watch**:
  1. _Swift `RustBuffer` Deserialization Bottleneck (`#3013`)_: Checked on UniFFI `0.32.0`–`0.32.2` (Sept 2026), Swift `readInt` still invokes `Data.copyBytes(to:from:)` per integer, dominating read-heavy Swift FFI loops until fixed ([mozilla/uniffi-rs#3013](https://github.com/mozilla/uniffi-rs/issues/3013)).
  2. _Experimental JNI Freshness_: Mozilla explicitly flags `uniffi-bindgen-kotlin-jni` as _"very fresh so use at your own risk"_ — benchmark against JNA `#3011` before switching production Android builds.
  3. _Diplomat Wasm C-ABI Flag_: Diplomat's modern JS/Wasm backend requires nightly `-Zwasm-c-abi=spec` unless configured for legacy bindings.

## Relevance to `developing-today/code` (`id`, Android, Wasm, Roc)

- **`id` Android & KMP**: UniFFI `0.32`'s **`uniffi_parse_rs`** + **JNA `#3011` allocation removal** + **`uniffi-bindgen-kotlin-jni`** (and `oxikt` for KMP) make UniFFI even stronger for async Rust-to-Kotlin `id` mobile cores (where Iroh/Subduction async futures matter).
- **Wasm + C/C++ + Multi-Host SDKs**: Where zero-serialization borrowed lifetimes, C/C++ headers, and browser Wasm bindings are primary (e.g., a shared **ROC Arcade** host utility library), **Diplomat `0.17.0`** avoids `RustBuffer` serialization overhead entirely.

## Primary Citations

1. [GitHub — mozilla/uniffi-rs CHANGELOG.md](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md) — `uniffi_parse_rs` (`#2841`), `uniffi-bindgen-kotlin-jni` (`#2911`), JNA thread-local status (`#3011`), `[ByRef]` `ByteBuffer` (`#2878`), remote traits.
2. [mozilla/uniffi-rs#3013 (Sept 27, 2026)](https://github.com/mozilla/uniffi-rs/issues/3013) — Swift `RustBuffer` `Data.copyBytes` integer-reading overhead on `0.32.0`–`0.32.2`.
3. [GitHub — UbiqueInnovation/oxikt (Dec 2026)](https://github.com/UbiqueInnovation/oxikt) — Production Kotlin Multiplatform Gradle plugin on `uniffi-rs 0.32.0`.
4. [Diplomat: Multi-language FFI for Rust Libraries (Manish Goregaokar, June 14, 2026)](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/) — HIR architecture, lifetimes, `#[diplomat::cfg(...)]`, backend ergonomics.
5. [GitHub — rust-diplomat/diplomat (`v0.17.0`)](https://github.com/rust-diplomat/diplomat) — Supported backends (C, C++, Dart, JS/TS, .NET, Kotlin, Python `nanobind`) and `-Zwasm-c-abi=spec`.
