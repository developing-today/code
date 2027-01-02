# Rust/C++ Bidirectional ABI Interop (2025–2026): Google Crubit, `dtolnay/cxx` 1.0.206, and `autocxx` 0.31.0 vs. `diplomat`, `uniffi`, and `bindgen`/`cbindgen`

- **Status**: Living Research Reference (Lane 3 — Languages, Apps & Runtimes)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Batch**: `research-library-lane3-b098-v1`
- **Scope**: Bidirectional Rust/C++ FFI generators and bridges (`google/crubit`, `dtolnay/cxx`, `autocxx`) compared against C-ABI and multi-language FFI boundaries (`diplomat`, `uniffi`, `bindgen`/`cbindgen`, `stabby`) for `developing-today/code` (`pkgs/id`, `fleet`, Android apps, and Roc host/DLL boundaries).

## 1. Executive Summary & 2026 Inflection Point

Between mid-2025 and December 2026, the Rust/C++ interoperability landscape bifurcated sharply around toolchain coupling versus hermetic Cargo portability:

1. **Google archived `google/autocxx` on September 21, 2026** ([google/autocxx#1480](https://github.com/google/autocxx/issues/1480), referencing `#1507` as no longer maintained by Google). Community maintenance moved to [`autocxx` `0.31.0`](https://lib.rs/crates/autocxx) (released November 15, 2026 by `choochmeque`), preserving `include_cpp!` on `rustc 1.88+` and C++14+, but signaling that Google's long-term investment in automated C++/Rust binding generation has consolidated on **Crubit**.
2. **Google Crubit entered production in Chromium M152 (July–August 2026)** for Rust-to-C++ (`cpp_api_from_rust`, formerly `cc_bindings_from_rs`) across six+ targets including `//components/cbor`, `//components/web_package`, Blink fonts, and Chromium's QR code generator ([Chromium embedder-dev thread](https://groups.google.com/a/chromium.org/g/embedder-dev/c/W_Cf3X_WWfI/m/KMgNk-ojAgAJ); [Chromium Crubit README](https://github.com/nwjs/chromium.src/blob/main/docs/rust/crubit/README.md)). The reverse direction (`rust_api_from_cpp`, formerly `rs_bindings_from_cc`) is staged for production next, yet Crubit remains tightly bound to `rustc_private`, Clang internals, and Bazel/GN hermetic toolchains — and **cannot yet be built by Android's Soong/Blueprint build system** (`crbug.com/535682335`).
3. **`dtolnay/cxx` reached `1.0.206` on December 9–10, 2026** ([dtolnay/cxx releases](https://github.com/dtolnay/cxx/releases); [lib.rs/crates/cxx-build](https://lib.rs/crates/cxx-build)), continuing as the lowest-friction, Rust-2024-ready, Cargo-native bridge for explicit Rust/C++ interop without `libclang` or `rustc_private`. Recent 2026 hardening tightened reference POD classification (`1.0.200`, `#1754`) and restricted build-script writes to `OUT_DIR` (`1.0.202`, `#1760`), while companion crates [`cxx-qt` `0.10.0`](https://lib.rs/crates/cxx-qt) (August 24, 2026) and [`cxx-async` `0.1.4`](https://lib.rs/crates/cxx-async) (October 3, 2026) remain actively maintained.

For `developing-today/code`, the takeaway is crisp: **do not adopt Crubit or `autocxx` for Cargo/Nix/Android/Roc workflows today**. Use `dtolnay/cxx` only when wrapping a stateful C++ library with an explicit, narrow C++ API surface; prefer `diplomat` or `uniffi` when exposing Rust to Android/Kotlin/Swift/Wasm; and keep Roc host/DLL boundaries strictly on a verified C ABI (`bindgen`/`cbindgen` + `abi-cafe`/`abidiff`).

## 2. Deep Dive: Google Crubit (2025–2026 Production Rollout & Constraints)

[Google Crubit](https://github.com/google/crubit) (Apache-2.0 WITH LLVM-exception; docs at `https://crubit.rs`) is a bidirectional C++/Rust bindings generator designed for large, deeply coupled C++/Rust monorepos. In November 2026 systems-verification literature ([arXiv:2611.02285v1](https://arxiv.org/html/2611.02285v1)), Crubit is framed as "Regime B" (deeply coupled stateful C++/Rust ecosystems paired with formal verification) in contrast to narrow C-ABI shims.

### 2.1 Architecture: Two Asymmetric Generators

- **Rust → C++ (`cpp_api_from_rust`, formerly `cc_bindings_from_rs`)**:
  - Written in Rust and linked directly against `rustc_private` (the same internal compiler interface used by `clippy` and `rustfmt`), meaning the generator must match the exact `rustc` sysroot/ABI version.
  - Production in Chromium since M152 (July–August 2026), backing `//components/cbor`, `//components/web_package`, Blink fonts, and the QR code generator ([Chromium embedder-dev](https://groups.google.com/a/chromium.org/g/embedder-dev/c/W_Cf3X_WWfI/m/KMgNk-ojAgAJ)).
- **C++ → Rust (`rust_api_from_cpp`, formerly `rs_bindings_from_cc`)**:
  - Written in a mix of C++ and Rust, consuming Clang's frontend libraries, LLVM/Clang sources, and prebuilt Abseil ([Chromium Crubit MODULE.bazel](https://chromium.googlesource.com/external/github.com/google/crubit/+/19b09e5cd3e99644fb452b9e323ee5dc1c7559aa/MODULE.bazel), pinning `abseil-cpp 20260526.0`, `rules_cc 0.2.25`, `protobuf 36.1.bcr.1`, and `rust_version = "nightly/2026-07-01"`).
  - Parses C++ headers and emits a Rust wrapper (`*_rs_api.rs`) plus a C++ thunk file (`*_rs_api_impl.cc`). Expected to enter production in Chromium in late 2026 / early 2027.

### 2.2 Packaging, GCC, and Android Build-System Friction (2026 Reality)

- **Downstream distro and non-hermetic toolchain friction**: Chromium's M152 Crubit rollout triggered significant pushback from Linux distributions (Gentoo, Debian ITP `#1154718` via [Planet Debian](https://planet.debian.org/en/)) because Crubit requires `rustc-dev` (`rustc_private` matching the system compiler, e.g., Rust `1.97.1`), an out-of-tree Crubit binary synchronized with Chromium, and Clang-specific C++ attributes (`#pragma clang diagnostic`, `[[clang::trivial_abi]]`) that are not yet uniformly guarded for GCC.
- **Android Soong/Blueprint gap**: Per [Chromium's Crubit README](https://github.com/nwjs/chromium.src/blob/main/docs/rust/crubit/README.md), Android's Soong/Blueprint (`Android.bp`) build system does not yet support Crubit (`crbug.com/535682335`), prohibiting Crubit in `//base`, `//net`, and any Cronet-consumed directory. (Code compiled by Chromium's GN/Ninja for Android without Soong, such as the QR code generator, can still use it.)
- **Cargo ergonomics**: Although `tools/rust/build_crubit.py` demonstrates building Crubit with Cargo against external LLVM/Clang/Abseil paths, Crubit is fundamentally Bazel/GN-first rather than a drop-in `crates.io` dependency.

## 3. Deep Dive: `dtolnay/cxx` (`1.0.206`, December 2026)

[`dtolnay/cxx`](https://github.com/dtolnay/cxx) remains the gold standard for safe, explicit, Cargo-native Rust/C++ interop. Instead of parsing arbitrary C++ headers with Clang, `cxx` requires the developer to declare a typed `#[cxx::bridge]` module; both the Rust proc-macro and `cxx-build` (or `cxxbridge-cmd`) generate matching static-asserted C++ and Rust shims.

### 3.1 2026 Release Cadence & Technical Hardening

- **Latest release**: `1.0.206` signed and released December 9–10, 2026 ([dtolnay/cxx releases](https://github.com/dtolnay/cxx/releases); `cxx-build` 207 stable releases, Rust 2024 edition per [lib.rs/crates/cxx-build](https://lib.rs/crates/cxx-build)).
- **Soundness hardening (`1.0.200`, Sep 4, 2026)**: Stopped classifying references as guaranteed POD (`#1754`, contributed by `@anforowicz`), preventing subtle layout/triviality assumptions across the FFI boundary.
- **Sandboxed / Nix / Bazel build-script hygiene (`1.0.202`, Sep 11, 2026)**: Added support for build environments that forbid build-script filesystem writes outside `OUT_DIR` (`#1760`) — directly relevant to Nix sandboxes and hermetic CI in `developing-today/code`.
- **Active companion crates**:
  - [`cxx-qt` `0.10.0`](https://lib.rs/crates/cxx-qt) (August 24, 2026): Idiomatic Qt/QObject bindings over `cxx`.
  - [`cxx-async` `0.1.4`](https://lib.rs/crates/cxx-async) (October 3, 2026): Bridging Rust `Future`s and C++20 coroutines.

### 3.2 Strengths and Explicit Limits

- **Strengths**: Zero `libclang` or `rustc_private` dependency; compiles with standard stable `rustc`, Clang, GCC, or MSVC; clean `UniquePtr<T>`, `SharedPtr<T>`, `CxxString`, `CxxVector<T>`, `Pin<&mut T>`, and `Result<T>`-to-C++-exception translation; works seamlessly in Cargo, Nix, Bazel, and Android NDK (`cargo-ndk` / Gradle).
- **Limits**: Manual bridge authoring scales poorly to massive C++ header trees (hundreds of classes/templates); no automatic inheritance hierarchy mapping; not a stable dynamic-library (`cdylib`/DLL) ABI contract across independently compiled binaries (unlike C ABI or `stabby`).

## 4. Deep Dive: `autocxx` (`0.31.0`, Community Continuation After Google's Sep 2026 Archival)

`autocxx` sits between `bindgen` and `cxx`: developers write an `include_cpp!` macro listing C++ headers and `generate!("...")` directives, and `autocxx` parses headers with `libclang` + a vendored patched `bindgen` submodule, emitting `cxx` bridges plus `moveit`-based placement-new construction for non-trivial C++ types.

### 4.1 September 2026 Archival & November 2026 Continuation

- **Archival**: Google formally archived `google/autocxx` on **September 21, 2026** ([google/autocxx#1480](https://github.com/google/autocxx/issues/1480), referencing `#1507`).
- **Community fork / continuation**: Maintainer `choochmeque` assumed crate stewardship on crates.io/Lib.rs ([lib.rs/crates/autocxx](https://lib.rs/crates/autocxx)), shipping **`0.31.0` on November 15, 2026** (after `0.30.0` on March 3, 2025; ~23,353 monthly downloads, 58 dependent crates).
- **Toolchain requirements**: Requires `rustc 1.88+`, C++14+, `libclang`, and builds its vendored patched `bindgen` submodule (BSD-3-Clause alongside `autocxx`'s MIT/Apache-2.0). Supports standalone `autocxx-gen` for non-Cargo builds.

### 4.2 Maintenance & Risk Assessment

While `0.31.0` keeps existing `autocxx` users unblocked on 2026 Rust toolchains, adopting `autocxx` for **new** projects carries high maintenance risk: the vendored `bindgen` fork drifts from upstream `bindgen 0.72+`/`0.73+`, complex C++ templates still require manual `cxx` escape hatches, and Google's own engineering focus has moved to Crubit.

## 5. Comparison Matrix: Rust/C++ & Multi-Language FFI Tools (Late 2026)

| Tool (Late-2026 Version)                     | Primary Direction                    | Boundary Contract                                   | Toolchain Coupling                                           | Android & Cargo/Nix Fit                          | Best Use Case                                                                                   |
| :------------------------------------------- | :----------------------------------- | :-------------------------------------------------- | :----------------------------------------------------------- | :----------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **Google Crubit** (`main` / Chromium M152)   | Bidirectional (C++ ↔ Rust)           | Generated C++20/Clang + Rust shims                  | Very High (`rustc_private`, LLVM/Clang, Abseil, Bazel/GN)    | Poor (no Soong `crbug.com/535682335`; non-Cargo) | Massive Bazel/GN C++ monorepos (Chromium, Google) migrating incrementally to Rust               |
| **`dtolnay/cxx`** (`1.0.206`, Dec 2026)      | Bidirectional (C++ ↔ Rust)           | Hand-written `#[cxx::bridge]` static-asserted shims | Low (stable `rustc`, any C++11+ compiler, `OUT_DIR`-clean)   | Excellent (Cargo, Nix, Android NDK, Bazel)       | Narrow-to-medium stateful C++ libraries consumed from Rust (or vice versa)                      |
| **`autocxx`** (`0.31.0`, Nov 2026 community) | C++ → Rust (over `cxx` + `moveit`)   | Generated `cxx` bridge from C++ headers             | High (`libclang`, vendored patched `bindgen`, `rustc 1.88+`) | Moderate (Cargo works, heavy build-time deps)    | Maintaining legacy `autocxx` bindings; avoid for greenfield work                                |
| **`diplomat`** (`0.15`–`0.17`)               | Rust → C / C++ / Kotlin / JS / Wasm  | Zero-IDL `#[diplomat::bridge]` over C ABI           | Low (stable `rustc`, proc-macro + CLI)                       | Excellent (Cargo, Nix, Android JNI/Kotlin, Wasm) | Exposing Rust libraries (`pkgs/id`, core engines) to C++, Kotlin, and Wasm with lifetime safety |
| **`uniffi`** (`0.32+`)                       | Rust → Kotlin / Swift / Python / C++ | Proc-macro/UDL over C ABI + serialization           | Low (stable `rustc`, Cargo)                                  | Excellent (Android/iOS mobile apps)              | Rich high-level app SDKs for Android (Kotlin) and iOS (Swift)                                   |
| **`bindgen` / `cbindgen`** (`0.73` / `0.29`) | C → Rust / Rust → C                  | Raw `extern "C"` ABI                                | Low–Medium (`libclang` for `bindgen`)                        | Excellent (universal DLL/shared-lib ABI)         | C libraries (OpenBLAS, SQLite), Roc host/DLL boundaries, cross-language plugins                 |

## 6. Architectural Recommendations for `developing-today/code`

1. **`pkgs/id` & `fleet` (Rust core + Android/Web clients)**:
   - Keep Rust-to-Android/Kotlin boundaries on **`uniffi`** (for high-level async/object APIs) or **`diplomat`** (for zero-copy borrowed-slice/lifetime-checked APIs, including C++20 header generation if a native desktop/C++ consumer ever needs `pkgs/id`).
   - Do **not** pull Crubit into `developing-today/code`: its `rustc_private` lockstep requirement and Bazel/LLVM build footprint conflict with Nix-reproducible Cargo builds and Android Soong/Gradle pipelines.
2. **Wrapping Third-Party C++ Libraries (Graphics, Audio, Physics, Native SDKs)**:
   - Default to **`dtolnay/cxx` (`1.0.206+`)** with an explicit `#[cxx::bridge]` facade isolating the C++ API behind a small Rust crate. `1.0.202`'s `OUT_DIR`-only write discipline (`#1760`) makes it cleanly compatible with Nix sandboxed builds.
   - Avoid starting new `autocxx` integrations following Google's September 21, 2026 archival; only keep `autocxx 0.31.0` on a watchlist if an upstream dependency already pins it.
3. **Roc Host, OpenBLAS, and Dynamic Library (`cdylib`/DLL) Boundaries**:
   - Neither Crubit nor `cxx` provides a version-independent dynamic-library ABI across separately compiled binaries. Keep Roc host interfaces, Zig/Rust shared libraries, and OpenBLAS bindings on a strict `extern "C"` boundary validated with `abi-cafe` and `libabigail` (`abidiff`), or use `stabby` when Rust-to-Rust dynamic plugins require niche-optimized sum types and vtable layout stability.

## 7. Related Catalog Entries (Verified Siblings)

- [Rust `bindgen` 0.71–0.73.2 & `cbindgen` 0.28–0.29.3: Rust 2024, C23 ABI, and DLL FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
- [Diplomat 0.12–0.15: Zero-IDL Rust C-ABI FFI, Lifetimes, Kotlin, C++, Wasm & ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [UniFFI 0.32, `jni`/`parse-rs`, and Diplomat 0.17 Rust FFI 2026 Refresh](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [`abi-cafe` and `libabigail` (`abidiff`): Cross-Compiler C-ABI Verification for Rust, Zig, and Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [`stabby` 72.1.16 & Rust ABI-Stable Plugin Boundaries: Niche Sum Types, Vtables, `libloading`, and Safe Linking](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing Provenance and Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)

## 8. Primary Sources (Verified 2026-12-26)

| Source                                | Verified Details                                                                                                | URL                                                                                                                         |
| :------------------------------------ | :-------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------- |
| Google Crubit Repository              | Bidirectional C++/Rust bindings generator                                                                       | https://github.com/google/crubit                                                                                            |
| Chromium `embedder-dev` Crubit Thread | M152 (Jul/Aug 2026) `cpp_api_from_rust` production rollout, `rustc_private`, Clang-isms, Gentoo/distro friction | https://groups.google.com/a/chromium.org/g/embedder-dev/c/W_Cf3X_WWfI/m/KMgNk-ojAgAJ                                        |
| Chromium `docs/rust/crubit/README.md` | Production status, Android Soong gap (`crbug.com/535682335`), coexistence with `cxx`/`bindgen`                  | https://github.com/nwjs/chromium.src/blob/main/docs/rust/crubit/README.md                                                   |
| Chromium Crubit `MODULE.bazel`        | Apache-2.0 WITH LLVM-exception, `abseil-cpp 20260526.0`, `nightly/2026-07-01` toolchain                         | https://chromium.googlesource.com/external/github.com/google/crubit/+/19b09e5cd3e99644fb452b9e323ee5dc1c7559aa/MODULE.bazel |
| arXiv:2611.02285v1 (Nov 1, 2026)      | Regime B: Safe Rust + Crubit + Verus for stateful C++/Rust ecosystems                                           | https://arxiv.org/html/2611.02285v1                                                                                         |
| Planet Debian                         | Debian ITP `#1154718` & late-2026 Crubit packaging activity                                                     | https://planet.debian.org/en/                                                                                               |
| `dtolnay/cxx` Releases                | `1.0.206` (Dec 9, 2026), `1.0.202` (`#1760` `OUT_DIR`), `1.0.200` (`#1754` reference POD)                       | https://github.com/dtolnay/cxx/releases                                                                                     |
| `dtolnay/cxx` Repository              | Safe Rust/C++ interop overview & latest tag                                                                     | https://github.com/dtolnay/cxx                                                                                              |
| Lib.rs `cxx-build`                    | `1.0.206` (Dec 10, 2026), 207 stable releases, Rust 2024 edition                                                | https://lib.rs/crates/cxx-build                                                                                             |
| Lib.rs `cxx-qt` & `cxx-async`         | `cxx-qt 0.10.0` (Aug 24, 2026); `cxx-async 0.1.4` (Oct 3, 2026)                                                 | https://lib.rs/crates/cxx-qt , https://lib.rs/crates/cxx-async                                                              |
| `google/autocxx#1480`                 | Google archival of `google/autocxx` on Sep 21, 2026 (citing `#1507`)                                            | https://github.com/google/autocxx/issues/1480                                                                               |
| Lib.rs `autocxx`                      | `0.31.0` (Nov 15, 2026) community continuation (`choochmeque`), `rustc 1.88+`, C++14+, vendored `bindgen`       | https://lib.rs/crates/autocxx                                                                                               |

## Living Roc Host ABI Cross-Reference

Cross-language FFI bridge evaluations for `id`, `fleet`, and Roc host runtimes under `pkgs/id/` complement the living Roc host ABI contracts audited at `80dc417aff1d`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
