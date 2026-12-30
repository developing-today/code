# macOS Mach-O Dynamic Linking & ABI Boundaries (2025–2026): `dyld4`, `ld_prime` (Xcode 15–27), Chained Fixups, Mergeable Libraries, Hardened Runtime `dlopen`, and Rust/Zig/Roc `cdylib` Packaging for `id`, `Fleet`, `Launchpad`, and `Roc`

- **Catalog Lane**: Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Active Reference Deep-Dive (Verified December 29, 2026)
- **Tracking**: `Refs #20785`
- **Baseline Platform & Toolchains**: Apple **`dyld4`** (`/usr/lib/dyld`, `PrebuiltLoader` / `JustInTimeLoader`), **`ld_prime`** (default since Xcode 15; `-ld_classic` deprecated in Xcode 16 and `ld64` removed in **Xcode 27 beta**), **`LC_DYLD_CHAINED_FIXUPS`** + page-in linking, **`LC_ATOM_INFO`** mergeable libraries, **Hardened Runtime** Library Validation, and **`ld64.lld`** (LLVM Mach-O linker).

## Executive Summary

While Linux ELF (`glibc 2.44` / `musl 1.2.6`), Windows PE/COFF (`lld-link` / `ARM64EC`), and Android Bionic (`16KB` `PT_LOAD`) each impose distinct dynamic-linking constraints, **macOS Mach-O** enforces an equally strict set of runtime, security, and ABI invariants that routinely break cross-platform Rust, Zig, and Roc `cdylib` deployments when treated like Unix `.so` files.

Four architectural realities govern macOS dynamic libraries and plugin boundaries in late 2026:

