# `stabby` (`72.1.16`, 2025–2026) & Rust ABI-Stable Plugin Boundaries: Niche Sum-Types, Vtables, `libloading`, and Safe Linking

- **Tier**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [`stabby` 72 ABI-Stable Rust Plugins vs. C ABI and Wasm Components](./starter-stabby-72-abi-stable-rust-plugins-vs-c-abi-and-wasm-components-2026.md)
- **Related Catalog Entries**:
  - [`rust-bindgen` 0.71–0.73.2 and `cbindgen` 0.28–0.29.3 C23 ABI & DLL FFI](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
  - [`diplomat` 0.12–0.15 Zero-IDL Rust C-ABI FFI](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [Extism vs. Wasmtime WIT and Hyperlight Wasm for Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
  - [PatchELF 0.19–0.19.3 Nix ELF Linking](./patchelf-019-to-0193-jun-to-oct-2026-ldcache-note-pt-load-dt-verdef-and-nix-elf-linking-2026.md)

## Executive Summary

Rust's default `extern "Rust"` ABI and `#[repr(Rust)]` layout remain intentionally unstable across compiler versions, forcing teams building dynamic `.so`/`.dll` plugin systems to choose between hand-rolled `extern "C"` shims, Wasm sandboxes, or Rust-to-Rust stable-ABI crates ([Rust for Automotive — HAL4SDV, Dec 2, 2025](https://petelevasseur.com/media/Rust-for-Automotive_-_Presented-at-HAL4SDV_-_December-2,-2025.pdf)). Across 2025–2026, **`stabby`** (`ZettaScaleLabs/stabby`, latest **`72.1.16`** on July 20, 2026 — powering Eclipse Zenoh's `zenohd` shared-library plugins via `zenoh-plugin-trait`) emerged as the most actively maintained Rust stable-ABI crate, differentiating itself from older `abi_stable` through **`no_std` support**, **niche-optimized compact sum-types**, **ABI-stable trait vtables + `DynFuture`**, and **runtime type-report verification over `libloading`** ([stabby 72.1.16 Docs.rs](https://docs.rs/stabby/latest/stabby/); [Rust Forum — Rust for billions of MCUs](https://users.rust-lang.org/t/rust-for-billions-of-mcus/132551)).

## Architecture & Technical Innovations in `stabby 72.1.16`

1. **Compact Sum-Types via Associated-Type Layout Proofs (`IStable`)**:
   - Standard `#[repr(C)]` enums inflate size because C unions cannot exploit Rust's niche optimizations (e.g., `Option<&T>` or `Result<NonNull<T>, E>`).
   - `#[stabby::stabby]` implements `stabby::abi::IStable`, encoding type layout _and_ unused bit-niches as Rust associated types so enums stay compact across `.so`/`.dll` boundaries without waiting for `generic_const_exprs` ([stabby 72.1.16 Docs.rs](https://docs.rs/stabby/latest/stabby/)).
2. **ABI-Stable Trait Objects & Async Patterns**:
   - Annotating a trait with `#[stabby::stabby]` synthesizes a stable vtable struct (`&'a dyn Traits` → `DynRef<'a, vtable!(Traits)>`).
   - While native `async fn` in traits is not yet directly supported, `stabby` ships `DynFuture<'a, T>` and `SliceMut<'a, [u8]>` so async plugin traits (like `AsyncRead`) cross DLL boundaries cleanly over `extern "C"`.
3. **Runtime ABI Verification (`StabbyLibrary` + `libloading`)**:
   - `stabby` optionally integrates with `libloading` (`>=0.7.3, <0.10`) via `StabbyLibrary`, attaching compile-time type-layout reports to exported symbols so the host verifies exact ABI compatibility at `dlopen` time rather than silently invoking UB on a mismatched symbol.
4. **SemVer Prime Versioning**:
   - `stabby` encodes both API and ABI compatibility into a single version number (`2^(api) * 3^(abi)`, hence major `72` = $2^3 imes 3^2$), making breaking ABI shifts explicit in `Cargo.lock`.

## Comparison: Native DLL ABI Options vs. Wasm Plugins

| Approach                                            | Cross-Language                  | Niche Enums & Traits                             | Memory / Crash Isolation                    | Best Fit for `id`, `fleet`, `roc`                                 |
| :-------------------------------------------------- | :------------------------------ | :----------------------------------------------- | :------------------------------------------ | :---------------------------------------------------------------- |
| **Hand-written `extern "C"` / `diplomat`**          | Excellent (C, Zig, Kotlin, Roc) | Manual / opaque handles                          | None (in-process)                           | Cross-language boundaries (Roc host ↔ Rust/Zig, Android JNI)      |
| **`stabby 72.1.16` + `libloading`**                 | Rust-to-Rust primary (`no_std`) | **Yes** (`IStable` niches, vtables, `DynFuture`) | None (in-process; host trusts plugin)       | Trusted native high-throughput Rust plugins (like Zenoh `zenohd`) |
| **Rust Safe Linking (`2025h1` goal / `#[export]`)** | Future Rust-first               | Planned                                          | None (in-process)                           | Watchlist only — RFC unmerged as of late 2026                     |
| **Wasmtime WIT / Extism / Hyperlight**              | Excellent (any Wasm language)   | WIT records/variants                             | **Full sandbox** (linear memory / micro-VM) | Untrusted third-party plugins & ROC Arcade cartridges             |

_Cross-reference: See [`diplomat` 0.12–0.15](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md), [`rust-bindgen` & `cbindgen`](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md), and [Extism vs. Wasmtime WIT & Hyperlight](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)._

## Failure Modes & Operational Trade-Offs

- **Zero Fault Isolation**: Even with `StabbyLibrary` layout verification, a segfault, panic across FFI, or allocator mismatch in a dynamically loaded `.so`/`.dll` takes down the host process. Always pair native plugins with strict allocator ownership (free where allocated) and `catch_unwind` at every exported symbol.
- **Unloading (`dlclose`) Hazards**: Thread-local destructors or lingering `'static` references into an unloaded plugin trigger immediate UAF; prefer keeping loaded plugins resident for process lifetime unless explicit lifecycle fences are enforced.

## Primary Sources

- [`stabby` 72.1.16 — Docs.rs Reference & Release History](https://docs.rs/stabby/latest/stabby/)
- [Rust for Automotive — Presented at HAL4SDV (Dec 2, 2025, Safe Linking & Zenoh `stabby` usage)](https://petelevasseur.com/media/Rust-for-Automotive_-_Presented-at-HAL4SDV_-_December-2,-2025.pdf)
- [Rust Users Forum — Stable ABI & `stabby` `no_std` Discussion (Aug 2025)](https://users.rust-lang.org/t/rust-for-billions-of-mcus/132551)
