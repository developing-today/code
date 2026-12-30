# Mozilla UniFFI: Direct Kotlin JNI, `uniffi_parse_rs` & Zero-Copy Mobile FFI

- **Status**: `r2` (Deep Research Article)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`am-catalog-promotion-124951`)
- **Last Verified**: 2026-12-28
- **Tracking**: Refs #20785

## Executive Summary

**Mozilla UniFFI** (`mozilla/uniffi-rs`, `0.33.x` series in late 2026) has closed its two biggest historical bottlenecks for Android and multi-platform Rust cores: **JNA marshaling overhead** and **build-before-bindgen friction** ([mozilla/uniffi-rs](https://github.com/mozilla/uniffi-rs), [UniFFI CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)). Alongside its experimental direct **`uniffi-bindgen-kotlin-jni`** backend (`#2911`), UniFFI 2026 added a per-thread JNA status-buffer optimization (`#3011`), zero-copy `&[u8]` (`#2878`) and `&mut [u8]` (`#2940`) `ByteBuffer` borrowing, and **`uniffi_parse_rs`** (`#2841` / `#2932`) to generate foreign bindings directly from Rust source without compiling the `cdylib` first.

For `developing-today`'s Android/Kotlin (`id`, `Launchpad`, `Super`) and cross-platform clients, pairing UniFFI with **Gobley** (`dev.gobley.cargo` + `dev.gobley.uniffi`) lets a single Rust core expose idiomatic Kotlin bindings directly into Kotlin Multiplatform `commonMain` (JNI `.so` on Android/JVM, `cinterop` `.a` on iOS) with zero hand-written JNI glue ([Gobley Tutorial](https://gobley.dev/docs/tutorial/), [KMP C++/Rust Interop Guide, Dec 21, 2026](https://medium.com/@prakash_ranjan/bridging-kotlin-multiplatform-with-c-and-rust-a-practical-guide-to-low-level-interop-88045a7d960a)).

## History & Evolution

1. **UDL + JNA Era (2020–2024)**: Early UniFFI required duplicating Rust signatures in `.udl` interface definition files, compiling the target `cdylib` to extract metadata, and routing every Android Kotlin call through JNA (`libjnidispatch.so`), adding APK overhead and per-call `Structure` allocation costs.
2. **Proc-Macro & Library Mode (2024–2025)**: `#[uniffi::export]` proc-macros eliminated most `.udl` boilerplate, while `async` trait/future support bridged Tokio into Kotlin Coroutines and Swift Concurrency.
3. **Direct JNI, Zero-Copy & Source Parsing (2026, `0.33.x`)**:
   - **`uniffi-bindgen-kotlin-jni` (`#2911`)**: Introduced direct JNI Kotlin bindings (bypassing JNA), custom `bindings.kotlin.loader_function` support, and fixes for resolving Kotlin JNI callbacks invoked from Rust-created threads ([UniFFI CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)).
   - **JNA Call-Status Optimization (`#3011`)**: Even on the stable JNA backend, calls no longer allocate a JNA `Structure` on every invocation—FFI status writes into a reusable per-thread buffer and allocates a `Structure` only on failure.
   - **`uniffi_parse_rs` (`#2841` / `#2932`)**: Parses Rust sources directly (`uniffi-bindgen src:<crate>`), unblocking IDE/Gradle codegen before Cargo finishes linking `.so` artifacts.
   - **Zero-Copy Byte Borrowing (`#2878`, `#2940`)**: Synchronous exported functions accept `&[u8]` and `&mut [u8]` mapped to direct `java.nio.ByteBuffer` on Kotlin and `Data`/`inout Data` on Swift.

## Architecture & Binding Mechanics

### Direct JNI (`uniffi-bindgen-kotlin-jni`) vs. Optimized JNA

Answering Research Question 1: comparing the two Kotlin backends on Android ARM64:

| Dimension               | `uniffi-bindgen-kotlin-jni` (Experimental, `#2911`)                                                                          | Kotlin JNA Backend (with `#3011` per-thread buffer)                                                                                            |
| :---------------------- | :--------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------- |
| **Call dispatch path**  | Direct C-JNI `JNIEnv` entrypoints compiled into the crate                                                                    | JNA dynamic `libffi` dispatch via `libjnidispatch.so`                                                                                          |
| **Per-call overhead**   | Lowest; Mozilla benchmarks show large speedups over JNA for high-frequency calls                                             | Significantly improved in 2026 (`#3011` removes per-call `Structure` allocation for primitives/objects), but still pays `libffi` call overhead |
| **APK size impact**     | Eliminates JNA AAR (`net.java.dev.jna:jna`, ~150–300 KB per ABI for `libjnidispatch.so` + Java reflection classes)           | Requires bundling `jna@aar` across every Android ABI (`arm64-v8a`, `x86_64`)                                                                   |
| **Production maturity** | Explicitly marked **experimental** ("use at your own risk"); rapid fixes landing (e.g., Rust-thread JNI callback resolution) | Battle-tested in Firefox Android / Mozilla Application Services                                                                                |
| **Library loading**     | Supports custom `bindings.kotlin.loader_function` (useful for ReLinker / custom Nix-built `.so` paths)                       | Standard JNA `Native.load` with configurable overrides                                                                                         |

### Zero-Copy `ByteBuffer` & `uniffi_parse_rs`

- **Zero-Copy Contract**: Under `#2878`/`#2940`, `[ByRef] bytes` or `fn process(buf: &[u8])` / `fn fill(buf: &mut [u8])` requires Kotlin callers to pass a **direct** `java.nio.ByteBuffer` (`ByteBuffer.allocateDirect(n)`), not a heap `ByteArray`. Rust borrows the underlying direct memory pointer without allocating or copying a `RustBuffer`—ideal for `id-store` blob chunks, Bao slices, or ROC Arcade framebuffers.
- **Limitation**: Zero-copy `&[u8]`/`&mut [u8]` is supported on **synchronous** exported Rust functions only; `async` FFI functions still copy owned `Vec<u8>` buffers because the borrowed JVM direct buffer cannot safely outlive the JNI call frame across await points.
- **`uniffi_parse_rs` Caveat**: Parsing Rust source directly eliminates the compile-first bottleneck for Gradle syncs, but complex macro-generated exports or `cfg`-gated types still need verification against compiled metadata in CI.

### Async Foreign Futures & Cancellation Safety

Answering Research Question 2: UniFFI bridges Rust `async fn` (including `Pin<Box<dyn Future>>` detection added in late 2026) into Kotlin Coroutines (`suspend fun`) and Swift `async/await` via a poll-callback state machine (`RustFuture`):

- **Runtime Independence**: UniFFI does not hard-couple callers to a single executor, but Tokio-backed crates (`iroh`, `reqwest`) must annotate `#[uniffi::export(async_runtime = "tokio")]` so futures poll inside a live Tokio reactor rather than panicking with "no reactor running."
- **Cancellation Semantics**: Cancelling a Kotlin Coroutine or Swift `Task` invokes `rust_future_cancel`, which drops the Rust future at its next poll point. Long-running synchronous CPU loops inside an `async fn` (e.g., hashing a 100 MiB blob without yielding) will **not** observe cancellation until the next `.await`; use `tokio::task::spawn_blocking` or chunked yields.
- **Async Primary Constructors Disallowed**: Late-2026 UniFFI explicitly fails binding generation for `async` primary constructors in Kotlin and Python (use a named `async fn open(...)` factory method or exclude via `uniffi.toml`).

### Gobley Kotlin Multiplatform (`Android` + `JVM Desktop` + `iOS`)

Answering Research Question 3: **Gobley** (`dev.gobley.cargo` + `dev.gobley.uniffi` + `org.jetbrains.kotlin.plugin.atomicfu`) bridges UniFFI into Kotlin Multiplatform (`commonMain`) ([Gobley Tutorial](https://gobley.dev/docs/tutorial/), [KMP Interop Guide](https://medium.com/@prakash_ranjan/bridging-kotlin-multiplatform-with-c-and-rust-a-practical-guide-to-low-level-interop-88045a7d960a)):

- **Dual Native Artifacts**: Setting `crate-type = ["cdylib", "staticlib"]` in `Cargo.toml` lets Gobley link dynamic `.so`/`.dylib` libraries on Android ART/JVM Desktop (via JNI/JNA) and static `.a` libraries on iOS (via Kotlin/Native `cinterop`).
- **Unified `commonMain` API**: Compose Multiplatform UI code imports `uniffi.<crate>.*` directly in `commonMain` without writing manual `expect`/`actual` platform wrappers or `.def` files.
- **Version Lag Trade-Off**: Third-party Gobley releases trail upstream `mozilla/uniffi-rs` by a minor version cycle (e.g., pinning `0.29.x` while upstream is on `0.33.x`), so adopting bleeding-edge `uniffi-bindgen-kotlin-jni` or `uniffi_parse_rs` immediately requires either tracking upstream UniFFI directly on Android or waiting for Gobley's next sync.

## Failure Modes & Operational Gotchas

1. **Module Name Breaking Change**: In late-2026 UniFFI, when a Rust package name (`my-crate`) and library name (`my_crate_ffi`) differ, bindings default to the **library name** instead of the package name—breaking Kotlin imports unless `bindings.kotlin.package_name` is explicitly pinned ([UniFFI CHANGELOG](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)).
2. **Heap `ByteArray` Passed to Zero-Copy `&[u8]`**: Passing a non-direct `ByteBuffer.wrap(byteArray)` instead of `ByteBuffer.allocateDirect(...)` fails at runtime; wrap direct-buffer pooling in a small Kotlin helper to avoid GC churn.
3. **Rust-Spawned Thread JNI Callbacks**: Invoking Kotlin callback interfaces from background Tokio worker threads requires attaching the thread to the JVM (`AttachCurrentThread`); verify you are on a post-Dec-2026 `uniffi-bindgen-kotlin-jni` commit if using the experimental JNI backend.
4. **ABI / Checksum Mismatch**: UniFFI embeds interface checksums verified at library load; shipping a stale `.so` alongside newly generated `.kt` files throws a load-time checksum mismatch exception rather than silently corrupting memory.

## Cross-Platform, Wasm & Android Implications

- **Android + Wasm Core Sharing**: Keep domain logic (`id-core`, `id-store`, `roc-arcade-host`) in a pure Rust crate with thin feature-gated adapters: `uniffi` for Android/iOS/JVM (`cdylib`/`staticlib`) and `wasm-bindgen` for browser `Launchpad` (`wasm32-unknown-unknown`).
- **Android 16 KB Page Alignment**: When building Android ARM64 `.so` binaries via `cargo-ndk` or Gobley for Google Play's 16 KB page-size mandate, pass `-C link-arg=-Wl,-z,max-page-size=16384` in `.cargo/config.toml` alongside UniFFI.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| :------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | `mozilla/uniffi-rs` `0.33.x` includes experimental `uniffi-bindgen-kotlin-jni` (`#2911`) with `bindings.kotlin.loader_function` and Rust-thread callback resolution fixes, `uniffi_parse_rs` (`#2841`/`#2932`), JNA per-thread call-status buffers (`#3011`), zero-copy `&[u8]` (`#2878`) and `&mut [u8]` (`#2940`) via direct `java.nio.ByteBuffer` (sync only), remote trait interfaces (`#[uniffi::export(remote)]`), and `Pin<Box<dyn Future>>` async detection; Gobley (`dev.gobley.cargo` + `dev.gobley.uniffi`) wires `.so` (Android/JVM) and `.a` (iOS) into KMP `commonMain`. |
| **Vendor / Author Claims**       | Mozilla's UniFFI changelog states that `uniffi-bindgen-kotlin-jni` benchmarks show large performance improvements over JNA and expects it to be more stable long-term, while explicitly warning it is fresh/experimental ("use at your own risk"); Mozilla states `#3011` removes most JNA call overhead for primitives/objects.                                                                                                                                                                                                                                                       |
| **Speculation / Open Questions** | Exact microsecond per-call latency delta and APK size reduction on Android ARM64 for `id-android` comparing `uniffi-bindgen-kotlin-jni` vs. JNA+`#3011` (requires a local Android benchmark run); timeline for Gobley catching up to upstream UniFFI `0.33.x` direct JNI.                                                                                                                                                                                                                                                                                                              |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`id-android`)**: Direct beneficiary—using zero-copy `&[u8]`/`&mut [u8]` direct `ByteBuffer` calls eliminates buffer copies when streaming `id-store` / `iroh-blobs` chunks between Rust and Android Kotlin, while `#3011` (stable JNA now) and `uniffi-bindgen-kotlin-jni` (once graduated) cut FFI call latency and APK bloat.
- **`Launchpad` & `Super`**: Gobley KMP lets a shared Compose Multiplatform UI for Android, Desktop JVM, and iOS call one Rust `id`/sync core directly from `commonMain`.
- **`Roc`**: A Rust host wrapper around compiled Roc `#28437` arcade cartridges can expose a single `step_frame(inputs, direct_framebuffer_mut)` UniFFI entrypoint to Android Kotlin with zero-copy pixel buffer updates.
- **`Fleet`**: CI can run `uniffi-bindgen src:<crate>` via `uniffi_parse_rs` as a fast lint step to catch Kotlin/Swift binding drift without waiting for full Android NDK cross-compilation.

## Related Catalog Entries

- [Rust & Zig `cdylib` FFI, `C-unwind` & UniFFI ABI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)

## Primary Citations

- [mozilla/uniffi-rs Repository](https://github.com/mozilla/uniffi-rs)
- [mozilla/uniffi-rs `CHANGELOG.md`](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)
- [mozilla/uniffi-rs Issue #2932 — `uniffi_parse_rs` Scaffolding](https://github.com/mozilla/uniffi-rs/issues/2932)
- [Gobley Documentation — Getting Started (Android & iOS)](https://gobley.dev/docs/tutorial/)
- [Prakash Ranjan — Bridging Kotlin Multiplatform with C++ and Rust (Dec 21, 2026)](https://medium.com/@prakash_ranjan/bridging-kotlin-multiplatform-with-c-and-rust-a-practical-guide-to-low-level-interop-88045a7d960a)
