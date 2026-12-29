# `abi_stable` (Unmaintained) vs. `stabby` (`72.x`), `crABI`, and C-ABI: Rust Dynamic Linking & Plugin ABI Boundaries for `id`, Roc, and `Fleet`

- **Category:** Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status:** Living research brief (December 2026)
- **Primary References:**
  - [`ZettaScaleLabs/stabby` (GitHub)](https://github.com/ZettaScaleLabs/stabby) & [`docs.rs/stabby` (`72.1.16`)](https://docs.rs/stabby/latest/stabby/) — Stable Rust ABI with niche-optimized sum types, SemVer Prime versioning, and ABI-stable trait objects
  - [Apache DataFusion `54.0.0` Changelog (`PR #21030`)](https://github.com/apache/datafusion/blob/main/dev/changelog/54.0.0.md) — Production migration off unmaintained `abi_stable` (`0.11.3`) to `stabby`
  - [Rust Project Goal 2025h1 — Safe Linking](https://goals.rust-lang.org/2025h1/safe-linking.html) & [Rust for Automotive HAL4SDV (Dec 2, 2025)](https://petelevasseur.com/media/Rust-for-Automotive_-_Presented-at-HAL4SDV_-_December-2,-2025.pdf) — `extern "Rust"` / `crABI` (`rust#105586`) / `#[export]` (`rfcs#3435`) status
- **Related Catalog Articles:**
  - [`abi-cafe` & `libabigail`/`abidiff` Cross-Compiler C-ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
  - [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
  - [ELF `DT_VERDEF` Version Script & Plugin ABI Isolation for Roc and `id` (Starter)](./elf-verdef-version-script-and-plugin-abi-isolation-for-roc-and-id-starter.md)
  - [Diplomat `0.12`–`0.15`: Zero-IDL Rust C-ABI FFI for Kotlin, C++ & Wasm](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [Apache Arrow C Data & Device ABI (`arrow-rs` `58`–`60.2`): Zero-Copy DLL FFI](./apache-arrow-c-data-and-device-abi-and-arrow-rs-58-to-602-2025-2026-zero-copy-dll-ffi-release-callbacks-parquet-late-materialization-and-variant-for-fleet-id-and-roc-2026.md)
  - [Extism vs. Wasmtime WIT & Hyperlight Wasm for `id`, `Fleet` & Roc Plugins](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
  - [ARM64EC & ARM64X Rust DLL ABI, FLS & LLVM 22.1](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)

## 1. Executive Summary

Rust deliberately leaves `extern "Rust"` and `#[repr(Rust)]` layouts unstable — even across separate invocations of the same compiler — to preserve layout optimization freedom ([HAL4SDV Dec 2025](https://petelevasseur.com/media/Rust-for-Automotive_-_Presented-at-HAL4SDV_-_December-2,-2025.pdf)). For projects that load dynamically linked `.so`/`.dll`/`.dylib` plugins compiled separately from the host, the 2025–2026 Rust ABI landscape has converged on four clear realities:

1. **`abi_stable` (`0.11.3`) Is Unmaintained:** Last released in October 2023, `abi_stable` is no longer actively maintained. Major downstream Rust projects — notably **Apache DataFusion `54.0.0`** (`PR #21030`) — have explicitly migrated from `abi_stable` to **`stabby`** ([DataFusion 54.0.0 Changelog](https://github.com/apache/datafusion/blob/main/dev/changelog/54.0.0.md)).
2. **`stabby` (`72.1.16`, ZettaScaleLabs) Is the Active Rust-to-Rust Stable-ABI Crate:** Used in production by Eclipse Zenoh and DataFusion FFI plugins, `stabby` solves `abi_stable`'s two biggest gaps (compact niche-optimized enums + ABI-stable closures/futures) and encodes independent API/ABI compatibility via **SemVer Prime** (`2^(api) * 3^(abi)`), though with compile-time and Rust `1.78+` trait-object vtable trade-offs ([`ZettaScaleLabs/stabby`](https://github.com/ZettaScaleLabs/stabby)).
3. **Upstream `crABI` & Safe Linking Remain Research-Stage:** Both `crABI` (`rust-lang/rust#105586`) and the `2025h1` Safe Linking goal / `#[export]` (`rfcs#3435`) remain unmerged as of 2026 ([Rust Safe Linking Goal](https://goals.rust-lang.org/2025h1/safe-linking.html)).
4. **Clear Boundary for `developing-today/code` (`id`, Roc, `Fleet`):** Ban `abi_stable` from new code. Keep **cross-language DLL boundaries** (Roc <-> Rust host, Zig, Android JNI, Arrow zero-copy) strictly on **`extern "C"` + `#[repr(C)]`** (validated with `abi-cafe` / `abidiff` and ELF `DT_VERDEF`). Use **`stabby`** only for trusted, high-frequency Rust-to-Rust native plugins where Wasm Component Model / `Wasmtime` isolation overhead is unacceptable.

## 2. Deep Dive: `abi_stable` vs. `stabby` (`72.x`)

### 2.1 Why `abi_stable` Stalled

`abi_stable` pioneered runtime type-layout reflection and `#[sabi_trait]` vtables for Rust `.so`/`.dll` plugins, replacing stdlib types with `RString`, `RVec`, `ROption`, and `RResult`. However:
- No new crates.io release has shipped since `0.11.3` (Oct 2023).
- It lacks native support for ABI-stable closures and `Future`s, and its `#[repr(C)]` tagged enums cannot perform niche optimization (causing bloated sum types across FFI).

### 2.2 How `stabby` (`72.1.16`) Works — and Its Paper Cuts

- **Compile-Time Layout & Niche Encoding (`IStable`):** Annotating a struct with `#[stabby::stabby]` applies `#[repr(C)]`, derives `stabby::abi::IStable`, encodes niche availability via associated types (keeping `Option<NonNull<T>>`-style sum types compact without needing unstable `generic_const_exprs`), and fails compilation if a non-generic struct's field order wastes padding ([`ZettaScaleLabs/stabby`](https://github.com/ZettaScaleLabs/stabby)).
- **Trait Objects, Closures & Runtime Symbol Reports:** `#[stabby::stabby]` on traits generates ABI-stable vtables (`DynRef<'a, vtable!(Trait)>`), supports closures and async futures (including optional `unsafe_wakers`), and exposes `stabby::libloading::StabbyLibrary` runtime type-report verification to catch ABI mismatches at `dlopen` time.
- **SemVer Prime Versioning:** Since `6.1.1`, `stabby` encodes ABI and API versions into a single SemVer number using `version[level] = 2^(api[level]) * 3^(abi[level])`, so any memory-layout break forces a major bump automatically.
- **Verified Caveats (Important Before Adopting):**
  - `#[repr(stabby)]` enums **lose native Rust `match` pattern matching** (requiring closure/accessor dispatch), add extra trait bounds on generic `impl` blocks, and **increase compile times** due to heavy trait-solver usage.
  - **Rust `>= 1.78` Non-Nightly Vtable Caveat:** Due to a Rust `1.78` change, `stabby`'s trait-object vtables on stable Rust are inserted into a global lock-free set, which the upstream README explicitly flags as a potential performance issue on hot trait-object paths.
  - **No Fault Isolation:** Like any native `dlopen` plugin, a segfault or UB in a `stabby` plugin crashes the host process; pair with ELF `DT_VERDEF` / `dlmopen` or move untrusted plugins to Wasmtime/Extism.

## 3. Comparative Matrix: Dynamic Linking & Plugin Boundaries (2026)

| Mechanism | Languages | Layout / Sum Types | Safety & Isolation | Maintenance & Maturity (2026) | Best Fit in `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`extern "C"` + `#[repr(C)]`** (with `abi-cafe` / `abidiff` / `diplomat`) | Universal (Rust, Roc, Zig, C, Kotlin JNI) | Flat C structs & tagged unions; zero niche magic | Host-process memory; verify with `abidiff` + `DT_VERDEF` | Permanent OS/compiler standard | **Roc <-> Rust host ABI**, Zig/C libraries, Android JNI, Arrow C Data |
| **`stabby` (`72.x`)** | Rust <-> Rust | Compact niche-optimized `#[repr(stabby)]` enums + trait objects + futures | Compile-time `IStable` + runtime `StabbyLibrary` reports; no sandbox | Active (ZettaScaleLabs; Zenoh, DataFusion 54) | Trusted, low-latency Rust-to-Rust native `.so`/`.dll` plugins |
| **`abi_stable` (`0.11.3`)** | Rust <-> Rust | `#[repr(C)]` `R*` types; fatter enums; no futures | Runtime layout checks; no sandbox | **Unmaintained** (last release Oct 2023) | **Do not use** (migrate existing references to `stabby` or C-ABI) |
| **Wasm Component Model (`Wasmtime` / `Extism`)** | Any Wasm-targeting language (Rust, Roc, Zig, JS) | Canonical ABI (`WIT`) linear-memory copy/handles | Full memory sandbox + fuel metering | Production-ready (`Wasmtime 48 LTS`) | Untrusted / third-party `id`, `Fleet`, and ROC Arcade plugins |
| **Upstream `crABI` / Safe Linking** | Rust (+ future cross-lang) | Compiler-managed stable Rust ABI | Native compiler checking | Research / unmerged (`rust#105586`, `rfcs#3435`) | Monitor only; not actionable for 2026 production |

## 4. Concrete Recommendations for `id`, Roc, and `Fleet`

1. **Keep Roc Host / Platform Boundaries Strictly C-ABI (`extern "C"` + `#[repr(C)]`):** Roc compiles to native object code / Wasm and talks to Rust/Zig hosts through C calling conventions, not Rust-specific `IStable` trait solvers. Validate Roc/Rust DLL boundaries with [`abi-cafe` & `abidiff`](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md) and pin exported symbols via [ELF `DT_VERDEF`](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md).
2. **Use `stabby` Only for Trusted Rust-Only Native Extensions (Never `abi_stable`):** If `id` or `Fleet` introduces native Rust dynamic plugins (e.g., DataFusion-style query or storage extensions), choose `stabby` over unmaintained `abi_stable`, benchmark trait-object creation on stable Rust `>= 1.78`, and keep plugin-crossing enums coarse to protect workspace compile times.
3. **Default Untrusted / Cross-Platform Plugins to Wasmtime WIT / Extism:** Anytime a plugin must run identically across Linux, macOS, Windows, Android, and browsers — or needs memory/CPU isolation — use [Wasmtime WIT / Extism](./extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md) instead of native `.so`/`.dll` loading.
