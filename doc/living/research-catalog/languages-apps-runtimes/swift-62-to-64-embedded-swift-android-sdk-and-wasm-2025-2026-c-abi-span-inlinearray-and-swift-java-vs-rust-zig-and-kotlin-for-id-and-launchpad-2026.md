# Swift 6.2–6.4 (2025–2026): Embedded Swift, Official Android SDK (`swift-java`), WebAssembly (`BridgeJS`/`WasmKit`), and Zero-Copy C-ABI (`@c`, `Span`, `InlineArray`) vs. Rust, Zig, and Kotlin

- **Status**: Living Research Reference (December 2026)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`Refs #20785`)
- **Scope**: **Swift `6.2`–`6.4`** (`Sep 2025`–`Sep 2026`), **Embedded Swift** (`@c`, `@section`/`@used`, `@export(interface)`, `Span`, `InlineArray`, `Ref`/`MutableRef`), the **official Swift SDK for Android** (`LTS NDK 30`, `swift-java` `jextract` JNI), and **Swift for WebAssembly** (`wasm32-unknown-wasip1`, `wasip1-threads`, `JavaScriptKit` `0.64` / `BridgeJS`, `WasmKit` `0.5`, `ElementaryUI` `0.9`) evaluated against **Rust**, **Zig**, and **Kotlin Multiplatform** for `developing-today/code` (`id`, `launchpad`, `roc`).

## 1. Executive Summary

Between September 2025 and November 2026, Swift crossed a genuine platform-portability threshold—moving from an Apple-first application language with community ports to a multi-platform systems, mobile, and WebAssembly toolchain with official SDKs and zero-copy C-ABI primitives:

1. **Zero-Copy Memory & C-ABI Primitives (`6.2` → `6.4`)**: Swift `6.2` (Sep 15, 2025) introduced **`InlineArray`** (fixed-size inline storage eliminating heap allocation and ARC overhead) and **`Span`** (safe contiguous memory views without unsafe pointers). Swift `6.3` (Mar 24, 2026) formalized C-ABI exports with **`@c`** / **`@c @implementation`** (SE-0436, replacing undocumented `@_cdecl` with compiler-checked generated C headers), **`@section` / `@used`** (SE-0492), and **`@export(interface)` / `@export(implementation)`**. Swift `6.4` (Sep 15, 2026) closed the ergonomics gap with **`borrow` and `mutate` accessors** (SE-0507), **`Ref` and `MutableRef`** storable borrow containers (SE-0519), non-copyable `Equatable`/`Comparable`/`Hashable`, and non-consuming `Optional` of non-copyable types (SE-0532).
2. **Official Swift SDK for Android (`6.3` GA → `6.4` LTS NDK 30)**: After launching as a nightly preview on October 24, 2025, the **Swift SDK for Android** graduated to an official release in **Swift `6.3`** (Mar 24, 2026) and upgraded in **Swift `6.4`** (Sep 15, 2026) to **LTS NDK `30`** with Android availability attributes in the Swift runtime and native **Swift Build** support inside SwiftPM (eliminating the post-install script). Android ART/Java interop relies on **`swift-java`** (`jextract` JNI mode and `wrap-java`), while production apps (e.g., Spark, flowkey, MediQuo, Naturitas) validate Swift's native NDK-class performance—though `swift-java` still trails Rust's `UniFFI` / `Diplomat` and Kotlin's native ART ergonomics in maturity.
3. **WebAssembly & Embedded Swift (`6.2` → Nov 2026)**: Official Wasm support landed in Swift `6.2` (`wasm32-unknown-wasip1`, Foundation on WASI, Embedded Swift concurrency via `JavaScriptEventLoop`). By November 2026, **`JavaScriptKit` `0.64.0`** delivered **30–50% faster** `JSObject` creation/passing/release via non-deduplicated handles plus **BridgeJS** bidirectional `@JS` / `.d.ts` interop, **`WasmKit` `0.5.0`** added Component Model (`WITOverlayGenerator`), SIMD/Atomics/Exception Handling/Wide Arithmetic, guard-page memory on iOS & Android, and even a sans-IO GDB stub running WASI guests on an **ESP32**, while SwiftPM `6.4` adopted **Swift Build** as default and added **SPDX / CycloneDX SBOM generation** (SE-0509).

