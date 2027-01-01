# Ditto `safer-ffi` (`0.1.13` -> `0.2.0-rc1` / `0.2.0-alpha.1`, 2025–2026): `ReprC` Type-Level ABI Safety, Trait-Reflected C Headers, `no_std`/`alloc`, and Comparison vs. `cbindgen`, UniFFI, Diplomat & `stabby`

- **Catalog Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Batch ID**: `research-library-lane3-b186-v1`
- **Program Refs**: `Refs #20785`
- **Last Verified**: 2026-12-30
- **Status**: Verified primary-source crate, ABI architecture & late-2026 FFI ecosystem synthesis

## 1. Executive Summary

**`safer-ffi`** (created by Daniel Henry-Mantilla at Ditto, MIT license) is a Rust FFI framework inspired by `#[wasm_bindgen]` that lets Rust libraries export C-ABI functions, constants, and types (`#[ffi_export]`, `#[derive_ReprC]`) without writing raw `unsafe` pointer dereferences or maintaining hand-written C headers ([`safer_ffi` User Guide](https://getditto.github.io/safer_ffi/); [`safer-ffi` on crates.io](https://crates.io/crates/safer-ffi/versions)). Across **2025 and 2026**, the `0.2.0` pre-release line (`0.2.0-rc1` in early 2026 and **`0.2.0-alpha.1`** in late 2026) raised its MSRV to **Rust 1.85.0** (Edition 2024), while preserving full **`no_std`** support with optional **`alloc`** (`safer_ffi::{Box, String, Vec}`) and **`log`** validation hooks ([`safer-ffi` Versions](https://crates.io/crates/safer-ffi/versions); [`safer_ffi` Cargo.toml Guide](https://getditto.github.io/safer_ffi/usage/cargo-toml.html)).

Unlike source-parsing header generators such as `cbindgen` (`v0.29.4`), `safer-ffi` generates C headers through **compile-time-verified Rust trait reflection (`ReprC`) executed via a `headers` Cargo feature** ([`safer_ffi` `lib.rs` Guide](https://getditto.github.io/safer_ffi/usage/lib-rs.html); [We Need Type Information, Not Stable ABI](https://blaz.is/blog/post/we-dont-need-a-stable-abi/)). That design eliminates macro-expansion drift between Rust DLL/shared-library symbols and emitted `.h` headers—making `safer-ffi` a high-signal architectural option for Rust-to-C/Zig/Roc dynamic library boundaries, though its macro rewrite cost and pre-`1.0` status require careful trade-off analysis against `cbindgen`, UniFFI (`v0.33.0`), Diplomat, and `stabby` (`v72.1.16`) ([Lib.rs — FFI](https://lib.rs/development-tools/ffi)).

## 2. Core Architecture: `ReprC`, `#[ffi_export]` & Runtime-Reflected Headers

Traditional Rust C-FFI forces every exported function to accept raw `*const T` / `*mut T` pointers, manually check for `NULL`, convert slices/strings inside `unsafe` blocks, and keep a separate `.h` file (or `cbindgen.toml`) synchronized. `safer-ffi` shifts those invariants into the Rust type system:

| Layer                               | Mechanism in `safer-ffi` (`0.2.0-alpha.1` / `0.2.0-rc1`)                                                                                                                              | Safety & Ergonomic Payoff                                                                                                                                                                                                                              |
| :---------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Type-Safe FFI Primitives**        | Replaces raw `*mut T` with `Option<&mut T>`, nullable/non-null slices (`c_slice`), C strings (`char_p`), and FFI-safe owned containers (`repr_c::Box`, `String`, `Vec` under `alloc`) | Eliminates ad-hoc `unsafe` null-pointer checks at function entry; enforces `ReprC` layout bounds at compile time ([User Guide](https://getditto.github.io/safer_ffi/); [Cargo.toml Guide](https://getditto.github.io/safer_ffi/usage/cargo-toml.html)) |
| **Export Macros**                   | `#[ffi_export]` on functions, `const`s, and standalone types; `#[derive_ReprC]` on custom structs/enums (`static` exports not yet supported)                                          | Single annotation generates the `extern "C"` shim and registers the item in the header inventory ([`lib.rs` Guide](https://getditto.github.io/safer_ffi/usage/lib-rs.html))                                                                            |
| **Trait-Based Header Generation**   | `cfg(feature = "headers")` enables `safer_ffi::headers::builder().to_file("...h")?.generate()?` inside a library test/binary                                                          | Because `rustc` evaluates `ReprC` trait impls _after_ macro expansion and type resolution, emitted headers cannot drift from compiled ABI layouts ([`lib.rs` Guide](https://getditto.github.io/safer_ffi/usage/lib-rs.html))                           |
| **Runtime Boundary Sanity (`log`)** | Optional `log` feature logs `error!` diagnostics when semi-checked C-to-Rust casts fail (e.g., invalid `bool` byte outside `0`/`1`)                                                   | Surfaces foreign-caller UB at the ABI edge during integration testing instead of silently corrupting state ([Cargo.toml Guide](https://getditto.github.io/safer_ffi/usage/cargo-toml.html))                                                            |
| **`no_std` & `alloc` Granularity**  | `default-features = false` runs in pure `no_std`; adding `features = ["alloc"]` unlocks `Box`/`String`/`Vec` without `std`                                                            | Directly usable in embedded, kernel, or minimal Roc/Wasm host environments ([Cargo.toml Guide](https://getditto.github.io/safer_ffi/usage/cargo-toml.html))                                                                                            |

## 3. Design Trade-Offs & Failure Modes

1. **Rewrite Overhead & Macro Lock-In**: Adopting `safer-ffi` requires expressing the FFI boundary using `safer-ffi`'s `ReprC` types and macros (`#[derive_ReprC]`, `#[ffi_export]`). As recent 2026 SDK teams evaluating `cbindgen` vs. `diplomat`/`safer-ffi` noted, retrofitting an existing large C-ABI surface into a macro-specific type hierarchy can carry disproportionate churn when a thin `cbindgen` header over plain `#[repr(C)]` structs already suffices ([UniDesktop SDK Issue `#6`, Oct 2026](https://github.com/UniDesktop/SDK/issues/6)).
2. **Pre-`1.0` Versioning & Feature Churn**: Even in late 2026, `safer-ffi` remains on `0.2.0-alpha.1` / `0.2.0-rc1` (with the official guide still carrying an alpha warning), and `static` item exports remain unsupported ([User Guide](https://getditto.github.io/safer_ffi/); [`safer-ffi` Versions](https://crates.io/crates/safer-ffi/versions)).
3. **Header Generation Requires Compiling & Running Target Code**: Because header emission runs Rust code (`builder().generate()`), cross-compiling a DLL/shared library for Android ARM64 or Windows requires running the header-generation test binary on the host (with identical pointer-width / target-feature assumptions) rather than running a pure static AST pass like `cbindgen`.
4. **C ABI Panics & Unwinding**: Crossing an `extern "C"` boundary with a Rust panic remains UB unless caught/aborted (or explicitly typed via `extern "C-unwind"`), and dynamic library unloading still risks dangling vtable/function pointers if callers retain callbacks after `dlclose` ([NullDeref — Plugins in Rust](https://nullderef.com/blog/plugin-abi-stable/)).

## 4. Late-2026 Rust FFI & DLL ABI Comparison

| Tool / Crate (Late-2026 Version)                                | Primary Target                        | Header / Binding Mechanism                               | Best Fit & Trade-Off                                                                                                                                                                                             |
| :-------------------------------------------------------------- | :------------------------------------ | :------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`safer-ffi`** (`0.2.0-alpha.1` / `0.2.0-rc1`, MIT, MSRV 1.85) | Rust -> C (plus C callbacks)          | Rust `ReprC` trait reflection via `headers` feature      | Strongest compile-time C-FFI safety (`Option<&mut T>`, `no_std`); requires `ReprC` type annotations ([crates.io](https://crates.io/crates/safer-ffi/versions))                                                   |
| **`cbindgen`** (`v0.29.4`)                                      | Rust -> C / C++                       | External source-level parser (`cbindgen.toml`)           | Zero runtime/macro dependency on plain `#[repr(C)]` code; can misparse complex macros/generics ([Lib.rs](https://lib.rs/development-tools/ffi); [blaz.is](https://blaz.is/blog/post/we-dont-need-a-stable-abi/)) |
| **Mozilla `uniffi`** (`v0.33.0`)                                | Rust -> Kotlin, Swift, Python, Ruby   | Proc-macros / UDL + foreign scaffolding codegen          | Best for Android Kotlin / iOS Swift app cores (`id`); higher marshaling overhead than raw C ABI ([Lib.rs](https://lib.rs/development-tools/ffi))                                                                 |
| **Diplomat**                                                    | Rust -> C, C++, JS/Wasm, Dart, Kotlin | Dedicated `diplomat_core` AST/HIR over FFI bridge module | Clean multi-language idioms without parsing whole crate; restricts bridge syntax ([blaz.is](https://blaz.is/blog/post/we-dont-need-a-stable-abi/))                                                               |
| **`stabby`** (`v72.1.16`) / **`abi_stable`**                    | Rust <-> Rust dynamic plugins         | Stable Rust ABI layouts + compact sum-types (`no_std`)   | Rust-to-Rust `.so`/`.dll` plugins without C lowering; not aimed at C/Zig/Roc consumers ([Lib.rs](https://lib.rs/development-tools/ffi); [NullDeref](https://nullderef.com/blog/plugin-abi-stable/))              |

## 5. Concrete Relevance to `id`, Roc, Zig & DLL/ABI Boundaries

- **Rust <-> Zig / Roc Platform Hosts**: Because Zig (`@cImport` / `zig translate-c`) and Roc platform hosts consume standard C headers directly, `safer-ffi`'s `no_std` + `alloc` trait-reflected `.h` output guarantees that exported Rust DLL/shared-library signatures match `rustc`'s exact post-macro layout—complementing `abi-cafe` / `libabigail` (`abidiff`) CI checks.
- **Decision Boundary for `id` (Android / Desktop / Wasm)**:
  - Use **UniFFI (`v0.33.0`)** or **Diplomat** for high-level Kotlin/Swift mobile SDK surfaces where ergonomic classes/async futures matter more than raw C structs.
  - Use **`safer-ffi`** (pinned to a verified `0.2.0` tag) for **low-level, `no_std`-capable C-ABI DLLs** consumed by Zig, Roc hosts, or C/C++ plugins where eliminating manual `unsafe` pointer boilerplate and header drift justifies the `ReprC` annotations.
  - Keep **`cbindgen` (`v0.29.4`)** for small, stable, hand-audited `#[repr(C)]` headers (such as Arrow C Data Interface or minimal Roc host shims) where zero extra proc-macro dependencies are preferred.

## 6. Related Catalog Entries

- [`abi-cafe` & `libabigail` `abidiff` Cross-Compiler C ABI Verification](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [`cbindgen` Reference](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)
- [UniFFI Reference](./android-17-webgpu-memory-limiter-and-uniffi-coroutines-for-id-starter.md)
- [Diplomat Reference](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [Apache Arrow C Data & Device ABI (`arrow-rs` 58–60.2)](./apache-arrow-c-data-and-device-abi-and-arrow-rs-58-to-602-2025-2026-zero-copy-dll-ffi-release-callbacks-parquet-late-materialization-and-variant-for-fleet-id-and-roc-2026.md)

## 7. Sources

1. [Ditto `safer_ffi` User Guide — Introduction](https://getditto.github.io/safer_ffi/)
2. [`safer-ffi` Versions (`0.2.0-alpha.1`, `0.2.0-rc1`, MSRV 1.85.0, MIT) — crates.io](https://crates.io/crates/safer-ffi/versions)
3. [Ditto `safer_ffi` User Guide — `Cargo.toml` (`no_std`, `alloc`, `log`, `headers`)](https://getditto.github.io/safer_ffi/usage/cargo-toml.html)
4. [Ditto `safer_ffi` User Guide — `src/lib.rs` & Header Generation](https://getditto.github.io/safer_ffi/usage/lib-rs.html)
5. [`safer_ffi::headers` API Documentation](https://getditto.github.io/safer_ffi/rustdoc/safer_ffi/headers/index.html)
6. [Lib.rs — Rust FFI Ecosystem Index (`cbindgen v0.29.4`, `uniffi v0.33.0`, `stabby v72.1.16`, `cxx v1.0.206`)](https://lib.rs/development-tools/ffi)
7. [Blaz — _We Need Type Information, Not Stable ABI_ (`cbindgen`, `diplomat`, `abi_stable`)](https://blaz.is/blog/post/we-dont-need-a-stable-abi/)
8. [NullDeref — _Plugins in Rust: Reducing the Pain with Dependencies_ (`safer-ffi`, `abi_stable`, `C-unwind`)](https://nullderef.com/blog/plugin-abi-stable/)
9. [UniDesktop SDK Issue `#6` — `cbindgen` vs. `diplomat`/`safer-ffi` Trade-Offs (Oct 2026)](https://github.com/UniDesktop/SDK/issues/6)
