# Odin (2026, `Q1` to `dev-2026-12`): `zlib` License Switch, First-Class Android APK/AAB Bundling, MSVC/SysV SIMD ABI Parity, `#soa` Overhaul, and `-sandbox-root` vs. Zig `0.17` & Rust `1.100`

- **Lane:** Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status:** Living Research Note (verified against official Odin 2026 newsletters through December 2026)
- **Scope:** Odin's 2026 compiler, ABI, packaging, and standard-library milestones (`Q1` `zlib` license transition, LTO, `#must_tail`, `core:nbio`; `dev-2026-11` first-class Android target & `odin bundle android`, whole-program atomic checking, cleanroom LZ4 & fast deflate/inflate; `dev-2026-12` MSVC/Clang ABI parity, `#no_alias`, `#soa` staggered columns, Hodgepodge sort, content-keyed cache, and `-sandbox-root`), compared against Zig `0.17` and Rust `1.100` for `Roc`, `id`, and `ROC Arcade`.

## 1. Executive Summary

Odin has long positioned itself as a pragmatic, data-oriented C alternative with an implicit `context` (allocator/logger/temp-allocator), native `#soa` (Struct-of-Arrays) types, and batteries-included `core:`/`vendor:` libraries. Across 2026 (`Q1` through `dev-2026-12`), Odin crossed four thresholds that directly intersect `developing-today/code`'s priorities in **Android packaging**, **C/SIMD ABI boundaries**, **build sandboxing**, and **performance engineering**:

