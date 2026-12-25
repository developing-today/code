# Diplomat (`rust-diplomat` `0.12`–`0.15`, 2025–2026): Zero-IDL C-ABI Multi-Language FFI, Cross-Boundary Lifetimes, and ICU4X Production Patterns

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md](./diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md)
  - [../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md](../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md)
  - [../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)
  - [zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)

## 1. Architecture & Design Philosophy

**Diplomat** (`rust-diplomat/diplomat`) is a multi-language FFI code generator created by Manish Goregaokar and the Unicode **ICU4X** team to expose a single Rust library as an **idiomatic, ready-to-use native library** across many host languages without maintaining a separate IDL file ([Diplomat: Multi-language FFI for Rust Libraries, Jun 2026](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/); [diplomat-runtime crates.io](https://crates.io/crates/diplomat-runtime/range/%5E0.12)).

- **Unidirectional "Rust-as-Hub" Architecture**: Unlike bidirectional pair-specific tools (`cxx`, `PyO3`, `wasm-bindgen`), Diplomat separates a thin `#[diplomat::bridge]` Rust module from core Rust crates. The proc macro emits plain `extern "C"` functions and `#[repr(C)]` structs, while `diplomat-tool <language> <path>` reads the Rust bridge into a shared **HIR (High-level Intermediate Representation)** and generates idiomatic bindings for:
  - **`c`**, **`cpp`** (wrapping opaque Rust types in `std::unique_ptr`),
  - **`js`** (JavaScript + TypeScript over `wasm32-unknown-unknown`),
  - **`dart`**, **`kotlin`** (via JNA), **`python`** (via `nanobind`),
  - plus external community backends (`java`, `jolt-diplomat` targeting `diplomat-tool ^0.15`) ([Diplomat Jun 2026](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/); [jolt-diplomat](https://github.com/jolt-lang/jolt-diplomat)).
- **First-Class Lifetimes Across FFI**: Diplomat tracks Rust borrow lifetimes (`impl MyType { fn get_foo(&self) -> &Foo }`) in its HIR so C++ can emit borrowed views and GC languages (JS/Dart/Kotlin) can retain hidden edge references to keep the parent opaque handle alive while a borrowed child exists ([Diplomat Jun 2026](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/)).
- **Per-Backend Idiomatic Mapping**: `#[diplomat::attr(<cfg>, ...)]` customizes APIs per target (`disable`, `rename` for overloading, `namespace`, `constructor` / `named_constructor`, `iterator` / `iterable`, `getter` / `setter`, `indexer`, operator overloading). Rust `Result<T, E>` maps to Kotlin's `Result` type, `std::expected`/result wrappers in C++, and native exceptions in JS, Dart, and Python.

## 2. Production Adoption & 2025–2026 State

- **ICU4X & Browser Engines (Verified)**: Diplomat powers **ICU4X** in production, including SpiderMonkey C++ calling Rust `icu_calendar` via Diplomat FFI for `JS Temporal` calendar arithmetic and non-Gregorian calendars ([ICU4X UTW 2026 Slides](https://icu4x.unicode.org/slides/utw-2026/index.html)).
- **Ecosystem Scale**: `diplomat-runtime` (`~575 SLoC`, `15.2 KiB` crate) passed **`12.69M+` recent 90-day downloads** on crates.io (driven largely by ICU4X), with `diplomat-tool` advancing from `0.12.0` (May 2025) through **`^0.15`** in 2026 ([diplomat-runtime crates.io](https://crates.io/crates/diplomat-runtime/range/%5E0.12); [jolt-diplomat](https://github.com/jolt-lang/jolt-diplomat)).

## 3. Diplomat vs. UniFFI: ABI & Engineering Trade-Offs

| Dimension              | Diplomat (`0.12`–`0.15`)                                                         | Mozilla UniFFI                                                  |
| :--------------------- | :------------------------------------------------------------------------------- | :-------------------------------------------------------------- |
| **FFI Mechanism**      | Direct `extern "C"` + `#[repr(C)]` opaque pointers & slices (zero serialization) | Lowering/lifting buffer serialization (`RustBuffer`) over C ABI |
| **Borrowed Lifetimes** | Supported in HIR across FFI boundaries                                           | Owned/Arc handles; no borrowed reference lifetimes              |
| **Target Matrix**      | C, C++, JS/TS (Wasm), Dart, Kotlin (JNA), Python (`nanobind`)                    | Swift, Kotlin, Python, Ruby (+ community C#/Go)                 |
| **Async & Callbacks**  | Primarily synchronous FFI; callbacks limited                                     | Built-in `async fn` & foreign trait callbacks                   |
| **Wasm Support**       | First-class JS/TS backend (`-Zwasm-c-abi=spec` or legacy Wasm ABI)               | Not a primary target (use `wasm-bindgen` separately)            |

- **Failure Modes & Constraints**:
  1. **No First-Class Swift Backend Yet**: Unlike UniFFI (the proven choice for Swift + Kotlin mobile cores like Automerge), Diplomat's core matrix lacks an official Swift backend, requiring C/C++ interop if targeting iOS directly ([xNet Multi-Language Core Exploration](https://github.com/crs48/xNet/blob/main/docs/explorations/0210_%5B_%5D_NATIVE_SWIFT_SDK_AND_PORTABLE_MULTI_LANGUAGE_CORE.md)).
  2. **Wasm C-ABI Nightly Flag Nuance**: Generating JS/TS bindings for `wasm32-unknown-unknown` requires either nightly `-Zwasm-c-abi=spec` or explicitly configuring Diplomat's legacy Wasm ABI mode ([diplomat-runtime crates.io](https://crates.io/crates/diplomat-runtime/range/%5E0.12)).
  3. **Explicit Bridge Boilerplate**: Because Diplomat intentionally avoids leaking FFI concerns into primary Rust crates, authors maintain a thin `#[diplomat::bridge]` wrapper crate and update snapshot tests (`cargo insta`) on API changes.

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: Diplomat's HIR architecture, `#[diplomat::attr]` customization set, supported backends (`c`, `cpp`, `js`, `dart`, `kotlin`, `python-nanobind`), SpiderMonkey `JS Temporal` / `icu_calendar` production deployment, `diplomat-runtime` crate size (`575 SLoC`) and `12.69M+` 90-day downloads, and `wasm32` `-Zwasm-c-abi=spec` requirement.
- **Project Claims**: Manish Goregaokar notes that adding new Diplomat backends is "pretty easy" due to the shared HIR; real effort still depends on target memory-management and lifetime edge cases.
- **Speculation / Open Questions**: Whether Zig or Roc host-ABI bindings could be generated cleanly as a custom Diplomat backend from the shared HIR, or whether raw C headers emitted by Diplomat's `c` backend already suffice for Zig `@cImport` / Roc platforms.

## 5. Relevance to `id`, `Roc Arcade`, and Android/Wasm Libraries

- **Zero-Copy C-ABI Hub**: For pure computational or protocol Rust libraries (e.g. `id` crypto/sync primitives, `Roc Arcade` fixed-point math or audio DSP) that must be consumed from **C/Zig, Android Kotlin, Python, and Browser Wasm** without `RustBuffer` serialization overhead, Diplomat's `c` + `kotlin` + `js` backends provide a single zero-copy ABI hub.
- **Next Step**: Benchmark Diplomat (`c`/`kotlin`/`js`) vs. UniFFI for `id`'s Android/Wasm core in [diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md](./diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md).
