# Starter Draft: `Diplomat` vs. `UniFFI` for Rust Android Kotlin, C/Zig, and Wasm FFI

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md](../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md)

## Goal

Determine the right FFI boundary split for `developing-today/code`: where **Diplomat** (`0.12`–`0.15`, zero-copy C-ABI, lifetimes, C/C++/Kotlin/JS-Wasm) beats **UniFFI** (async + Swift + Kotlin), especially for shared Rust/Zig/Roc libraries.

## Open Questions for `r2`

1. How clean is consuming Diplomat's generated C headers directly from Zig `0.16`/`0.17` and Roc host platforms?
2. Does Diplomat's Kotlin JNA backend meet Android 16 KB page-alignment and startup-latency targets compared to UniFFI's JNA/JNI layer?
3. What is the real ergonomics cost of Diplomat's legacy Wasm ABI vs. nightly `-Zwasm-c-abi=spec`?