1. **`zlib` License Transition & Modern Systems Primitives (`Q1 2026`):** Odin relicensed both the compiler and `base`/`core` collections from BSD 3-Clause to the **`zlib` license** (note: individual `vendor:` packages retain their own licenses), while adding **LTO**, `#must_tail` guaranteed tail calls, `core:nbio` (non-blocking I/O), `core:container/handle_map`, `core:crypto/ecdh`, native UTF-16 strings (`string16`/`cstring16`), `chacha8rand` as default RNG, and a reworked `core:os` ([Odin 2025 Q4 / 2026 Q1 Newsletter](https://odin-lang.org/news/newsletter-2026-q1/)).
2. **First-Class Android Target & Gradle-Free APK/AAB Bundling (`dev-2026-11`):** PR `#8006` added `-subtarget:android` across `arm64`, `arm32`, `amd64`, and `i386` (API level 29+) plus **`odin bundle android`**, which invokes `aapt2`, injects a prebuilt `classes.dex`, aligns, and signs APKs/AABs directly from a standard `main` entry point ([Odin November 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/)).
3. **MSVC/Clang ABI Parity & Compile-Time Sandboxing (`dev-2026-12`):** Landed `proc "vectorcall"`, MSVC-compatible Win32 `fastcall`, exact SysV/Win64 SIMD vector passing, `#no_alias` (C `restrict` semantics on slices/strings/dynamic arrays), content-keyed build caching, and opt-in **`-sandbox-root:<dir>`** confining `import`, `foreign import`, and `#load*` paths ([Odin December 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/)).
4. **Data-Oriented & Compression Speedups (`dev-2026-11` & `dev-2026-12`):** Whole-program atomic memory-ordering validation (`#7816`), `#soa_split` and staggered columns (`up to 4x faster`, `12x faster` append), zero-allocator stable in-place **Hodgepodge sort** (`~10x faster`), cleanroom `core:compress/lz4`, and rewritten `core:compress/zlib` outperforming `vendor:zlib 1.3.2` ([Odin November 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/); [Odin December 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/)).

## 2. 2026 Release Breakdown

| Release Window                  | Key Compiler / ABI / Stdlib Milestones                                                                                                                                                                                                                                                                                                                                                                  | Source                                                                |
| :------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------- |
| **`2025 Q4` – `2026 Q1`**       | Relicensed compiler + `base`/`core` from BSD-3 to **`zlib`**; LTO support; `#must_tail`; `core:os` overhaul (old `core:os/old` deprecated for Q3 2026 removal); `core:nbio`, `core:container/handle_map`, `core:container/xar`, `core:crypto/ecdh`, `vendor:curl`; `string16`/`cstring16`; `chacha8rand` default RNG.                                                                                   | [Q1 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-q1/)  |
| **`dev-2026-11`** (Nov 3, 2026) | **Android support (`#8006`)**: `-subtarget:android` (`arm64`/`arm32`/`amd64`/`i386`, API 29+), `odin bundle android`, vendor-named triples, `--no-undefined` linking; whole-program atomic checking (`#7816`, `#+analysis`, `@(futex=.Wait/.Wake)`); `@(align=N)` on variables; `core:diff` (Myers/Minimal/Histogram); `core:compress/lz4`; rewritten `core:compress/zlib`.                             | [Nov 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/) |
| **`dev-2026-12`** (Dec 1, 2026) | **ABI parity**: `proc "vectorcall"`, MSVC-compatible Win32 `fastcall`, SysV & Win64 SIMD vector passing; **`#no_alias`** on slices/strings/dynamic arrays; **`#soa_split`**, `#soa[dynamic; N]T`, staggered columns, `12x` faster append; **Hodgepodge sort**; inline asm calling procedures; content-keyed build cache & **`-sandbox-root:<dir>`**; `core:encoding`/`core:math`/`core:strconv` audits. | [Dec 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/) |

## 3. Deep Dive: Android ABI & Gradle-Free Bundling (`dev-2026-11`)

Odin's November 2026 Android implementation (`#8006`) surfaces two low-level lessons that apply equally to Rust (`cargo-ndk` / `rndk`) and Zig Android toolchains ([Odin November 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/)):

1. **Vendor-Named Target Triples Prevent Silent LLVM ABI Miscompilation:** Odin explicitly added a vendor field to its Android LLVM target triples because omitting the vendor caused LLVM to miscompile **x86 stack alignment** and **ARM64's reserved `x18` platform register**.
2. **Fail-Fast `--no-undefined` API-Level Enforcement:** Linking Android shared objects with `--no-undefined` turns any call to a bionic/NDK symbol newer than the target `API 29+` floor into an immediate **link-time error** rather than a runtime `dlopen` crash on older devices.
3. **Minimal `odin bundle android` Pipeline:** Like Rust's `rndk` / `cargo-rapk` approach, `odin bundle android` bypasses Gradle for native/game workloads by running `aapt2`, packaging a prebuilt `classes.dex`, zip-aligning, and signing an APK or AAB while letting apps start at a normal `main` entry point.

## 4. ABI Boundaries, Static Analysis & Performance Engineering

- **Cross-Platform Calling Conventions & SIMD ABI (`dev-2026-12`):** Matching MSVC and Clang across `vectorcall`, Win32 `fastcall`, and SysV/Win64 SIMD register passing removes a major class of silent stack/register corruption when calling into C/C++ game engines, audio DSPs, or BLAS/SIMD DLLs ([Odin December 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/)).
- **Whole-Program Atomic Verification (`#7816`):** Unlike most C/C++ compilers, Odin now rejects atomics that LLVM cannot lower and validates atomic memory orderings across the whole program, with `@(futex=.Wait)` / `@(futex=.Wake)` annotations so futex words are checked rather than skipped ([Odin November 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/)).
- **Compile-Time Path Sandboxing (`-sandbox-root:<dir>`):** Confining `import`, `foreign import`, and `#load*` directives to a declared root directory directly mitigates supply-chain or untrusted-cartridge `#load("/etc/passwd")`-style file exfiltration during compilation ([Odin December 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/)).
- **Project-Reported 2026 Benchmarks (Caveated):**
  - _Note: The figures below are project-reported in Odin's official newsletters rather than independent third-party benchmarks._
  - **`core:compress/zlib` (`dev-2026-11`):** Inflate `2.1–2.2x` faster than old `core` and `1.26–1.46x` faster than `vendor:zlib 1.3.2`; Deflate L1–9 `1.54–2.43x` / `1.18–1.86x` faster than `zlib 1.3.2` (sizes `-3%` to `+1.1%`); Level 10 (`Best`) `0.64%` smaller than `zlib -9` at `~1.4x` L9 time ([Nov 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-11/)).
  - **`#soa` & Sorting (`dev-2026-12`):** Staggered `#soa` columns up to `4x` faster, `#soa` append `12x` faster, and Hodgepodge sort (stable, in-place, zero-allocator) `~10x` faster ([Dec 2026 Newsletter](https://odin-lang.org/news/newsletter-2026-12/)).

## 5. Comparison: Odin (`dev-2026-12`) vs. Zig `0.17` vs. Rust `1.100`

| Dimension                    | Odin (`dev-2026-12`)                                                                     | Zig `0.17`                                                                              | Rust `1.100`                                                                   |
| :--------------------------- | :--------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **Memory Safety Model**      | Manual + implicit `context` allocators (arenas/temp); no borrow checker                  | Manual + explicit `Allocator` passing; safety checks in Debug/ReleaseSafe               | Compile-time borrow checker + ownership                                        |
| **C / DLL / SIMD ABI**       | Native `foreign`, MSVC/Clang `vectorcall`/SysV/Win64 SIMD parity, `#no_alias`            | First-class C interop (`addTranslateC`), self-hosted ELF linker, `.def` DLL import libs | `extern "C"` / `c-variadics`, `rust-lld` / `wild`, `zerocopy` / `stabby`       |
| **Android Packaging**        | Built-in `-subtarget:android` + `odin bundle android` (`aapt2` + prebuilt `classes.dex`) | Cross-compile `.so` via Zig CC / NDK; external APK packaging                            | `cargo-ndk` + Gradle (production) or `rndk`/`cargo-rapk` (pure-Rust prototype) |
| **Build Sandboxing & Cache** | Content-keyed cache + `-sandbox-root:<dir>` for `import`/`#load*`                        | Hermetic `build.zig` + Nix-friendly caching                                             | Cargo + Nix (`crane`) / `sccache` + `min-publish-age`                          |
| **License**                  | **`zlib`** (compiler + `base`/`core`; `vendor:` varies)                                  | MIT                                                                                     | MIT / Apache-2.0                                                               |

## 6. Concrete Relevance to `developing-today/code` (`Roc`, `id`, `ROC Arcade`)

1. **Keep Rust & Zig Primary, Borrow Odin's Verification & Packaging Patterns:** `developing-today/code` should stay standardized on **Rust** (`id`, `Fleet`, `Launchpad`) and **Zig** (`Roc` compiler/platforms) rather than adding a third systems language, while adopting three concrete engineering practices validated by Odin's 2026 releases:
   - **Audit Android Target Triples & `--no-undefined`:** Verify that our Rust/Zig Android NDK builds (`id` Android, `ROC Arcade`) always pass `--no-undefined` and proper vendor-qualified triples so API-level symbol drift fails at link time rather than crashing on user devices.
   - **Compile-Time Path Sandboxing for Untrusted Builds:** Odin's `-sandbox-root:<dir>` is a crisp design blueprint for confining asset/cartridge `#load` or macro file reads during `ROC Arcade` / `Launchpad` builds.
   - **Whole-Program Atomic & Futex Auditing:** When writing lock-free ring buffers or futex primitives in Rust/Zig hosts, pair Loom/Miri with explicit LLVM-lowerability and ordering checks across ARM64 and x86_64.
2. **Pure-Safe Compression Comparison:** Compare Odin's rewritten `core:compress/zlib` and `core:compress/lz4` performance envelope against `zlib-rs` (already cataloged) when benchmarking `id` / Nix cache compression pipelines.

## 7. Related Catalog Articles (Verified Siblings)

- [Zig `0.17.0` and `0.17.1`: Breaking Migration, ABI Soundness, Build Server Protocol, and `io_uring` Regression Audit](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)
- [Rust `1.100` and `1.100.1`: Never Type, Allocator API, `DropGuard`, Cargo `min-publish-age`, and `build-dir` Migration](./rust-1100-and-11001-never-type-allocator-api-dropguard-cargo-min-publish-age-and-build-dir-migration-2026.md)
- [`rndk` `0.2.5` and `cargo-rapk` vs. `cargo-ndk` `4.12` + Gradle (2025–2026): Pure-Rust Android APK Packaging Tradeoffs](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)
- [Android NDK `r28` to `r29` and `cargo-ndk` `4.12` (2025–2026): Feb 2027 16KB Enforcement, Allocator/ZRAM Rules, and Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [ARM64EC and ARM64X Rust DLL ABI, FLS, and LLVM `22.1`](./arm64ec-and-arm64x-rust-dll-abi-fls-and-llvm-221-2026.md)
- [Trifecta Tech `zlib-rs` `0.6.7`, `bzip2-rs`, and `libzstd-rs-sys` (2025–2026): Memory-Safe C-ABI Compression, Firefox 151, Wasm, and Nix R2 Builds](./trifecta-tech-zlib-rs-067-bzip2-rs-and-libzstd-rs-sys-2025-2026-memory-safe-c-abi-compression-firefox-151-wasm-and-nix-r2-builds-2026.md)
- [Go `1.26` to `1.27` (2026): Green Tea GC, 30% Faster `cgo`, `encoding/json/v2`, `crypto/mldsa`, and Small-Alloc Paths vs. Rust and Zig](./go-126-to-127-2026-green-tea-gc-30pct-faster-cgo-encoding-json-v2-crypto-mldsa-and-small-alloc-paths-vs-rust-and-zig-for-fleet-and-id-2026.md)

## 8. Verified Primary Sources

1. [Odin Programming Language — 2025 Q4 and 2026 Q1 Newsletter (February 11, 2026)](https://odin-lang.org/news/newsletter-2026-q1/)
2. [Odin Programming Language — November 2026 Newsletter (`dev-2026-11`, November 3, 2026)](https://odin-lang.org/news/newsletter-2026-11/)
3. [Odin Programming Language — December 2026 Newsletter (`dev-2026-12`, December 1, 2026)](https://odin-lang.org/news/newsletter-2026-12/)