1. **`dyld4` & `LC_DYLD_CHAINED_FIXUPS` (the blueprint behind Linux's Dec 2026 `mfixup`)**: Apple's unified `dyld4` loader eliminates the legacy `dyld2` fallback and pairs read-only `PrebuiltLoaderSet` closures with **chained fixups** (`LC_DYLD_CHAINED_FIXUPS`) and kernel **page-in linking**—deferring `__DATA` relocation writes until page fault rather than dirtying every writable page before `main()` ([apple-oss-distributions/dyld — `dyld4.md`](https://github.com/apple-oss-distributions/dyld/blob/main/doc/dyld4.md); [WWDC22 Session 110362 — Link fast](https://wwdcnotes.com/documentation/wwdc22-110362-link-fast-improve-build-and-launch-times/)).
2. **`ld_prime` is now the sole Apple static linker, and `LC_ATOM_INFO` enables mergeable libraries**: Introduced in Xcode 15, Apple deprecated `-ld_classic` in Xcode 16 and removed the legacy `ld64` implementation in **Xcode 27 beta**, leaving `ld_prime` as the sole `ld` backend ([Xcode 16 Release Notes](https://developer.apple.com/documentation/xcode-release-notes/xcode-16-release-notes); [Apple Developer Forums — Linker](https://developer.apple.com/forums/tags/linker)). Mergeable libraries (`-make_mergeable` / `LC_ATOM_INFO`) defer the static-vs-dynamic link decision until final app linking ([Apple Developer — Mergeable Libraries](https://developer.apple.com/documentation/xcode/configuring-your-project-to-use-mergeable-libraries); [MergeableLibraryInternals](https://github.com/kateinoigakukun/MergeableLibraryInternals)).
3. **Hardened Runtime Library Validation & Apple Silicon mandatory signing govern every `dlopen` and `install_name_tool` call**: Notarized macOS apps require Hardened Runtime, whose default **Library Validation** blocks loading any third-party or differently signed `.dylib` unless the host opts into `com.apple.security.cs.disable-library-validation` (which triggers extra Gatekeeper scrutiny) ([Apple Developer — Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime); [Disable Library Validation Entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.disable-library-validation)). On Apple Silicon (`arm64`), mutating `@rpath` or `LC_ID_DYLIB` via `install_name_tool` invalidates the linker's ad-hoc signature and causes immediate `EXC_BAD_ACCESS (SIGKILL (Code Signature Invalid))` unless re-signed ([LibreCAD #2574, May 2026](https://github.com/LibreCAD/LibreCAD/issues/2574)).
4. **Two-level namespaces and `dlclose` `neverUnload` policies**: Unlike ELF's default flat global symbol table, Mach-O defaults to **two-level namespaces** (recording the defining library ordinal per import), and `dyld4` permanently pins images containing Objective-C or Swift metadata (`neverUnload()`), making hot-reload plugin unloading via `dlclose()` unreliable for Rust/Zig plugins that transitively touch Apple frameworks ([apple-oss-distributions/dyld — `MachOAnalyzer.cpp`](https://github.com/apple-oss-distributions/dyld/blob/main/common/MachOAnalyzer.cpp)).

## 1. Architecture: `dyld4`, `PrebuiltLoaderSet`, and `LC_DYLD_CHAINED_FIXUPS`

### `dyld4` Unified Runtime State & Loader Continuum

In Apple's open-source `dyld` design (`doc/dyld4.md`), `/usr/lib/dyld` owns all dynamic-loader runtime logic while `libdyld.dylib` remains a thin stub ([apple-oss-distributions/dyld — `dyld4.md`](https://github.com/apple-oss-distributions/dyld/blob/main/doc/dyld4.md)):

- **Immutable vs. mutable process state**: Fixed process policy (security policy, dyld shared cache pointer, platform, logging flags) lives in `DyldProcessConfig`, constructed in `dyld`'s `__DATA_CONST` segment before it is marked read-only. Mutable process state (loaded image array `Array<dyld4::Loader*>`, locks, notifier callbacks) lives in `DyldRuntimeState`, stack-allocated inside `dyld`'s `start()` rather than in writable globals.
- **No `dyld2` fallback**: Whereas `dyld3` fell back to `dyld2` for non-containerized macOS apps, `dyld4` runs a single codebase across an image-by-image continuum of two loader types:
  - **`PrebuiltLoader`**: Compact, read-only, pre-resolved image metadata (either embedded in the OS dyld shared cache or persisted on disk as a `PrebuiltLoaderSet` closure under `~/Library/Caches/com.apple.dyld/`).
  - **`JustInTimeLoader`**: Heap-allocated loader that parses Mach-O load commands on the fly when no valid closure exists.
- **Closure invalidation & security policy**: `dyld4` refuses to build or reuse a `PrebuiltLoaderSet` whenever `DYLD_INSERT_LIBRARIES`, `DYLD_*_PATH`, `DYLD_IMAGE_SUFFIX`, or symbol interposing is active, and **invalidates closure files across reboots** to prevent persistence attacks ([apple-oss-distributions/dyld — `PrebuiltLoaderSet_Policy.md`](https://github.com/apple-oss-distributions/dyld/blob/main/doc/PrebuiltLoaderSet_Policy.md)). Developers can force closure behavior during profiling via `DYLD_USE_CLOSURES=0` (JIT only), `1` (JIT + write closure), or `2` (require prebuilt closure).

### Chained Fixups (`LC_DYLD_CHAINED_FIXUPS`) & Page-In Linking

Traditional Mach-O `LC_DYLD_INFO_ONLY` stored separate rebase and bind opcode streams in `__LINKEDIT`, forcing `dyld` to walk and dirty every writable `__DATA` page eagerly at launch. **Chained fixups** (`LC_DYLD_CHAINED_FIXUPS`) encode the next-fixup delta directly inside the pointer slots of `__DATA` / `__DATA_CONST`, shrinking `__LINKEDIT` and enabling **page-in linking** (introduced at WWDC22 Session 110362): the kernel applies rebase/bind fixups lazily as each page is faulted in, leaving untouched data pages clean and reducing startup CPU and dirty RSS ([WWDC22 110362](https://wwdcnotes.com/documentation/wwdc22-110362-link-fast-improve-build-and-launch-times/); [The Mach-O File Format, Dec 2026](https://leanpub.com/themach-ofileformat/sample.pdf)).

This is the exact architectural lineage behind the December 2026 Linux `mfixup` + chained-fixups + direct-binding prototype (`arXiv:2612.23814`) analyzed in our sibling Linux dynamic linker deep-dive ([glibc 2.43–2.44 & Dec 2026 Linux Dynamic Linker Breakthroughs](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)).

## 2. Static Linkers: `ld_prime` (Xcode 15–27), Mergeable Libraries, and `ld64.lld`

| Linker | Status (Late 2026) | Chained Fixups & Mergeable Libs | Notable Strengths & Known Failure Modes |
| --- | --- | --- | --- |
| **Apple `ld_prime` (`ld`)** | Sole Apple linker; `-ld_classic` deprecated in Xcode 16 and `ld64` removed in **Xcode 27 beta** ([Apple Forums](https://developer.apple.com/forums/tags/linker); [Xcode 16 Notes](https://developer.apple.com/documentation/xcode-release-notes/xcode-16-release-notes)) | Full `LC_DYLD_CHAINED_FIXUPS`, `-make_mergeable` (`LC_ATOM_INFO`), `-merge_framework`, automatic Apple Silicon ad-hoc signing | Authoritative Apple SDK / `.tbd` / `arm64e` PAC support; macOS-host only (not usable for Linux-to-macOS cross-linking without remote builders). |
| **LLVM `ld64.lld`** | Production Mach-O flavor of LLVM `lld` (default for Chrome on macOS; ~3–4x faster than legacy `ld64` on large links) ([EuroLLVM 2022 LLD Mach-O](https://llvm.org/devmtg/2022-05/slides/2022EuroLLVM-LLD-for-Mach-O.pdf)) | Supports `-fixup_chains` and `llvm-otool -chained_fixups` ([LLVM D131982](https://reviews.llvm.org/D131982)); `-static` unimplemented (emits dynamic image) ([UniXNU HANDOFF, Nov 2026](https://github.com/licg89/UniXNU-dandelion/blob/main/HANDOFF.md)) | **Late-2026 failure mode**: 16-bit page-index overflow in Mach-O chained fixups when `__DATA` exceeds 256 MiB (e.g., instrumented x64 coverage/fuzzer builds or oversized `__DATA,__thread_data`), requiring `-no_fixup_chains` ([Chromium #574507659, Oct 2026](https://issues.chromium.org/issues/574507659); [Google IssueTracker #581484658](https://issuetracker.google.com/issues/581484658)). |
| **Zig Mach-O linker / `mold 3.1`** | Zig self-hosted Mach-O linker (`cargo-zigbuild` universal2); `mold 3.1` macOS beta ([cargo-zigbuild](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md); [mold 3.1](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)) | Cross-compilation from Linux/Nix hosts without Xcode | Verify ad-hoc code signing (`codesign --force --sign -`) and `@rpath` install names in macOS CI before release distribution. |

### Mergeable Libraries (`LC_ATOM_INFO`)

Introduced in Xcode 15, a **mergeable library** (`-dylib -make_mergeable` or Xcode `MERGEABLE_LIBRARY = YES`) is a Mach-O `.dylib` carrying additional relocation/atom metadata inside an **`LC_ATOM_INFO`** load command ([MergeableLibraryInternals](https://github.com/kateinoigakukun/MergeableLibraryInternals)).

- **Debug builds** link dynamically for fast incremental rebuilds.
- **Release builds** (`MERGED_BINARY_TYPE = automatic` or `-merge_framework`) statically merge direct mergeable `.dylib` dependencies into the host executable or group library, eliminating dynamic-link launch overhead while preserving framework resource lookup via a `dyld_image_path_containing_address` hook ([Apple Developer — Mergeable Libraries](https://developer.apple.com/documentation/xcode/configuring-your-project-to-use-mergeable-libraries)).
- **Trade-off for Rust/Zig/Roc**: Mergeable libraries are Apple `ld_prime`-specific (`LC_ATOM_INFO` is not a universal cross-platform format). For Rust/Zig/Roc components embedded in macOS app bundles, shipping either a single static library (`.a` / `staticlib`) or a minimal coarse-grained `cdylib` avoids `LC_ATOM_INFO` toolchain lock-in while achieving the same launch-time win.

## 3. Hardened Runtime, Library Validation, and Apple Silicon Signing Traps

### Hardened Runtime & `dlopen` Security Boundaries

Apple requires **Hardened Runtime** for every notarized macOS app ([Apple Developer — Hardened Runtime](https://developer.apple.com/documentation/security/hardened-runtime); [Configuring the Hardened Runtime](https://developer.apple.com/documentation/xcode/configuring-the-hardened-runtime)). Four runtime exceptions directly affect `id`, `fleet`, `launchpad`, and `roc` plugins/JITs:

| Entitlement Key | Default | Effect on Dynamic Linking / Runtimes | Operational Risk & Guidance |
| --- | --- | --- | --- |
| **Library Validation** (enabled by default; exception: `com.apple.security.cs.disable-library-validation`) | Enforced (`false` exception) | Permits loading only Apple-signed libraries or `.dylib`s signed with the **same Team ID** as the host executable. Blocks arbitrary third-party or unsigned `dlopen()` plugins. | Disabling triggers **extra Gatekeeper security checks** ([Apple Docs](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.disable-library-validation)). Prefer **Wasmtime / WASI components** or **out-of-process IPC** for untrusted third-party plugins so the host keeps Library Validation enabled. |
| `com.apple.security.cs.allow-jit` | `false` | Allows `MAP_JIT` (`W^X` thread-local write-protect toggling via `pthread_jit_write_protect_np`) for Cranelift/Wasmtime/V8/Roc JITs. | Narrowest safe JIT exception; never substitute `allow-unsigned-executable-memory` unless legacy code cannot use `MAP_JIT`. |
| `com.apple.security.cs.allow-dyld-environment-variables` | `false` | Allows `DYLD_INSERT_LIBRARIES`, `DYLD_LIBRARY_PATH`, etc. | Leave **disabled** in release builds; `dyld` silently strips `DYLD_*` env vars for Hardened Runtime / restricted binaries. |
| `com.apple.security.cs.disable-executable-page-protection` | `false` | Disables code-signing page protections entirely. | **Never** ship in production; breaks Hardened Runtime's core integrity guarantee. |

### The `install_name` & `install_name_tool` Apple Silicon `SIGKILL` Trap

Two recurring packaging failures hit Rust and C/C++ `cdylib`s on macOS:

1. **Baked CI build paths in `LC_ID_DYLIB`**: By default, `rustc` / `cargo` builds a `cdylib` whose `LC_ID_DYLIB` install name embeds the local or CI `target/release/deps/libfoo.dylib` path rather than `@rpath/libfoo.dylib` ([Latias94/merman #55, Aug 2026](https://github.com/Latias94/merman/issues/55)). Any downstream binary linked against it fails at launch with `dyld: Library not loaded` once moved off the build host.
   - **Fix at link time**: Pass `-C link-arg=-Wl,-install_name,@rpath/libfoo.dylib` in `build.rs` or `.cargo/config.toml` and add `-Wl,-rpath,@loader_path` (or `@executable_path/../Frameworks` for `.app` bundles) on the host binary.
2. **Post-link `install_name_tool` invalidates Apple Silicon signatures**: Apple Silicon (`arm64`) enforces mandatory code signing on every Mach-O image (the linker attaches an ad-hoc signature automatically) ([Apple Developer Forums — Linker](https://developer.apple.com/forums/tags/linker)). Rewriting load commands afterward with `install_name_tool -id` or `-change` invalidates that signature, causing macOS to kill the process immediately on launch with `EXC_BAD_ACCESS (SIGKILL (Code Signature Invalid)) / Termination Reason: Namespace CODESIGNING, Code 2 Invalid Page`, which Finder reports as a "damaged" app ([LibreCAD #2574, May 2026](https://github.com/LibreCAD/LibreCAD/issues/2574); [App-LabRecorder #125, Mar 2025](https://github.com/labstreaminglayer/App-LabRecorder/issues/125)).
   - **Fix**: Prefer link-time `-Wl,-install_name,@rpath/...` so no post-link mutation is needed; whenever `install_name_tool` or `lipo` is unavoidable (e.g., bundling third-party `.dylib`s or Universal2 fat binaries), always follow it with `codesign --force --sign - <dylib>` (for local/dev) or Developer ID signing + `notarytool` (for release).

## 4. Two-Level Namespaces, `dlopen`, and `dlclose` (`neverUnload`)

Unlike Linux ELF's default flat global namespace (which requires `DT_VERDEF` symbol versioning or `dlmopen` to prevent cross-plugin collisions — see [ELF `DT_VERDEF` & `dlmopen`](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)), Mach-O defaults to a **two-level namespace**: every imported symbol records the `(library ordinal, symbol name)` pair resolved at static link time ([Apple Developer Forums — Linker](https://developer.apple.com/forums/tags/linker)). Two plugins linking different major versions of a transitive dependency do not accidentally collide unless explicitly linked with `-flat_namespace` or pierced via `DYLD_INTERPOSE`.

However, **`dlclose()` is not a general-purpose unload primitive on modern macOS**:

- In `apple-oss-distributions/dyld` (`common/MachOAnalyzer.cpp`, `dyld/Loader.cpp`, `dyld/DyldAPIs.cpp`), `dyld4` enforces a **`neverUnload()`** policy: any image containing **Objective-C or Swift metadata** (`hasSwiftOrObjC`) is permanently pinned in memory (`neverUnload` / `leaveMapped`) and will never be unmapped by `dlclose()` ([MachOAnalyzer.cpp](https://github.com/apple-oss-distributions/dyld/blob/main/common/MachOAnalyzer.cpp); [DyldAPIs.cpp](https://github.com/apple-oss-distributions/dyld/blob/main/dyld/DyldAPIs.cpp)).
- Rust `cdylib` plugins that transitively link macOS system frameworks (e.g., `CoreFoundation`, `Security`, `AppKit`, `Metal`, or `Foundation`) or export symbols bound by the host often remain resident even after `dlclose()` returns `0`.
- **Implication for hot-reload**: Treat `dlopen` plugins on macOS as **process-lifetime loads** (matching our `libloading` / `dlopen2` Rust FFI guardrails) or use **Wasmtime / WASI components** or **subprocesses** when true unload/reload semantics are required.

## 5. Cross-Platform Dynamic Linking Comparison (ELF vs. PE/COFF vs. Android vs. Mach-O)

| Dimension | Linux ELF (`glibc 2.44` / `musl 1.2.6`) | Windows PE/COFF (`lld-link`) | Android Bionic (`NDK r28–r31`) | macOS Mach-O (`dyld4` / `ld_prime`) |
| --- | --- | --- | --- | --- |
| **Default symbol namespace** | Flat global (`RTLD_LOCAL` for `dlopen`); direct binding is Dec 2026 prototype (`arXiv:2612.23814`) | Per-DLL import table (two-level) | Flat global + linker namespaces (`linkerconfig`) | **Two-level namespace** by default (`(lib ordinal, symbol)`) |
| **Lazy page-in relocations** | `DT_RELR` (eager); `mfixup` page-in linking is Dec 2026 prototype | Base relocs / ASLR | `DT_RELR` + `16KB` `PT_LOAD` alignment mandatory (Feb 2027) | **`LC_DYLD_CHAINED_FIXUPS`** + kernel **page-in linking** (production) |
| **Runtime plugin verification** | None by default (SELinux/IMA optional) | Authenticode optional | SELinux + APK `extractNativeLibs` | **Hardened Runtime Library Validation** + mandatory `arm64` `codesign` |
| **Search-path tokens** | `$ORIGIN` in `DT_RUNPATH` | Side-by-side / `LOAD_LIBRARY_SEARCH_*` | APK `lib/<abi>/` | `@rpath`, `@loader_path`, `@executable_path` (`LC_RPATH`, `LC_ID_DYLIB`) |
| **Reliable `dlclose` unload** | Unreliable with `STB_GNU_UNIQUE` / TLS / `musl` no-op | `FreeLibrary` works if no dangling threads/FLS | Unreliable with JNI / TLS | **`neverUnload()`** for ObjC/Swift images; treat as process-lifetime |

## 6. Concrete Relevance & Actionable Guardrails for `id`, `Fleet`, `Launchpad`, and `Roc`

1. **Rust & Zig `cdylib` build rules (`id`, `roc` hosts, `launchpad`)**:
   - Always emit `-Wl,-install_name,@rpath/lib<name>.dylib` at link time for every macOS `cdylib` and set `-Wl,-rpath,@loader_path` (CLI/dev) or `@executable_path/../Frameworks` (`.app` bundle) on host executables.
   - Add a CI check (`otool -L` / `otool -D` or `lief` Mach-O inspection — see [LIEF 1.0](./lief-100-2026-elf-pe-macho-android-dex-oat-rust-bindings-runtime-api-and-vs-patchelf-for-id-and-nix-2026.md)) rejecting any shipped `.dylib` whose `LC_ID_DYLIB` contains `/Users/`, `/nix/store/`, or `/target/`.
   - Whenever packaging invokes `install_name_tool` or `lipo`, unconditionally run `codesign --force --sign -` (dev/CI) or Developer ID signing + `codesign --verify --deep --strict` (release) to prevent Apple Silicon `SIGKILL (Code Signature Invalid)`.
2. **Plugin architecture for `id` & `roc` on macOS**:
   - Keep **Hardened Runtime Library Validation enabled** on notarized macOS apps. Only load first-party `.dylib`s signed with the same Team ID via `dlopen`; route third-party or user-authored extensions through **Wasmtime / WASI components** (using `com.apple.security.cs.allow-jit` for Cranelift `MAP_JIT` rather than `disable-library-validation`) or isolated subprocesses.
   - Never rely on `dlclose()` for hot-reloading macOS native plugins; pass `-exported_symbols_list` to keep C-ABI exports minimal and avoid accidental symbol retention.
3. **Large `ld64.lld` coverage/fuzzer builds**:
   - If macOS x64 coverage or fuzzing builds using `ld64.lld` hit `__DATA` > 256 MiB chained-fixup 16-bit page-index overflow (`page index in __DATA... too large for chained fixups`), fall back to `-Wl,-no_fixup_chains` on instrumented builds only (keep chained fixups enabled on release builds for page-in linking).
4. **Drop `-ld_classic` everywhere**:
   - Audit Nix Darwin stdenv wrappers, Cargo configs, and Zig/C build scripts to ensure `-Wl,-ld_classic` is never passed, since Xcode 16 deprecated it and Xcode 27 beta removed `ld64`.

## 7. Fact vs. Claim vs. Open Gaps

- **Verified primary facts**: `dyld4` `PrebuiltLoader`/`JustInTimeLoader` architecture and reboot closure invalidation (`apple-oss-distributions/dyld`); `neverUnload()` ObjC/Swift pinning (`MachOAnalyzer.cpp`); Xcode 16 deprecation of `-ld_classic` and Xcode 27 beta removal of `ld64` (Apple docs/forums); Hardened Runtime Library Validation and Gatekeeper scrutiny (Apple docs); `LC_ATOM_INFO` mergeable library mechanics; `install_name_tool` Apple Silicon `SIGKILL` (`LibreCAD #2574`, `Latias94/merman #55`); `ld64.lld` 16-bit chained-fixup page-index overflow (`Chromium #574507659`, `IssueTracker #581484658`).
- **Benchmark attribution**: The ~3–4x `ld64.lld` vs. legacy `ld64` link-time speedup is from LLVM/Chrome's EuroLLVM 2022 benchmarks (prior to Apple's `ld_prime` rewrite); direct late-2026 benchmarks of `ld_prime` vs. `ld64.lld` vs. `mold 3.1` on Rust/Zig workspaces remain an open measurement gap.
- **Open gap / next refresh**: Verify `arm64e` Pointer Authentication (PAC) ABI stabilization for third-party macOS binaries on macOS 26+ and benchmark `ld_prime` vs. `ld64.lld` vs. `mold 3.1` on `developing-today/code` macOS Universal2 builds.

## Related Catalog Articles

- [glibc 2.43–2.44 & Dec 2026 Linux Dynamic Linker Breakthroughs (`mfixup`, Chained Fixups, Direct Binding)](./glibc-243-to-244-and-dec-2026-dynamic-linker-breakthroughs-mfixup-chained-fixups-direct-binding-and-ldso-libc-decoupling-for-id-fleet-and-nix-2026.md)
- [musl 1.2.5–1.2.6 vs. glibc 2.44 (`crt-static` & `dlopen` Boundaries)](./musl-125-to-126-2025-2026-cves-rust-193-bundled-sysroot-crt-static-glibc-leak-and-dlopen-boundaries-vs-glibc-244-for-id-and-fleet-2026.md)
- [ELF `DT_VERDEF` Symbol Versioning & `dlmopen` Plugin Isolation](./elf-dt-verdef-symbol-versioning-and-dlmopen-plugin-isolation-2026.md)
- [Windows PE/COFF Fast Linking (`lld-link` vs. MSVC `link` & `ARM64EC`)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
- [`ARM64EC` & `ARM64X` Rust DLL ABI, FLS & LLVM 22.1](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
- [Android 16KB Page-Size Enforcement (`NDK r28`, `PT_LOAD`/`RELRO`)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
- [`cargo-zigbuild` 0.20–0.25 (`glibc` Pinning & macOS Universal2)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- [LIEF 1.0 (ELF/PE/Mach-O/DEX Rust Bindings vs. `patchelf`)](./lief-100-2026-elf-pe-macho-android-dex-oat-rust-bindings-runtime-api-and-vs-patchelf-for-id-and-nix-2026.md)
- [`mold` 3.1 (Dec 2026 Rust Linker, macOS/Windows Beta & `arm64` PAC/BTI/GCS)](./mold-310-dec-2026-rust-linker-macos-windows-beta-compact-debug-arm64-bti-pac-gcs-mimalloc-372-and-vs-wild-lld-for-developing-today-2026.md)
- [`stabby` 72.1.16 & Rust ABI-Stable Plugin Boundaries](./stabby-72116-and-rust-abi-stable-plugin-boundaries-2025-2026-niche-sum-types-vtables-libloading-and-safe-linking-2026.md)
