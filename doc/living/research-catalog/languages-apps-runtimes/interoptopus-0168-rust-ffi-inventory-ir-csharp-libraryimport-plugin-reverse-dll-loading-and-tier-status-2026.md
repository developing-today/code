# Interoptopus v0.16.8 (Dec 2026): Proc-Macro Inventory IR, Tier-1 C# `[LibraryImport]`, Reverse `plugin!` DLL Loading, and Tier-2 C/Python Suspension

- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Tracking**: `Refs #20785`
- **Last Verified**: 2027-01-02
- **Primary Sources**:
  - [ralfbiedert/interoptopus (GitHub)](https://github.com/ralfbiedert/interoptopus)
  - [Interoptopus Architecture](https://interoptopus.rs/architecture)
  - [interoptopus_backend_csharp (docs.rs)](https://docs.rs/interoptopus_backend_csharp/)
  - [Cross-Platform Business Logic in Rust (ForgeStream, Nov 2025)](https://forgestream.idverse.com/blog/20251105-crossplatform-business-logic-in-rust/)
  - [What's the differences between cbindgen and safer-ffi? (users.rust-lang.org)](https://users.rust-lang.org/t/whats-the-differences-between-cbindgen-and-safer-ffi/126162)

## Executive Summary

**Interoptopus** ([ralfbiedert/interoptopus](https://github.com/ralfbiedert/interoptopus), MIT license, 507 stars, 52 forks) reached **`v0.16.8`** (`62e3685`) in late December 2026 (released ~Dec 30, 2026) with an MSRV of Rust `1.93` (downgraded from `1.94` roughly nine months earlier). Unlike pure C-header generators (`cbindgen`) or mobile-first IDL/proc-macro suites (`UniFFI`, `Diplomat`), Interoptopus compiles Rust FFI annotations (`#[ffi]`, `#[ffi(service)]`, and `plugin!`) into a deterministic `Id`-keyed **`Inventory` intermediate representation (IR)** that feeds a two-stage backend compiler (`tera 2.0.0-alpha.6` templating + convergence passes).

For `developing-today/code`, Interoptopus has **two standout architectural strengths and one critical ecosystem caveat**:

1. **Tier-1 Rust ↔ C# / .NET Bidirectional Interop**: `interoptopus_csharp` is actively maintained for production use, emits modern `.NET [LibraryImport]` bindings, and requires a C# interop test for every new feature or pattern.
2. **Reverse `plugin!` Foreign DLL Loading**: Beyond exporting Rust libraries to foreign hosts, the `plugin!` macro generates Rust structs holding function pointers, a generic runtime loader stub, and method dispatchers so a Rust host can load foreign DLLs or `.NET` AOT native binaries—while backends emit the foreign stub (such as `Plugin.cs`) and glue trampolines.
3. **Critical Caveat — Suspended C & Python Backends**: As of `v0.16.8`, both **C (`interoptopus_c`)** and **Python (`interoptopus_cpython`)** are marked **Tier 2 (currently suspended, contributors wanted)**. Teams needing turnkey C headers, Kotlin/Android, or Python bindings should continue anchoring on `Diplomat`, `UniFFI`, `safer-ffi`, or `cbindgen` rather than assuming Interoptopus's C/Python backends are production-ready out of the box.

## Release & Maintainer Snapshot (`v0.16.8`)

| Attribute           | Verified State (`v0.16.8`, Dec 2026)                                                                                         |
| :------------------ | :--------------------------------------------------------------------------------------------------------------------------- |
| Repository          | [ralfbiedert/interoptopus](https://github.com/ralfbiedert/interoptopus) (`@ralfbiedert`)                                     |
| License             | MIT                                                                                                                          |
| Latest Release      | `v0.16.8` (`62e3685`, ~Dec 30, 2026; managed via `release-plz`)                                                              |
| MSRV                | Rust `1.93` (downgraded from `1.94`)                                                                                         |
| Community Footprint | 507 stars, 52 forks                                                                                                          |
| Template Engine     | `tera 2.0.0-alpha.6`                                                                                                         |
| Tier-1 Backend      | **C# (`interoptopus_csharp`)** — active maintenance, production use, `.NET [LibraryImport]`, mandatory interop test coverage |
| Tier-2 Backends     | **C (`interoptopus_c`)**, **Python (`interoptopus_cpython`)** — **currently suspended, contributors wanted**                 |
| Community Backends  | **Delphi (`interoptopus_delphi`)** + out-of-tree custom backends against `Inventory` IR                                      |

## Architecture: Compile-Time Checks, `Inventory` IR, and Two-Stage Backends

Per the [Interoptopus Architecture](https://interoptopus.rs/architecture) specification, the toolchain splits FFI generation into three decoupled stages:

### 1. Proc Macros & IDE-Visible `const {}` Safety Checks

- **`#[ffi]`**: Attaches layout and calling-convention metadata to Rust functions, structs, enums, and callbacks at compile time while injecting `const {}` FFI-safety assertions so invalid FFI layouts fail directly in the IDE before codegen runs.
- **`#[ffi(service)]` (`#[ffi] impl` on opaque structs)**: Emits constructor, method, and destructor trampolines that map cleanly to object-oriented handles in target languages.
- **Async Lowering**: `async` methods on services lower to callback-based trampolines that integrate with the target language's native async runtime rather than forcing a single blocking thread model.
- **Reverse Interop (`plugin!` macro)**: Generates Rust-side structs containing function-pointer tables, a generic runtime loader stub, and method dispatchers so a Rust binary can dynamically load foreign native plugins (for example, `.NET` AOT DLLs). On the foreign side, the backend emits stub files (such as `Plugin.cs`) and glue trampolines matching the Rust host ABI.

### 2. Deterministic `Inventory` IR

- All exported items aggregate into an `Inventory` IR keyed by deterministic `Id` values covering primitive and composite types, functions, and higher-level patterns (structs, data-enums, callbacks, services, async methods, and `Result`-based error handling).
- Because the IR is an explicit data structure, **codegen plugins** can inspect or transform the `Inventory` before any target backend renders files. This also makes out-of-tree backends viable without forking the core macro crate.

### 3. Two-Stage Backend Compiler

- **Model Passes (Iterative Convergence)**: Run repeatedly until convergence to assign target type IDs and classify structs, classes, enums, delegates, and higher-level patterns.
- **Output Passes & Final Assembly**: Render target-language code fragments from the converged model, followed by a final assembly pass that emits the finished binding files.

## Safety Model & Performance Trade-Offs

Interoptopus explicitly frames its design philosophy as **"robust" rather than "safe"**:

- It deliberately avoids the heavy marshalling and copy overhead required to mirror Rust's full borrow-checker, ownership, and aliasing invariants across every foreign boundary.
- **Vendor-Reported Call Overhead** ([ralfbiedert/interoptopus](https://github.com/ralfbiedert/interoptopus)):
  - Plain calls, most structs, enums, and services: **1–10 ns** (near-zero FFI overhead).
  - Serialized payloads: scales linearly with payload size.
  - Hosting the `.NET` runtime as a reverse plugin: adds roughly **~20 MB** footprint overhead.

## Comparison Against Sibling Rust FFI & Plugin Boundary Tools

| Tool                       | Primary Strength                                                                        | Bidirectional / Reverse Plugin Load                                 | C / Kotlin / Python Readiness                               | Safety vs. Overhead Posture                                                     |
| :------------------------- | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------ | :---------------------------------------------------------- | :------------------------------------------------------------------------------ |
| **Interoptopus `v0.16.8`** | Tier-1 **C# / `.NET [LibraryImport]`**, deterministic `Inventory` IR, `const {}` checks | **Yes (`plugin!` macro)** — Rust host loads foreign/`.NET` AOT DLLs | C & Python **Tier-2 suspended**; no official Kotlin backend | "Robust" over strict Rust safety; 1–10 ns plain/service calls (vendor-reported) |
| **UniFFI**                 | Turnkey mobile & scripting FFI (Kotlin, Swift, Python, Ruby + async/coroutines)         | Primarily Rust-as-library (callbacks/trait interfaces supported)    | Strong (Kotlin/Android, Swift, Python, Ruby)                | High safety via lifting/lowering serialization                                  |
| **Diplomat**               | Zero-IDL proc macros, zero-alloc `DiplomatWrite` strings, ICU4X-proven                  | Rust-as-library                                                     | Strong (C, C++, JS/Wasm, Dart, Kotlin, Python)              | Strict lifetime & ownership modeling over C ABI                                 |
| **safer-ffi**              | `#[ffi_export]` + `ReprC` layout proofs, auto C headers, `dyn` trait vtables            | Rust-as-library                                                     | Strong C header generation                                  | Compile-time `ReprC` layout safety                                              |
| **cbindgen**               | Lightweight C/C++ header extraction from existing `extern "C"` Rust code                | Manual (`libloading`/`dlopen2` required)                            | Strong C/C++ headers                                        | Minimal abstraction; caller owns ABI discipline                                 |
| **stabby**                 | Rust-to-Rust ABI-stable plugin boundaries, niche-optimized sum types, vtables           | Rust-to-Rust dynamic loading (with `libloading`)                    | Rust-only ABI                                               | Rust type-system ergonomics across `cdylib`                                     |

## Practical Fit for `developing-today/code` (`id`, `fleet`, Zig & Roc Hosts)

1. **Keep `Diplomat` / `UniFFI` / `safer-ffi` for Android Kotlin, Wasm, and C-ABI deliverables**: Because `interoptopus_c` and `interoptopus_cpython` are currently suspended in `v0.16.8`, Interoptopus should **not** be selected as the primary C-header or Python generator for `id`, `fleet`, or Roc C-ABI hosts.
2. **Adopt Interoptopus when a `.NET` / C# surface enters scope**: If a Windows desktop client, Unity/Godot C# game tool (relevant to the ROC Arcade ecosystem), or `.NET` enterprise integration needs low-nanosecond Rust bindings or reverse-loaded `.NET` AOT plugins, `interoptopus_csharp` + `plugin!` is the strongest Rust-native option.
3. **Reference the `Inventory` IR + `plugin!` Pattern for Custom Zig/Roc Codegen**: Even without adopting Interoptopus's C backend directly, its deterministic `Id`-keyed `Inventory` IR and two-stage convergence pipeline provide a clean reference architecture if `developing-today/code` ever builds an out-of-tree backend targeting Zig `@cImport`-free native structs or Roc platform host glue.
4. **Harden Dynamic Loading Around `plugin!`**: Any reverse-loaded foreign DLL still inherits OS dynamic-loader search-order and lifetime risks; pair `plugin!` boundaries with the search-order hardening and ABI guardrails documented in our dynamic-loading catalog entry.

## Related Catalog Entries

- [Diplomat 0.12 to 0.15 (2025–2026): Zero-IDL Rust C-ABI FFI, Lifetimes, Kotlin, C++, Wasm, and ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [Ditto `safer-ffi` (2025–2026): `ReprC` Macro ABI Boundaries, Auto C Headers, `dyn` Trait Vtables, and vs. `cbindgen`, `UniFFI`, and `Diplomat`](./ditto-safer-ffi-2025-2026-repr-c-macro-abi-boundaries-auto-c-headers-dyn-trait-vtables-and-vs-cbindgen-uniffi-diplomat-for-rust-zig-and-roc-dlls-2026.md)
- [Rust `bindgen` 0.73.2 and `cbindgen` 0.29.3 vs. `Diplomat` and `UniFFI` for `id` and Roc C-ABI](./rust-bindgen-0732-and-cbindgen-0293-vs-diplomat-and-uniffi-for-id-and-roc-c-abi-2026.md)
- [UniFFI 0.32, `jni-parse-rs`, and Diplomat 0.17 Rust FFI 2026 Refresh](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [`stabby` 72.1.16 and Rust ABI-Stable Plugin Boundaries (2025–2026): Niche Sum Types, Vtables, `libloading`, and Safe Linking](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
- [Rust Dynamic Library Loading (2025–2026): `libloading` 0.9.1, `dlopen2` 0.9.0, `dlopen-rs` 0.9.0, Search-Order Hardening, and FFI ABI Guardrails](./rust-dynamic-library-loading-2025-2026-libloading-091-dlopen2-090-dlopen-rs-090-search-order-hardening-and-ffi-abi-guardrails-for-id-fleet-and-roc-2026.md)
