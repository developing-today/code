# Swift `6.3` to `6.4.4` (Mar–Dec 2026): Official Android SDK (NDK `r30`, Swift Build & `swift-java`), `@c`/`@implementation` C ABI, Wasm SDK, Non-Copyable Ownership & SBOM vs. Rust UniFFI and KMP for `id`

- **Category**: Languages, Apps & Runtimes — Cross-Platform Mobile Toolchains, C/C++/JNI ABI Boundaries, Non-Copyable Ownership, WebAssembly & Embedded Systems
- **Status**: Living Research Reference (Verified December 2026)
- **Program Alignment**: `id` (Android/iOS/Desktop/Wasm), `Launchpad`, `Fleet`, `ROC Arcade`, Research Library (`#20785`)
- **Primary Upstream**: [Swift `6.4` Released (Sep 15, 2026)](https://www.swift.org/blog/swift-6.4-released/), [Getting Started with the Swift SDK for Android (`6.4.4`)](https://www.swift.org/documentation/articles/swift-sdk-for-android-getting-started.html), [Exploring the Swift SDK for Android](https://www.swift.org/blog/exploring-the-swift-sdk-for-android/), [Embedded Swift Improvements (`6.3`)](https://www.swift.org/blog/embedded-swift-improvements-coming-in-swift-6.3/) (Apache-2.0 with Runtime Library Exception)
- **Last Verified**: 2026-12-27

## 1. Executive Summary & Relevance to `developing-today/code`

Across 2026—from **Swift `6.3`** (March 24, 2026) through **Swift `6.4`** (September 15, 2026) and current stable **`6.4.4`** (late 2026)—Swift crossed three structural thresholds that move it from an Apple-centric app language into a credible cross-platform systems and shared-logic contender alongside Rust, Zig, and Kotlin Multiplatform (KMP):

1. **Official Swift SDK for Android (`6.3` -> `6.4` on LTS NDK `r30`)**: Swift now publishes official `.artifactbundle.tar.gz` Android cross-compilation SDKs managed via `swiftly` + `swift sdk install`, integrated natively into **Swift Build** in SwiftPM (eliminating the `6.3`-era `setup-android-sdk.sh` post-install script), and paired with `swift-java` (`jextract` JNI mode + `wrap-java`) for Kotlin/Java interop.
2. **Compiler-verified C ABI & zero-conversion `C++20 std::span` bridging**: Formalizing `@c` (`SE-0495`) alongside `@implementation` (`SE-0436`) lets Swift implement an existing C header with compile-time signature verification and safe `Span` wrappers, while `6.4` bridges `C++20 std::span` directly to Swift `Span`.
3. **Rust-adjacent non-copyable ownership without ARC/CoW overhead (`6.4`)**: `UniqueBox` (`SE-0517`), `UniqueArray` (`SE-0527`), `Iterable` (`SE-0516`), `Ref`/`MutableRef` (`SE-0519`), `borrow`/`mutate` accessors (`SE-0507`), `withTemporaryAllocation` (`SE-0524`), and safe `RawSpan` load/store (`SE-0525`) let hot paths avoid reference counting and copy-on-write allocations while staying memory-safe.
4. **First-party Wasm SDK & Embedded Swift**: Swift.org now distributes the official Wasm SDK directly, reports up to **40x faster safe Wasm bridging** via `JavaScriptKit` (vendor-reported benchmark in the `6.4` announcement), improves WASI `FileManager` support, and adds generalized `any Protocol` existentials / `any Error` throwing to Embedded Swift.
5. **Bottom line for `id` and `Fleet`**: Because `developing-today/code` is anchored on a **Rust + Roc/Zig** core (`iroh`, `automerge`/`willow`, `uniffi`/`diplomat`, Nix/Cloudflare), **Rust remains the superior shared core** for `id` (smaller runtime footprint, no bundled Swift/Foundation/Dispatch `.so` overhead on Android, mature Nix/Cargo cross-compilation, and direct `iroh`/`wasmtime` ecosystem alignment). Swift `6.4` is most relevant to us as (a) the **native Apple client boundary** calling into our Rust core via UniFFI/Diplomat or `@c @implementation`, and (b) a benchmark for **header-verified C ABI generation** and **SBOM (`SE-0509`)** ergonomics.

## 2. 2026 Release Arc: Swift `6.3` through `6.4.4`

Primary sources: [Swift `6.4` Released](https://www.swift.org/blog/swift-6.4-released/), [Swift Evolution](https://www.swift.org/swift-evolution/), and [Getting Started with the Swift SDK for Android](https://www.swift.org/documentation/articles/swift-sdk-for-android-getting-started.html).

| Milestone                 | Date (2026)  | Key Language, ABI, Platform & Tooling Additions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| :------------------------ | :----------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Swift `6.3`**           | Mar 24, 2026 | First official **Swift SDK for Android** (targeting NDK `r27d+` with `setup-android-sdk.sh`), `@c` functions & enums (`SE-0495`), `@section`/`@used` (`SE-0492`), module selectors (`::`, `SE-0491`), Embedded Swift all-Swift float formatting & `-Wwarning EmbeddedRestrictions`, initial module tracking in debug info.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Swift `6.4`**           | Sep 15, 2026 | **26 Swift Evolution proposals**: **Swift Build** default in SwiftPM across Linux/macOS/Windows + native Android SwiftPM support (no post-install script), **Swift SDK for Android on LTS NDK `r30`** with Android availability attributes, **SPDX/CycloneDX SBOM generation (`SE-0509`)**, `Subprocess 1.0`, `C++20 std::span <-> Span`, `swift-java` async/throwing callbacks & Java `record`s, **Wasm SDK on swift.org** + JavaScriptKit safe bridging (up to 40x faster, vendor claim), Embedded Swift generalized `any Protocol`/`any Error`, non-copyable ownership suite (`UniqueBox`, `UniqueArray`, `Iterable`, `Ref`/`MutableRef`, `Optional<~Copyable>`, `withTemporaryAllocation`, safe `RawSpan`), `async defer` (`SE-0493`), `withTaskCancellationShield` (`SE-0504`), `@diagnose` (`SE-0522`), LLDB precise module dependency tracking (shrinking Linux/Windows debug builds & Darwin dSYMs), Open VSX VS Code extension + `swiftly`. |
| **Swift `6.4.2`–`6.4.4`** | Oct–Dec 2026 | Point releases stabilizing `6.4` across Linux, macOS, Windows, Wasm, and Android SDK (`swift-6.4.4-RELEASE_android.artifactbundle.tar.gz` paired with NDK `r30`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

## 3. Official Swift SDK for Android & `swift-java` JNI Architecture

Primary sources: [Getting Started with the Swift SDK for Android](https://www.swift.org/documentation/articles/swift-sdk-for-android-getting-started.html), [Exploring the Swift SDK for Android](https://www.swift.org/blog/exploring-the-swift-sdk-for-android/), and [Cognativ Swift SDK for Android Guide (Oct 30, 2026)](https://www.cognativ.com/blog/swift-sdk-for-android/).

### 3.1 Toolchain & Cross-Compilation Mechanics

1. **Strict version lockstep via `swiftly`**: Cross-compiling requires an **open-source `swift.org` toolchain** (not the Xcode-bundled toolchain on macOS) whose version matches the Android SDK artifact bundle exactly (e.g., `swift-6.4.4-RELEASE` + `swift-6.4.4-RELEASE_android.artifactbundle.tar.gz` verified by SHA-256 checksum).
2. **NDK `r30` LTS foundation**: Swift `6.4` builds against **Android NDK `r30` LTS** (`ANDROID_NDK_HOME`), inheriting NDK `r28+`'s default **16 KB ELF page-size alignment** (though teams must still audit every `.so` in the APK for Google Play's 16 KB enforcement).
3. **Target triples & stdlib linking**: Target triples encode architecture and minimum Android API level (e.g., `aarch64-unknown-linux-android28`, `x86_64-unknown-linux-android28`). For standalone CLI binaries, `--static-swift-stdlib` statically embeds the Swift stdlib; for Android apps, Swift modules are compiled as per-ABI shared libraries (`.so`) packaged alongside the bundled Swift runtime (`Foundation`, `Dispatch`, stdlib) inside the APK.
4. **Logic-only scope (no SwiftUI/UIKit on Android)**: The Swift Android Workgroup explicitly targets **shared business logic, algorithms, and data models** paired with **native Kotlin / Jetpack Compose UI**. GUI frameworks on Android remain third-party community efforts (unvalidated by the workgroup).

### 3.2 `swift-java` (`jextract` JNI Mode & `wrap-java`)

Because Android platform APIs live in the Android Runtime (ART), Swift integrates via **`swift-java`** and **`swift-java-jni-core`**:

- **`jextract` (JNI mode)** generates Java/Kotlin bindings to call into compiled Swift libraries, while **`wrap-java`** generates Swift wrappers to call Java/Kotlin APIs.
- **Swift `6.4` interop expansion**: Added support for calling `async` and `throws` Swift functions across protocol and callback wrappers, automatic `java.lang.Runnable` mapping for Swift closures, variadic parameter import, and Java `record` types.
- **Pre-1.0 interop caveat**: While the Swift SDK for Android is officially released, `swift-java` itself remains pre-1.0 and debugging/IDE integration (`sourcekit-lsp` + LLDB inside Android Studio/VS Code and emulator test runners) is still active workgroup work.

## 4. C/C++ ABI Hardening, Non-Copyable Ownership & Supply-Chain Tooling

### 4.1 Compiler-Verified C ABI (`@c` + `@implementation`) & `C++20 std::span`

- **`@c` (`SE-0495`)**: Formalizes the underscored `@_cdecl` attribute for C-callable functions and C-compatible enums, fixing historical calling-convention and name-mangling edge cases.
- **`@c @implementation` (`SE-0436` + `SE-0495`)**: Given an existing `.h` header, Swift verifies at compile time that the Swift implementation matches the C header's exact signature—eliminating silent C ABI drift when incrementally replacing C/C++ libraries with memory-safe Swift. Without `@implementation`, the compiler emits the C declaration into the generated header, and can generate safe Swift wrappers using `Span` instead of raw `(pointer, count)` pairs.
- **`C++20 std::span <-> Swift Span` (`6.4`)**: Direct zero-copy bridging across the C++ boundary without manual wrapper boilerplate.

### 4.2 Non-Copyable Ownership & Zero-CoW Collections (`6.4`)

Swift `6.4` closes much of the systems-programming ergonomics gap with Rust for allocation-sensitive hot paths:

- **`UniqueBox` (`SE-0517`)**: Single-owner heap smart pointer supporting `~Copyable` values with **zero ARC reference-counting traffic**.
- **`UniqueArray` (`SE-0527`)**: Dynamically growable buffer for non-copyable elements without `Array`'s copy-on-write (CoW) checks or hidden allocations.
- **`Iterable` (`SE-0516`), `borrow`/`mutate` (`SE-0507`), `Ref`/`MutableRef` (`SE-0519`), `Optional<~Copyable>` (`SE-0532`)**: Borrow-in-place iteration and storable exclusive references without consuming values.
- **Safe low-level memory (`SE-0524`, `SE-0525`)**: `withTemporaryAllocation` for scoped scratch buffers and safe `RawSpan` byte load/store APIs replacing `unsafe`-flagged raw pointer loads.

### 4.3 Swift Build, SBOM (`SE-0509`) & Field Caveats

- **Swift Build default & SBOMs**: SwiftPM `6.4` defaults to **Swift Build** across Linux, macOS, and Windows and adds built-in **SPDX / CycloneDX SBOM generation (`SE-0509`)**.
- **Field caveat (single-project unverified observation)**: In a real-world Linux `aarch64` C-interop project ([`deepstream-swift-detector`](https://github.com/mihai-chiorean/deepstream-swift-detector)), upgrading from `6.2.3` to `6.4.2` with `--static-swift-stdlib -Xswiftc -use-ld=lld` and C header shims compiled and linked under the new default Swift Build backend but crashed at startup, whereas passing `--build-system native` worked. Teams adopting `6.4` with custom static-stdlib/LLD/C-shim flags on Linux should keep `--build-system native` as a fallback verification axis in CI.
- **Structured cleanup**: Combining `async defer` (`SE-0493`) with `withTaskCancellationShield` (`SE-0504`) guarantees async teardown (e.g., flushing metrics or closing file handles) runs to completion even when the enclosing task is cancelled.

## 5. WebAssembly & Embedded Swift (`6.3`–`6.4`)

- **WebAssembly SDK (`swift.org`)**: Installing the Wasm SDK requires no third-party fork; `6.4` improves WASI `FileManager` support and reports **up to 40x faster safe bridging** in `JavaScriptKit` compared to earlier dynamic bridging (vendor claim in the `6.4` release notes; independent microbenchmarks should be verified before relying on the 40x headline for hot DOM loops).
- **Embedded Swift**: Targets microcontrollers and minimal-footprint binaries by omitting reflection/metadata. `6.3`–`6.4` add `@section`/`@used` (`SE-0492`), all-Swift float formatting, `-Wwarning EmbeddedRestrictions` (allowing host-tested packages to stay Embedded-clean), and generalized `any Protocol` existentials + `any Error` throwing/catching.

## 6. Comparative Matrix: Swift `6.4` Android/Wasm vs. Rust + UniFFI/Diplomat vs. Compose Multiplatform (KMP)

| Dimension                               | Swift `6.4.4` + Android SDK + `swift-java`                                                              | Rust `1.101` + UniFFI `0.32` / Diplomat `0.17`                                                                  | Kotlin `2.5` + Compose Multiplatform `1.13`                                                  |
| :-------------------------------------- | :------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------- |
| **Shared Logic Footprint on Android**   | Bundles native Swift stdlib + `Foundation` + `Dispatch` `.so` libraries; NDK `r30` (16 KB aligned).     | **Smallest**: Single stripped `.so` (no GC, no external runtime beyond libc/NDK).                               | Runs directly on ART (zero JNI overhead on Android); Kotlin/Native on iOS.                   |
| **UI Strategy**                         | Logic only; native Kotlin/Compose on Android, SwiftUI on Apple.                                         | Logic/core only; native Compose on Android, SwiftUI on Apple, or Rust GPU UI (Dioxus/Slint/GPUI).               | **Shared UI + logic** across Android, iOS, Desktop, and Wasm.                                |
| **C / C++ ABI Ergonomics**              | **Excellent**: `@c @implementation` header-checked C ABI + direct `C++20 std::span`.                    | Strong via `bindgen`/`cbindgen`/`cxx`/`diplomat`/`abi-cafe` (requires external tools for header verification).  | `cinterop` on Kotlin/Native; JNI/Panama on JVM.                                              |
| **Wasm Maturity**                       | Official Wasm SDK + faster `JavaScriptKit`; still larger runtime than Rust `no_std`/Wasm.               | **Best-in-class**: Tiny `wasm32-unknown-unknown` & `wasm32-wasip2`/`p3` Component Model binaries.               | Stable Kotlin/WasmGC for Compose web apps.                                                   |
| **Nix / Linux CI Reproducibility**      | Requires exact-matched `swiftly` + `.artifactbundle` + NDK `r30` tarballs; Nix packaging is heavier.    | **Best-in-class**: `crane` + `cargo-ndk` + Cloudflare R2 Nix cache already standard in `developing-today/code`. | Gradle `9.9` + AGP `9.4` (JVM-heavy CI).                                                     |
| **Best Fit in `developing-today/code`** | Native Apple UI/platform shell consuming Rust core; reference pattern for header-checked C ABI & SBOMs. | **Primary shared core** for `id`, `Fleet`, `Super`, `Launchpad`, and `ROC Arcade`.                              | Android-first UI/Compose layer (or shared mobile UI if single UI codebase is later desired). |

## 7. Actionable Takeaways for `developing-today/code`

1. **Keep Rust + UniFFI/Diplomat as the shared core for `id`**: Swift `6.4`'s Android SDK is a major win for iOS-first teams, but for our Rust/Roc/Zig/Nix stack, adopting Swift for shared cross-platform logic would duplicate runtime overhead on Android (`Foundation`/`Dispatch` `.so` bundle) and break our single-toolchain Nix + Cloudflare R2 CI flow.
2. **Use `@c @implementation` (`SE-0436` + `SE-0495`) when wrapping C/Rust headers on Apple targets**: Any Swift shim on macOS/iOS that implements or exposes a C ABI to our Rust or Roc libraries should use `@c @implementation` (on Swift `6.3+`) so the Swift compiler rejects header/ABI mismatches at build time instead of failing silently at runtime.
3. **Adopt SPDX/CycloneDX SBOM parity**: SwiftPM `6.4`'s built-in `SE-0509` SBOM generation reinforces pairing `cargo-auditable` + `cargo-deny` with CycloneDX/SPDX SBOM artifacts in `developing-today/code` release pipelines.
4. **Watch `swift-java` & `jextract` patterns for `id` Android**: `swift-java`'s JNI async/callback wrapper design (and its "design the JNI boundary like a network API" guidance) directly echoes best practices for minimizing JNI chatter in `uniffi-032` and `jni-rs-0225`.

## 8. Related Research Catalog Entries

- [Compose Multiplatform `1.10`–`1.13` & Kotlin `2.2.20`–`2.5.0`: Stable Wasm, Nav3, Hot Reload & Android](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Android NDK `r29` to `r31-beta1`: API 37, Clang `r574158c`, `ndk-stack` & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [UniFFI `0.32` (`jni-parse-rs`) & Diplomat `0.17` Rust FFI (2026 Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- [Rust C++ FFI (2025–2026): Google Crubit, `dtolnay/cxx` & `autocxx 0.31` vs. Diplomat, UniFFI & Bindgen](./rust-cpp-ffi-2025-2026-google-crubit-dtolnay-cxx-and-autocxx-031-archival-continuation-vs-diplomat-uniffi-and-bindgen-for-id-fleet-and-roc-2026.md)
- [`abi-cafe` & `libabigail` (`abidiff`): Cross-Compiler C ABI Verification for Rust, Zig & Roc DLL Boundaries](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Wasmtime `52` & Dec 2026 Security Wave: Pulley, `.cwasm`, Fuel & WASI `0.3`](./wasmtime-52-and-dec-2026-security-wave-pulley-cwasm-fuel-and-wasi-03-2026.md)
- [Zig `0.17.0` & `0.17.1`: Breaking Migration, ABI Soundness, Build Server Protocol & `io_uring` Audit](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)

## 9. Primary Sources

1. [Swift `6.4` Released — Joe Heck & Holly Borla, Swift.org (Sep 15, 2026)](https://www.swift.org/blog/swift-6.4-released/)
2. [Getting Started with the Swift SDK for Android (`6.4.4`, NDK `r30`) — Swift.org](https://www.swift.org/documentation/articles/swift-sdk-for-android-getting-started.html)
3. [Exploring the Swift SDK for Android — Swift.org (Dec 18, 2025)](https://www.swift.org/blog/exploring-the-swift-sdk-for-android/)
4. [Embedded Swift Improvements Coming in Swift `6.3` — Doug Gregor & Rauhul Varma, Swift.org (Nov 17, 2025)](https://www.swift.org/blog/embedded-swift-improvements-coming-in-swift-6.3/)
5. [Swift Evolution Proposal Index (`SE-0495`, `SE-0509`, `SE-0516`–`SE-0532`) — Swift.org](https://www.swift.org/swift-evolution/)
6. [Swift Forums — Getting Started with Swift on Android (Nov 11, 2026)](https://forums.swift.org/t/getting-started-with-swift-on-android/90647)
7. [Cognativ — Guide to the Swift SDK for Android Development (Oct 30, 2026)](https://www.cognativ.com/blog/swift-sdk-for-android/)
8. [`mihai-chiorean/deepstream-swift-detector` — Swift `6.4.2` Swift Build vs. `--build-system native` Field Note](https://github.com/mihai-chiorean/deepstream-swift-detector)
