# `Diplomat` vs. `UniFFI` for Rust Android Kotlin, C/Zig, and Wasm FFI

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
  - [../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md](../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md)
  - [../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)
  - [zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
  - [../software-tools/android-16kb-alignment-ci-check-for-id-mobile.md](../software-tools/android-16kb-alignment-ci-check-for-id-mobile.md)

## 1. Summary & Decision Rule

Choosing between **[Diplomat](https://github.com/rust-diplomat/diplomat)** (`diplomat 0.17.0` / `diplomat-runtime 0.16.1` as of Dec 2026; [parent deep dive](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)) and **[Mozilla UniFFI](../software-tools/mozilla-uniffi-kotlin-swift-rust-bindings.md)** is not an either/or choice—they optimize opposite halves of the FFI boundary:

- **Pick Diplomat** for **synchronous, zero-copy C-ABI libraries** that must serve **C, C++, Zig, Roc host platforms, Android Kotlin (JNA), Python (`nanobind`), .NET (C#), and Browser JS/TS Wasm** from a single `#[diplomat::bridge]` crate without `RustBuffer` serialization or a separate `wasm-bindgen` stack.
- **Pick UniFFI** for **async, callback-heavy mobile SDK cores** that require **first-class Swift + Kotlin** bindings (e.g., async I/O, Tokio-backed sync loops, foreign trait callbacks) where owned `Arc` handles and `RustBuffer` lowering are an acceptable trade-off.
- **Keep raw `jni` (`0.21.1`)** only for thin, Android-only lifecycle glue like `pkgs/id/crates/id-android-remote`'s `android_jni.rs` (currently pinned to `jni = "0.21.1"` with `--features host-jni-check` on Linux CI because `jni 0.22` changed `JNIEnv` string APIs and `jboolean`), where adding a code generator would introduce JNA overhead without multi-language reuse.

## 2. Architecture, ABI Mechanics & Head-to-Head Comparison

| Dimension                           | Diplomat (`0.15`–`0.17`)                                                                    | Mozilla UniFFI                                                      | Raw `jni` (`pkgs/id` current)                                        |
| ----------------------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------- |
| **ABI Wire Model**                  | Direct `extern "C"` + `#[repr(C)]` opaque pointers, slices, writeables (zero serialization) | `RustBuffer` serialize/deserialize + `Arc` handle tables over C ABI | Direct JVM `JNIEnv` calls (`GetStringUTFChars`, direct `ByteBuffer`) |
| **Borrowed Lifetimes**              | First-class in HIR (C++ views; GC edge retention in JS/Kotlin/Dart)                         | Not supported (owned values / `Arc` handles)                        | Manual lifetime pinning via JNI local/global refs                    |
| **Async & Foreign Traits**          | Synchronous-first; limited callback ergonomics                                              | First-class `async fn` + foreign trait callbacks                    | Manual callback bridge into JVM threads                              |
| **Target Languages**                | C, C++, JS/TS (Wasm), Dart, .NET (C#), Kotlin (JNA), Python (`nanobind`)                    | Swift, Kotlin (JNA), Python, Ruby (+ community Go/C#)               | JVM / Android Kotlin & Java only                                     |
| **Zig & Roc Interop**               | Native C99 headers (`diplomat-tool c`) directly consumable by Zig `@cImport` / Roc hosts    | Awkward (C scaffolding assumes UniFFI `RustBuffer` codec)           | Not reusable outside JVM                                             |
| **Wasm (`wasm32-unknown-unknown`)** | Built-in JS/TS backend (`-Zwasm-c-abi=spec` on nightly, or legacy Wasm ABI config)          | Not a primary target (requires separate `wasm-bindgen`)             | Not applicable                                                       |

### Answering the Three Open `r2` Questions

1. **Consuming Diplomat C Headers from Zig `0.16`/`0.17` and Roc Hosts**:
   - Diplomat's `c` backend emits clean, standalone C headers with plain `extern "C"` functions, opaque struct forward declarations, and explicit `*_destroy` functions—zero C++ templates or `RustBuffer` framing.
   - **Zig**: Consumes Diplomat's `c` headers directly via `@cImport` / `translate-c` and links the Rust `staticlib`/`cdylib` cleanly using Zig `0.16`'s ELF linker ([Zig 0.16 Deep Dive](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)).
   - **Roc Host Platforms**: Because Roc platforms already bind C-ABI host functions in Rust/Zig/C, Diplomat's `c` headers map 1-to-1 onto thin Roc host wrappers without duplicating marshaling logic.
2. **Android 16 KB Page Alignment & Kotlin JNA Startup Latency**:
   - **16 KB Alignment**: Both Diplomat's Kotlin backend and UniFFI's Kotlin backend rely on **JNA** (`libjnidispatch.so`) plus the Rust `cdylib` (`lib*.so`). Android 15+ 16 KB ELF page alignment is governed by the linker flags (`-Wl,-z,max-page-size=16384`) on your Rust `cdylib` **and** upgrading the JNA Android AAR to a 16 KB-aligned `libjnidispatch.so` build ([Android 16 KB CI Check](../software-tools/android-16kb-alignment-ci-check-for-id-mobile.md)). Neither Diplomat nor UniFFI breaks 16 KB alignment inherently, but both inherit JNA's native `.so` packaging requirement.
   - **Startup & Call Latency**: JNA incurs reflection/libffi dispatch overhead on cold start and per-call marshaling compared to direct JNI (`jni` crate) or JVM Panama FFM (desktop JVM only; not yet standard on Android ART). For high-frequency per-frame calls (e.g., 60 Hz game ticks or streaming audio), batch calls across the FFI boundary or keep hot loops in Rust/direct JNI.
3. **Diplomat Wasm ABI (`-Zwasm-c-abi=spec` vs. Legacy Wasm ABI)**:
   - As documented in [`rust-diplomat/diplomat`](https://github.com/rust-diplomat/diplomat), generating JS/TS bindings for `wasm32-unknown-unknown` requires choosing between:
     - **Spec C-ABI (`nightly` + `-Zwasm-c-abi=spec`)**: Cleaner multi-value/struct passing aligned with the Wasm C-ABI specification, but ties CI to a pinned nightly Rust toolchain.
     - **Legacy Wasm ABI (`wasm_abi` config option)**: Works on **stable Rust** (`rust-toolchain.toml` stays on stable), at the cost of Diplomat's legacy pointer-out-param shims in generated JS glue.
   - For `developing-today/code`, preferring the **legacy Wasm ABI config on stable Rust** avoids forcing nightly toolchains into Nix/CI until `-Zwasm-c-abi=spec` stabilizes.

## 3. Design Trade-Offs & Failure Modes

- **No First-Class Swift Backend in Diplomat**: Teams shipping native iOS Swift apps without C/C++ wrapper layers still need UniFFI (or a custom Diplomat HIR plugin).
- **Bridge Crate Maintenance & Snapshot Churn**: Diplomat requires maintaining a dedicated `#[diplomat::bridge]` wrapper crate and updating `cargo insta` snapshots whenever exported signatures change; this is a feature for ABI stability (preventing accidental breaking changes) but adds upfront ceremony for rapidly churning prototypes.
- **JNA Packaging Traps on Android**: Shipping an older JNA artifact whose `libjnidispatch.so` lacks 16 KB ELF `LOAD` alignment fails Google Play 16 KB validation even when the Rust `.so` is properly aligned. Always audit every `.so` inside the final APK/AAB.

## 4. Concrete Relevance to `developing-today/code`

- **`id` (`id-android-remote`, `id-wire`, `id-caps`)**: Keep `id-android-remote`'s thin lifecycle bridge on `jni` (tracking the `jni 0.21.1` → `0.22` migration when ready), adopt **Diplomat** (with stable legacy Wasm ABI + `c` + `kotlin`) for pure synchronous protocol/crypto crates like `id-wire` or `id-caps` that need identical bindings across Android, Browser Wasm, and C/Zig, and reserve **UniFFI** if `id` grows a full async Swift + Kotlin mobile SDK.
- **`Roc` & `ROC Arcade` (`#28437`)**: Diplomat's zero-copy `c` + `js` (Wasm) backends let shared Rust DSP/physics/fixed-point helpers plug into native Roc hosts (via C headers) and browser Wasm harnesses without `RustBuffer` copies.
- **`Launchpad`, `Super` & `Fleet`**: Diplomat's `js` (TypeScript) and `python` (`nanobind`) backends allow `Super`/`Launchpad` web UIs and Python automation scripts to call shared Rust validation/policy crates directly with zero serialization boilerplate.

## 5. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Diplomat (`github.com/rust-diplomat/diplomat`) currently ships `diplomat 0.17.0` / `diplomat-runtime 0.16.1`, supports `C`, `C++`, `Dart`, `JavaScript/TypeScript`, `.NET (C#)`, `Kotlin (JNA)`, and `Python (nanobind)`, requires either nightly `-Zwasm-c-abi=spec` or the legacy Wasm ABI config for `wasm32-unknown-unknown`, and powers ICU4X in SpiderMonkey; in `developing-today/code` (`5dd83e74116e`), `pkgs/id/crates/id-android-remote/Cargo.toml` uses raw `jni = "0.21.1"` with `--features host-jni-check` (noting `jni 0.22` API changes).
- **Vendor / Project Claims**: Diplomat's README and Manish Goregaokar's Jun 2026 blog claim its shared HIR plugin interface makes adding new language backends straightforward (`manishearth.github.io`, `github.com/rust-diplomat/diplomat`).
- **Speculation / Engineering Judgement**: On-device Android startup latency deltas between Diplomat JNA, UniFFI JNA, and `id-android-remote`'s raw `jni` bridge should be benchmarked on a physical Android 15+ device before migrating any hot-path mobile API.

## 6. Primary Citations

- [GitHub — `rust-diplomat/diplomat` (`diplomat 0.17.0`, Backends, `-Zwasm-c-abi=spec` & Legacy Wasm ABI)](https://github.com/rust-diplomat/diplomat)
- [Manish Goregaokar — Diplomat: Multi-language FFI for Rust Libraries (Jun 14, 2026)](https://manishearth.github.io/blog/2026/06/14/diplomat-multi-language-ffi-for-rust-libraries/)
- [crates.io — `diplomat-runtime` Crate & Download Metrics](https://crates.io/crates/diplomat-runtime/range/%5E0.12)
- [ICU4X UTW 2026 Slides — SpiderMonkey `JS Temporal` Diplomat FFI Deployment](https://icu4x.unicode.org/slides/utw-2026/index.html)
- [Debian Sources — Thunderbird `diplomat_core` README (Dec 17, 2026)](https://sources.debian.org/src/thunderbird/1%3A161.0-1/comm/third_party/rust/diplomat_core/README.md)
