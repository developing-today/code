# `jni-rs` (`0.22.0`–`0.22.5`, Feb–Dec 2026): Closure-Pinned `AttachGuard`, Pending-Exception UB Prevention, `bind_java_type!` Conditional Android Bindings, and Direct JNI vs. UniFFI `0.32` & Diplomat `0.17` for `id` Android

- **Catalog lane**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Living research note (baseline anchored December 26, 2026)
- **Tracking**: `Refs #20785`
- **Primary targets**:
  - [`jni-rs/jni-rs`](https://github.com/jni-rs/jni-rs) (`0.22.0`–`0.22.5`, February–December 2026) ([Releases](https://github.com/jni-rs/jni-rs/releases); [CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md); [Issues](https://github.com/jni-rs/jni-rs/issues))

## Executive Summary

After nearly three years on `0.21.1` (March 2023), **`jni-rs`** (`jni` crate)—Rust's canonical low-level binding to the Java Native Interface (JNI) on JVM and Android ART—shipped a major safety and ergonomics overhaul across **`0.22.0`–`0.22.5` (February–December 2026)** ([jni-rs Releases](https://github.com/jni-rs/jni-rs/releases); [CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md)).

For `developing-today/code` (`id` Android and ROC Arcade Android hosts), `jni 0.22.5` (released December 2026) directly closes several long-standing JNI soundness traps while adding first-class Android API-level ergonomics:

1. **Stack-pinned closure thread attachment (`AttachGuard`)**: Raw `AttachGuard` is now explicitly `unsafe` because JNI requires the guard to remain pinned to the stack (which Rust's type system alone cannot enforce). Safe attachment APIs (`JavaVM::attach_current_thread` for permanent attachment and `JavaVM::attach_current_thread_for_scope` for scoped detachment) now take a `FnOnce(&mut Env)` borrowing from a hidden stack-pinned guard, and Windows auto-detachment moved to Fiber Local Storage (FLS) to eliminate OS loader-lock deadlocks (`#701`) ([CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md)).
2. **Pending-exception undefined behavior eliminated (`0.22.1`–`0.22.2`)**: After yanking `0.22.0` and `0.22.1`, `jni-rs` made exception-unsafe JNI calls (`Env::get_java_vm`, `Env::version`) fallible again (`#731`), made `Env::throw*` return `Err(Error::JavaException)` (`#737`), and made `attach_current_thread*` finish via `AttachGuard::detach_with_catch` to catch and clear pending Java exceptions into `Error::CaughtJavaException` (`#732`, `#736`) ([Releases](https://github.com/jni-rs/jni-rs/releases)).
3. **Compile-time JNI macros & Android API-level gating (`0.22.0`–`0.22.5`)**: Pre-parsed `MethodSignature` / `FieldSignature` types via `jni_sig!` (`#714`, `const` accessors in `0.22.5` `#825`) eliminate runtime signature parsing overhead. In **`0.22.5` (December 2026)**, `bind_java_type!` gained `#[jni(requires = ...)]` for runtime version-checked optional classes/methods/fields (`#805`), `JMap` works below Android API 24 (`#824`), and an Android string conversion bug that corrupted `U+0000` (NUL) into two `U+FFFD` characters alongside supplementary Unicode code points was fixed (`#850`) ([Releases](https://github.com/jni-rs/jni-rs/releases)).

## 2026 Release Timeline (`0.22.0`–`0.22.5`)

| Version | Date | Status & Key Changes | Source |
| --- | --- | --- | --- |
| **`0.22.0`** | Feb 17, 2026 | **YANKED** — Major redesign: explicit JNI `>= 1.4` floor (`#478`), closure-scoped `AttachGuard`, `jni_sig!` / `bind_java_type!` / `native_method!`, `JValueGen` (`JValue` borrow vs. non-`Copy` `JValueOwned`), `Env::get_string` local-ref leak fix (`#528`, `#557`), Windows FLS detach deadlock fix (`#701`), `libjvm` unload prevention (`#554`) | [CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md) |
| **`0.22.1`** | Feb 20, 2026 | **YANKED** — Fixed pending-exception UB (`#731`, `#732`, `#736`, `#737`), made `Env::get_java_vm` / `Env::version` fallible, added `AttachGuard::detach_with_catch` | [Releases](https://github.com/jni-rs/jni-rs/releases) |
| **`0.22.2`** | Mar 1, 2026 | First non-yanked `0.22.x` baseline; pinned `jni-macros =0.22.x`, added 18 typed Java exception wrappers (`JOutOfMemoryError`, `JClassNotFoundException`, `JSecurityException`, etc.), and fixed `jni-macros` soundness issues | [Releases](https://github.com/jni-rs/jni-rs/releases) |
| **`0.22.3`** | Mar 5, 2026 | Bumped `simd_cesu8 >= 1.1.1` to remove auto-enabled `nightly` feature breaking `docs.rs` | [Releases](https://github.com/jni-rs/jni-rs/releases) |
| **`0.22.4`** | Mar 16, 2026 | Added `JValueOwned::check_null()` / `is_null()`, readable accessors (`.into_bool()`, `.into_object()` replacing `.z()`, `.l()`, `#798`), and `jni_mangle` docs (`#799`) | [CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md); [Releases](https://github.com/jni-rs/jni-rs/releases) |
| **`0.22.5`** | Dec 2026 | Added `#[jni(requires = ...)]` on `bind_java_type!` (`#805`), `JNIVersion::V24` (`#819`), `const` `MethodSignature`/`FieldSignature`/`JNIStr::to_bytes` (`#825`), Android `< API 24` `JMap` fix (`#824`), and Android supplementary-char + `U+0000` string corruption fix (`#850`) | [Releases](https://github.com/jni-rs/jni-rs/releases); [jni-rs Repo](https://github.com/jni-rs/jni-rs) |

## Core Safety & Performance Mechanics

### 1. Local Reference Lifetimes & `with_local_frame`
JNI local reference tables on Android ART have strict per-frame capacity limits; leaking local references inside tight Rust loops aborts the JVM/ART process. `jni-rs` `0.22` enforces `&mut Env` exclusivity on mutating JNI calls, makes `AutoLocal<T>` generic over object types (`JString`, etc.), fixes `Env::get_string` local-reference leaks (`#528`, `#557`), and binds the closure in `with_local_frame` to a distinct `&mut Env` lifetime so local references cannot escape the popped frame and cause use-after-free ([CHANGELOG.md](https://github.com/jni-rs/jni-rs/blob/master/CHANGELOG.md)).

### 2. Zero-Copy Buffer & Array Access vs. Serialization
When moving large audio, video, graphics, or cryptographic byte buffers between Kotlin/Java and Rust:
- **JNI `>= 1.4` Direct `ByteBuffer` (`#478`)**: `jni 0.22` raises its minimum JNI floor to `1.4`, removing runtime version checks on direct byte buffers for zero-copy shared memory across the boundary.
- **`GetPrimitiveArrayCritical`**: Reduces copying on large primitive arrays, but pins/pauses the GC and forbids arbitrary JNI calls while held; use only for short, bounded memcpy/SIMD passes.

### 3. Production Failure Modes & Open 2026 Caveats

| Failure Mode / Caveat | Detail & Impact | Mitigation |
| --- | --- | --- |
| **Multi-version `jni` crate split (`0.21` vs. `0.22`)** | Different major versions of `jni-rs` define distinct `Env` / `JObject` types and **do not share `JavaVM::singleton()` state** ([ShuyoNote MOBILE.md](https://github.com/ShuyoNote/ShuyoNote/blob/main/docs/MOBILE.md)) | Audit `Cargo.lock` (`cargo tree -i jni`) so Android workspace crates and dependencies unify on `jni 0.22.5` rather than mixing `0.21` and `0.22` |
| **Rust `1.99` macro deprecation warning (`#846`)** | `native_method!` expansion emits a deprecation warning on Rust `1.99` (`AtomicBool::fetch_update` → `try_update`) ([Issues](https://github.com/jni-rs/jni-rs/issues)) | Track upstream `0.22.6` fix if workspace enforces `#![deny(warnings)]` on Rust `1.99+` |
| **Drop-time logging & async `Global<T>` (`#835`, `#782`)** | Logging inside `TLSAttachGuard::drop()` can panic on thread teardown (`#835`), and `Global<T>` can fail `Send` bounds in certain `async` contexts (`#782`) ([Issues](https://github.com/jni-rs/jni-rs/issues)) | Keep JNI attachment scopes synchronous and explicit; pass plain Rust structs or direct `ByteBuffer` slices across `tokio` task boundaries |
| **Dynamic registration & Miri gaps (`#833`, `#771`)** | Edge-case UB in dynamic native method registration (`#833`); Miri test harness is still an open roadmap item (`#771`) ([Issues](https://github.com/jni-rs/jni-rs/issues)) | Prefer static `native_method!` exports and test pure Rust logic under Miri separately from the thin JNI shim |

## Choosing Between `jni 0.22.5`, UniFFI `0.32`, and Diplomat `0.17` for `id` Android

| Layer | Best Tool | Why |
| --- | --- | --- |
| **Application domain APIs, async Kotlin coroutines, structured errors** | **UniFFI (`0.32`)** | Generates idiomatic Kotlin/Swift bindings + coroutine bridges without hand-writing JNI glue |
| **Zero-allocation C-ABI value/lifetime libraries shared across Kotlin, C++, and Wasm** | **Diplomat (`0.17`)** | Zero-IDL, borrow-checked FFI lifetimes across multiple non-JVM targets |
| **Direct Android platform APIs & zero-copy hot paths** | **`jni` (`0.22.5`)** | Direct access to Android `Context`, `KeyStore` / Biometric / WebAuthn platform classes (gated cleanly by API level via `#[jni(requires = ...)]`), direct `ByteBuffer` / `Surface` / audio buffers, and `JNI_OnLoad` hooks without intermediate serialization |

## Concrete Relevance to `developing-today/code` (`id` Android & ROC Arcade)

1. **Standardize on `jni = "0.22.5"` for thin Android platform shims**: Never pin `0.22.0` or `0.22.1` (both yanked for pending-exception UB). Use `0.22.5` specifically for the `#[jni(requires = ...)]` conditional Android API bindings (`#805`) and the Android supplementary-char + `U+0000` string fix (`#850`).
2. **Enforce single-version `jni` hygiene in `Cargo.lock`**: Add a `cargo deny` / CI check ensuring no transitive Android crate silently pulls `jni 0.21` alongside `0.22.5`, which breaks `JavaVM::singleton()` sharing.
3. **Hybrid FFI architecture for `id` Android**: Keep high-level `id` state/sync/capability APIs on **UniFFI `0.32`**, and isolate direct **`jni 0.22.5`** shims strictly to Android-only platform bridges (direct `ByteBuffer` media/crypto transfer, `Surface`/graphics handles, and version-gated Android SDK calls).

## Related Catalog Notes

- [UniFFI 0.32 (`jni-parse-rs`) & Diplomat 0.17 Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [Diplomat 0.12–0.15 (2025–2026): Zero-IDL Rust C-ABI FFI Lifetimes, Kotlin, C++, Wasm & ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [Android 17 ART, 16KB Page Size & Rust JNI ABI](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
- [Android NDK r29–r31 Beta 1 (API 37): Clang r574158c, `ndk-stack` & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [`rndk` 0.2.5 & `cargo-rapk` vs. `cargo-ndk` 4.1.2 + Gradle (2025–2026): Pure-Rust Android APK Packaging Trade-Offs](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)
- [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing Provenance & Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
