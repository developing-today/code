# Starter: `stabby` 72 ABI-Stable Rust Plugins vs. C ABI and Wasm Components (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [`stabby` (`72.1.16`) & Rust ABI-Stable Plugin Boundaries Deep Dive](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)

## Decision Checklist

1. **Untrusted / third-party plugins (or ROC Arcade cartridges)**: Do **not** use native `.so`/`.dll` loading; use Wasmtime WIT / Extism / Hyperlight ([Extism vs. Wasmtime WIT](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)).
2. **Cross-language FFI (Roc, Zig, Kotlin, C)**: Use `extern "C"` with [`diplomat`](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md) or [`cbindgen`](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md).
3. **Trusted high-throughput Rust-to-Rust `.so`/`.dll` plugins**: Use **`stabby 72.1.16+`** with `#[stabby::stabby]` types/traits (`DynRef`, `DynFuture`) and `StabbyLibrary` over `libloading` to get runtime ABI-report verification and niche-optimized enums.
4. **Harden the boundary**: Wrap every exported entry point in `catch_unwind`, free heap memory in the allocating library, and avoid `dlclose` while `'static` references or TLS destructors exist.