For `developing-today/code`, **Rust remains the superior primary core for `id`, `fleet`, and `launchpad`** (zero bundled runtime on Android/Wasm, stronger `UniFFI`/`Diplomat` Android bindings, mature Nix/Crane caching, and deterministic `16 KB` ELF packaging). However, **Embedded Swift (`6.3`–`6.4`) + `@c`** is now viable for Apple-heavy shared libraries or iOS/macOS-native host shims that need clean C-ABI boundaries into Rust/Zig/Roc without Objective-C bridging overhead.

## 2. Swift 6.2 → 6.4 Release Evolution (2025–2026)

| Release | Date | Key Language, Runtime & Platform Milestones |
| --- | --- | --- |
| **Swift `6.2`** | Sep 15, 2025 | Approachable Concurrency (`-default-isolation MainActor`, `@concurrent`), `InlineArray`, `Span`, official WebAssembly (`wasm32-unknown-wasip1`) with Foundation, and Embedded Swift concurrency ([Swift 6.2 Released](https://www.swift.org/blog/swift-6.2-released/)). |
| **Swift SDK for Android (Preview)** | Oct 24, 2025 | Official Android Workgroup preview SDK (Windows installer + Linux/macOS downloads), `swift-java` (`jextract` JNI mode, `wrap-java`), and official GitHub Actions Android CI ([Announcing the Swift SDK for Android](https://www.swift.org/blog/nightly-swift-sdk-for-android/)). |
| **Swift `6.3`** | Mar 24, 2026 | First **official Swift SDK for Android**, formalized **`@c`** / **`@c @implementation`** C-ABI exports, `@section`/`@used` (SE-0492), `@export(interface)`/`@export(implementation)`, Embedded Swift float formatting + `-Wwarning EmbeddedRestrictions`, Swift MMIO `0.1.x` codegen, and `Module::Symbol` selectors ([Swift 6.3 Released](https://www.swift.org/blog/swift-6.3-released/)). |
| **Swift `6.4`** | Sep 15, 2026 | **LTS NDK `30`** Android SDK with native Swift Build in SwiftPM, **`borrow`/`mutate` accessors** (SE-0507), **`Ref`/`MutableRef`** (SE-0519), non-copyable `Equatable`/`Comparable`/`Hashable` & `Optional` (SE-0532), `async` in `defer` (SE-0493), `withTaskCancellationShield` (SE-0504), `@diagnose` (SE-0522), **SwiftPM SBOM (SPDX/CycloneDX)** (SE-0509), overhauled LLDB module debug info, and Open VSX VS Code extension with Swiftly ([Swift 6.4 Released](https://www.swift.org/blog/swift-6.4-released/)). |

## 3. Embedded Swift & C-ABI Boundaries (`@c`, `Span`, `InlineArray`)

### 3.1 Embedded Swift Compilation Model & Binary Footprint

Embedded Swift compiles a restricted subset of Swift (no runtime reflection/existential boxes where disallowed, generic specialization at compile time) into compact native or Wasm binaries suitable for microcontrollers, kernel/firmware targets, and lean Wasm modules ([Embedded Swift Improvements Coming in Swift 6.3](https://www.swift.org/blog/embedded-swift-improvements-coming-in-swift-6.3/)).

- **Diagnostic Guardrails**: Passing `-Wwarning EmbeddedRestrictions` (or `.treatWarning("EmbeddedRestrictions", as: .warning)` in `Package.swift`) lets standard Swift libraries audit Embedded compatibility incrementally before flipping full Embedded compilation on.
- **Stdlib & Hardware Register Ergonomics**: Swift `6.3` added an all-Swift floating-point formatting implementation (`Float`/`Double` `description`/`debugDescription`) inside the Embedded stdlib, while **Swift MMIO `0.1.x`** added SVD-driven register code generation plus LLDB `svd decode TIMER0.CR ... --visual` inspection.
- **Linker & Visibility Control**: **`@section("__DATA,mysection") @used`** (SE-0492) emits globals into custom linker sections for interrupt tables or plugin registries, while **`@export(interface)`** hides function definitions behind callable symbols even under Embedded Swift's aggressive specialization.

### 3.2 Formalized C-ABI Interoperability (`@c` & `@implementation`)

Prior to Swift `6.3`, exporting C-callable symbols from Swift required the underscored, unsupported `@_cdecl` attribute with brittle header synchronization. Swift `6.3` replaced this with first-class C-ABI syntax:

- **`@c(MyLib_initialize) public func initialize()`**: Emits a matching C declaration (`void MyLib_initialize(void);`) directly into the Swift-generated C header.
- **`@c @implementation` (SE-0436)**: Allows Swift to implement a **pre-existing C header** while the compiler enforces ABI/signature conformance—ideal for incrementally replacing C libraries with memory-safe Swift without breaking C/Rust/Zig callers.
- **Relaxed C Signature Tolerance**: Swift `6.3` tracks separate views of underlying C declarations so minor nullability or `Sendable` annotation differences no longer break compilation unless the underlying C ABI actually conflicts.
- **Zero-Copy Buffer Passing (`Span` + `InlineArray` + `Ref`)**: Combining `Span` (non-escaping contiguous view), `InlineArray` (stack/struct fixed array), and Swift `6.4`'s `borrow`/`mutate` accessors (SE-0507) plus `Ref`/`MutableRef` (SE-0519) lets Swift cross C-ABI boundaries without heap allocations or ARC traffic—closing much of the systems-programming gap with Rust slices (`&[T]`) and Zig slices (`[]T`).

## 4. Official Swift SDK for Android (`6.3`–`6.4`) & `swift-java`

### 4.1 Architecture & NDK 30 Integration

- **Native Compilation + Bundled Runtime**: Swift compiles directly to native Android machine code (ARM64/x86_64/armv7) with C/C++ NDK-equivalent compute performance, but Android APKs must **bundle the Swift native runtime**, standard library, and core libraries (`Dispatch`, `Foundation`) as `.so` shared libraries ([Exploring the Swift SDK for Android](https://www.swift.org/blog/exploring-the-swift-sdk-for-android/)).
- **16 KB Page Size & LTS NDK `30` Readiness**: Community maintainers reported clean migration to the official Android SDK specifically to satisfy Android's **`16 KB` ELF page-size alignment** requirement ([Swift Forums Thread #82845](https://forums.swift.org/t/announcing-the-swift-sdk-for-android/82845)). Swift `6.4` moved the official SDK to **LTS NDK `30`** with first-class Android availability checks and integrated **Swift Build** directly into SwiftPM, removing manual post-install scripts ([Swift 6.4 Released](https://www.swift.org/blog/swift-6.4-released/)).
- **ART / Java Interop (`swift-java`)**: Because Android system APIs live in ART (Java/Kotlin), Swift relies on **`swift-java`**'s `jextract` (JNI mode) and `wrap-java` code generators for bidirectional Swift ↔ Java/Kotlin bindings. Unlike Rust's `UniFFI` or `Diplomat` (which compile directly to thin C/JNI shims with zero language runtime), `swift-java` is still actively maturing—community developers on the Swift forums noted early Android crashes and alternative lightweight JNI/NativeActivity wrappers during late 2025–2026.
- **Debugging & IDE Gaps**: Full Android Studio / VS Code `sourcekit-lsp` + LLDB integration and emulator test runners remain active Android Workgroup priorities, though Swift `6.4`'s overhauled LLDB module dependency tracking and Open VSX VS Code extension (compatible with VS Code, Cursor, Antigravity, and Kiro) significantly improved Linux/cross-platform ergonomics.

## 5. Swift for WebAssembly (`6.2` → Nov 2026): WASI, `BridgeJS`, `WasmKit` & `ElementaryUI`

| Component | Late-2026 Status | Key Capabilities & Trade-Offs |
| --- | --- | --- |
| **Swift Wasm Toolchain** | Official (`6.2`–`6.4`, Nov 2026 snapshots) | Targets `wasm32-unknown-wasip1`, `wasip1-threads` (with Embedded stdlib & static WASI `Mutex`), and emerging `wasm32-unknown-emscripten` (`EmscriptenLibc` overlay). Nov 2026 added experimental Wasm macros (`-load-plugin-executable Foo.wasm#Foo`) and documented the Wasm async ABI (`local 0`) ([Swift for Wasm Nov 2026](https://forums.swift.org/t/swift-for-wasm-november-2026-updates/91230)). |
| **`JavaScriptKit` / `BridgeJS`** | `0.44.1` MVP (Feb 2026) → **`0.64.0`** (Nov 2026) | `@JS` bidirectional Swift ↔ JS/TS codegen with `.d.ts` doc comments, associated-value enums, async/throwing closures, and external ESM imports. **`0.64.0`** stopped deduplicating `JSObject` references, making creating/passing/releasing `JSObject`s **30–50% faster** with O(1) cost regardless of live object count (trade-off: `JSObject` is no longer `Hashable`, and `==` calls JS `===`) ([Swift for Wasm Nov 2026](https://forums.swift.org/t/swift-for-wasm-november-2026-updates/91230)). |
| **`WasmKit`** | `0.3.0` (Jun 2026) → **`0.5.0`** (Nov 2026) | Pure-Swift Wasm runtime adding Component Model (`WITOverlayGenerator`), SIMD, Atomics, Exception Handling, Wide Arithmetic, `wasm2wat`, guard-page memory on iOS/Android, and a sans-IO GDB stub proven running a WASI guest on an **ESP32** ([Swift for Wasm Aug 2026](https://forums.swift.org/t/swift-for-wasm-august-2026-updates/89316)). |
| **`ElementaryUI`** | `0.4.0` (Jun 2026) → **`0.9.2`** (Nov 2026) | SwiftUI-inspired reactive browser UI running on Embedded Swift + BridgeJS + `vite-plugin-swift-wasm`, adding basic SSR/SSG `.render()`, SVG transforms, and an OPFS browser filesystem backend ([Swift for Wasm Nov 2026](https://forums.swift.org/t/swift-for-wasm-november-2026-updates/91230)). |

**Production Proof Point**: Goodnotes shipped shared Swift business logic to the web using SwiftWasm, `JavaScriptKit`, and WASI threads ([Swift for Wasm Jun 2026](https://forums.swift.org/t/swift-for-wasm-june-2026-updates/87820)). However, **Foundation is still unsupported in Embedded Swift for Wasm**, forcing developers to choose between full Swift Wasm (larger binary with Foundation) and Embedded Swift Wasm (compact binary, restricted stdlib).

## 6. Comparative Matrix: Swift 6.4 vs. Rust, Zig, and Kotlin Multiplatform (Late 2026)

| Dimension | Swift `6.4` (Embedded + Android + Wasm) | Rust (`2024` Edition) | Zig (`0.15`–`0.16`) | Kotlin `2.5` / Compose Multiplatform `1.13` |
| --- | --- | --- | --- | --- |
| **Android Binary / Runtime Overhead** | Bundles native Swift runtime + stdlib `.so` (LTS NDK `30`, 16 KB ready) | **Minimal**: thin `.so` via `cargo-ndk`, zero GC/runtime | **Minimal**: zero-runtime static/shared `.so` | Native ART bytecode on Android (zero extra runtime) |
| **Android Java/Kotlin Interop** | `swift-java` (`jextract` JNI / `wrap-java`, maturing) | **Mature**: `UniFFI` (coroutines) & `Diplomat` (zero-IDL) | Manual C/JNI or C-ABI shim | **First-class** (same JVM/ART ecosystem) |
| **C-ABI Export Safety** | `@c` / `@c @implementation` + `Span`/`InlineArray` (compiler-checked C header) | `extern "C"` + `cbindgen` / `Diplomat` / `abi-cafe` | First-class C `@cImport` & C ABI (`zig cc`) | JNI / Kotlin/Native C-interop |
| **Wasm Size & Ecosystem** | Good under Embedded Swift + `BridgeJS` (`0.64`), no Foundation in Embedded | **Best-in-class**: `wasm-bindgen`, `workers-rs`, `wasm-opt`, WASI P2 | Very small `.wasm`, manual JS glue | Larger WasmGC bundle (`Kotlin/Wasm`) |
| **Nix / Hermetic Linux CI** | Improving (`Swift Build` + Swiftly + SBOM), still heavier than Cargo/Zig | **Best-in-class** (`Crane` + `Hakari` + R2 Nix binary cache) | **Excellent** (self-contained cross-compiler) | Gradle-heavy (JVM toolchain) |

## 7. Concrete Relevance to `developing-today/code` (`id`, `launchpad`, `roc`)

1. **Keep Rust as the Core Cross-Platform Engine for `id` & `launchpad`**: On Android (`16 KB` page-size enforcement, `cargo-ndk`, `UniFFI`/`Diplomat` Kotlin coroutines) and Cloudflare Workers / browser Wasm (`workers-rs`, `wasm-bindgen`), Rust avoids bundling a Swift runtime `.so` and integrates cleanly with our existing Nix/Crane R2 cache.
2. **Use Swift `6.3`–`6.4` `@c` + `Span` at Apple Platform Host Boundaries**: Whenever `id` or `roc` builds native macOS/iOS host layers (e.g., Apple Silicon Metal/CoreAudio/Keychain shims), Swift `6.4`'s `@c @implementation` + `Span`/`InlineArray` lets Swift expose or consume C-ABI interfaces directly with Rust/Zig/Roc without Objective-C wrapper glue—and can be cross-checked with `abi-cafe` / `abidiff`.
3. **Track `SwiftPM` `6.4` SBOM (SE-0509) & `WasmKit` `0.5` Patterns**: SwiftPM's native SPDX/CycloneDX SBOM generation is a strong supply-chain benchmark alongside our `cargo-deny`/`cargo-vet` workflow, and `WasmKit` `0.5`'s sans-IO GDB stub + ESP32 WASI guest proves lightweight Wasm sandboxing is now viable even on microcontroller-class homelab hardware.
4. **Defer Adopting `swift-java` for `id` Android**: Wait until `swift-java` stabilizes Android Studio/LLDB debugging and matches `UniFFI`/`Diplomat` ergonomics before introducing a Swift runtime dependency into Android APKs.

## 8. Related Research Catalog Entries

- [ABI Cafe & `libabigail` `abidiff`: Cross-Compiler C-ABI Verification for Rust, Zig, and Roc DLL Boundaries (2026)](./abi-cafe-and-libabigail-abidiff-cross-compiler-c-abi-verification-for-rust-zig-and-roc-dll-boundaries-2026.md)
- [Android NDK `r28`–`r29` & `cargo-ndk` `4.1.2` (2025–2026): Feb 2027 16 KB Enforcement, Allocator/zRAM Rules, and Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [Diplomat `0.12`–`0.15` (2025–2026): Zero-IDL Rust C-ABI FFI, Lifetimes, Kotlin, C++, Wasm, and ICU4X](./diplomat-012-to-015-2025-2026-zero-idl-rust-c-abi-ffi-lifetimes-kotlin-cpp-wasm-and-icu4x-2026.md)
- [Compose Multiplatform `1.10`–`1.13` & Kotlin `2.2.20`–`2.5.0`: Stable Wasm, Nav3, Hot Reload, and Android (2026)](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
- [Binaryen `wasm-opt` `125`–`134a`: Wasm 3.0, Stack Switching, Wide Arithmetic, FP16 SIMD, and `wasm-split` (2026)](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
- [Cloudflare `workers-rs` `0.8`–`0.9` & `wasm-bindgen` (2026): Panic Unwind/Abort Recovery, Emscripten, and `workerd` ABI](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)

## 9. Primary Sources

| Source | Focus | URL |
| --- | --- | --- |
| Swift.org Blog (Sep 15, 2025) | Swift `6.2` Release: Approachable Concurrency, `InlineArray`, `Span`, Wasm | https://www.swift.org/blog/swift-6.2-released/ |
| Swift.org Blog (Oct 24, 2025) | Announcing the Swift SDK for Android (`swift-java`, Android Workgroup) | https://www.swift.org/blog/nightly-swift-sdk-for-android/ |
| Swift.org Blog (Nov 17, 2025) | Embedded Swift Improvements in Swift `6.3` (`@c`, `@implementation`, `@section`, Swift MMIO) | https://www.swift.org/blog/embedded-swift-improvements-coming-in-swift-6.3/ |
| Swift.org Blog (Dec 18, 2025) | Exploring the Swift SDK for Android (ART/JNI, `jextract`, production apps) | https://www.swift.org/blog/exploring-the-swift-sdk-for-android/ |
| Swift.org Blog (Mar 24, 2026) | Swift `6.3` Release: Official Android SDK, `@c`, Embedded Swift, module selectors | https://www.swift.org/blog/swift-6.3-released/ |
| Swift.org Blog (Sep 15, 2026) | Swift `6.4` Release: LTS NDK `30`, Swift Build, SBOM (SE-0509), `Ref`/`MutableRef`, `borrow`/`mutate` | https://www.swift.org/blog/swift-6.4-released/ |
| Swift Forums (Jun 29, 2026) | Swift for Wasm June 2026 Updates (Goodnotes Wasm, `WasmKit` `0.3`, Emscripten overlay) | https://forums.swift.org/t/swift-for-wasm-june-2026-updates/87820 |
| Swift Forums (Sep 1, 2026) | Swift for Wasm August 2026 Updates (`WasmKit` on ESP32, `BridgeJS` `0.58`, `ElementaryUI` `0.7`) | https://forums.swift.org/t/swift-for-wasm-august-2026-updates/89316 |
| Swift Forums (Nov 30, 2026) | Swift for Wasm November 2026 Updates (`JavaScriptKit` `0.64` 30–50% faster, `WasmKit` `0.5`, `ElementaryUI` `0.9`) | https://forums.swift.org/t/swift-for-wasm-november-2026-updates/91230 |
| Swift Forums (Oct 2025–May 2026) | Android SDK community feedback & 16 KB page-size migration | https://forums.swift.org/t/announcing-the-swift-sdk-for-android/82845 |
