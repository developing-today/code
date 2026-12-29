---
slug: android-16kb-compliance-audit-for-rust-cdylib-and-roc-mobile
title: "Android 16 KB Page-Size Compliance Audit for Rust cdylib, UniFFI & Roc Mobile Builds"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - android-16kb-page-size-enforcement-ndk-r28-agp-851-and-allocator-rules-2026.md
  - android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps.md
  - android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md
  - roc-zig-compiler-and-rust-host-abi-matrix-for-roc-arcade.md
---

# Android `16 KB` Page-Size Compliance Audit for Rust `cdylib`, `UniFFI` & `Roc` Mobile Builds

## Executive Summary

Google Play enforces a hard **February 1, 2027** release block for Android apps targeting `arm64-v8a` / `x86_64` whose native shared libraries (`.so`), APK/AAB ZIP entries, or native allocators are incompatible with **16 KB virtual memory page sizes**. For `developing-today/code`'s Rust `cdylib` (`UniFFI`) and Roc-compiled native mobile artifacts, compliance is a three-layer problem: **(1) ELF `PT_LOAD` segment alignment (`0x4000` / `2**14`)**, **(2) APK/AAB uncompressed `.so` ZIP alignment (`zipalign -P 16`)**, and **(3) runtime allocator & `mmap` page-size hygiene (`sysconf(_SC_PAGESIZE)`)**.

**Recommendation**: Pin Android CI to **`NDK r28+`** and **`AGP 8.5.1+`**, enforce explicit `-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,common-page-size=16384` flags in `.cargo/config.toml` (covering any transitive `NDK r27`/C/Zig crates), add a mandatory dual-layer CI gate (`readelf -l` + `zipalign -c -P 16 -v 4`), and audit all Rust/Zig/Roc allocators on a `16 KB` Android emulator (`adb shell getconf PAGE_SIZE == 16384`).

---

## Architecture, Toolchain Layers & Compliance Matrix

Android's `16 KB` transition affects every stage from Rust/Zig/Roc object compilation through APK packaging and runtime `mmap` execution:

| Layer                          | Requirement                                                                                            | Failing Signature                                                                      | Compliant Signature                                                         |
| :----------------------------- | :----------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- |
| **ELF Linker (`PT_LOAD`)**     | Every `LOAD` segment aligned to `16 KB` (`NDK r28+` default; explicit flags for `r27` or custom `lld`) | `readelf -l` shows `Align 0x1000` (`llvm-objdump` `align 2**12`)                       | Every `LOAD` segment shows `Align 0x4000` (`2**14`) or `0x10000` (`2**16`)  |
| **APK / AAB Packaging**        | Uncompressed `.so` libraries aligned on `16 KB` ZIP boundaries (`AGP 8.5.1+`)                          | `zipalign -c -P 16 -v 4 app.apk` fails even if `readelf -l` passes                     | `zipalign -c -P 16 -v 4 app.apk` exits `0` (`Verification successful`)      |
| **Native Allocators & `mmap`** | Dynamic page-size discovery via `sysconf(_SC_PAGESIZE)` or `getpagesize()`                             | Hardcoded `4096` / `PAGE_SIZE` macro causes `SIGSEGV` or `EINVAL` on `mprotect`/`mmap` | Dynamic runtime page size, page-multiple slabs, immediate `madvise` release |
| **Runtime Verification**       | Execute app + UniFFI + Roc host tests on `16 KB` Android image                                         | Only tested on legacy `4 KB` emulator                                                  | `adb shell getconf PAGE_SIZE` returns `16384` and full smoke suite passes   |

### Key Question 1: Automated ELF & ZIP CI Verification Gate

A critical operational distinction documented in late-2026 Android migration audits is separating **ELF compilation failures** from **ZIP packaging failures**:

1. **Stage A — Static ELF Segment Audit (Post-Cargo / Post-Roc Build)**:
   - Inspect every produced `.so` (including `UniFFI` bridges, transitive C/C++ `cc-rs` artifacts, and Roc-emitted object files linked into `lib*.so`) using `readelf -l <lib.so>` or `llvm-objdump -p <lib.so>`.
   - Fail the build if **any** `LOAD` program header reports alignment `< 0x4000` (`2**14`).
   - Always pass `-C link-arg=-Wl,-z,max-page-size=16384` and `-C link-arg=-Wl,-z,common-page-size=16384` for `aarch64-linux-android` and `x86_64-linux-android` in `.cargo/config.toml` so builds remain compliant even if a developer machine or transitive build script invokes an older NDK linker.
2. **Stage B — APK / AAB Packaging Audit (Post-Gradle Assemble)**:
   - Upgrade Android Gradle Plugin to **`AGP 8.5.1+`** so uncompressed `.so` files inside APKs/AABs are `16 KB`-aligned automatically.
   - Run `zipalign -c -P 16 -v 4 <app.apk>` in CI. If Stage A (`readelf -l`) passes (`0x4000`) while Stage B (`zipalign`) fails, the defect is strictly in Gradle/packaging or an unaligned third-party AAR—never waste time debugging Rust linker flags.

### Key Question 2: Allocator Audit (`jemalloc`, `mimalloc`, Zig & Roc on Android `arm64`)

Google's December 2026 Android `16 KB` guidance specifies **four mandatory rules for custom native allocators**:

1. **Dynamic Page-Size Query**: Always query `sysconf(_SC_PAGESIZE)` (never compile-time `4096` constants or legacy kernel `PAGE_SIZE` macros).
2. **Dense-First Allocation**: Pack small allocations densely within already-committed `16 KB` pages before requesting new pages from the kernel to avoid 4x RSS bloat.
3. **Page-Size-Multiple Slab Alignment**: Align allocator slabs and `mmap` regions to exact multiples of `sysconf(_SC_PAGESIZE)`.
4. **Prompt Memory Reclamation**: Issue `madvise(MADV_DONTNEED)` or `MADV_FREE` immediately when freeing cached buffers **`> 64 KB`**.

**Stack-Specific Audit Findings for Rust `cdylib`, `UniFFI`, and Roc**:

- **Default Rust Android Allocator (Bionic `scudo` via `std::alloc::System`)**: Safest default on Android `arm64`—Bionic's system allocator is maintained by AOSP for `16 KB` kernels and requires zero custom page-size configuration.
- **`jemalloc` (`tikv-jemallocator`)**: **High-risk footgun on Android.** `jemalloc` compiles its page size (`LG_PAGE`) at build time; default `4 KB` (`LG_PAGE=12`) builds fail or misalign on `16 KB` kernels unless explicitly configured with `--with-lg-page=14` (or `16`), which then wastes memory on `4 KB` devices. Avoid bundling `jemalloc` on Android unless strictly required.
- **`mimalloc`**: Queries `sysconf(_SC_PAGESIZE)` dynamically in modern versions, but still increases binary size and requires verifying that `mimalloc`'s segment commit/purge (`madvise`) honors Android's `> 64 KB` reclamation rule.
- **Roc + Zig Host Allocator**: Roc's C/Zig host ABI receives allocator callbacks (`roc_alloc`, `roc_realloc`, `roc_dealloc`) from the Rust host. Routing Roc's host callbacks directly to Rust's `std::alloc::System` (Bionic `scudo`) guarantees `16 KB` allocator compliance automatically without auditing custom Zig page allocators.

---

## History & Evolution

- **2024–2025 (Android 15 Opt-In)**: Android 15 introduced `16 KB` page-size device support on ARM64 SoCs to reduce TLB misses and speed up app launches and camera/boot times, initially as a developer opt-in.
- **2025–2026 (`NDK r28`, `AGP 8.5.1`)**: Google made `16 KB` ELF alignment the default in `NDK r28` and updated `AGP 8.5.1+` to align uncompressed `.so` ZIP entries to `16 KB`.
- **February 1, 2027 (Hard Play Store Enforcement)**: Google Play blocks new releases and updates targeting Android 15+ devices if native `.so` binaries or APK packaging fail `16 KB` compliance checks.

---

## Trade-Offs, Failure Modes & Performance Characteristics

| Failure Mode                                            | Symptom on `16 KB` Device                                                    | Prevention                                                                                     |
| :------------------------------------------------------ | :--------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **Unaligned `PT_LOAD` (`0x1000`)**                      | `dlopen()` fails immediately at app launch (`UnsatisfiedLinkError`)          | `NDK r28+` + `-Wl,-z,max-page-size=16384` + `readelf -l` CI gate                               |
| **Unaligned ZIP Entry**                                 | APK installs on `4 KB` devices but crashes on `16 KB` Play verification      | `AGP 8.5.1+` + `zipalign -c -P 16 -v 4` CI gate                                                |
| **Prebuilt Third-Party `.so` in AAR/Crate**             | First-party Rust `.so` is `0x4000`, but transitive C/C++ library is `0x1000` | Run `readelf -l` recursively over _every_ `.so` extracted from the final APK/AAB               |
| **Hardcoded `4096` in `mmap`/`mprotect` or `jemalloc`** | Silent memory corruption or `SIGSEGV`/`EINVAL` only on `16 KB` kernels       | Use Bionic `std::alloc::System`; test on `16 KB` emulator (`getconf PAGE_SIZE == 16384`)       |
| **Binary Size Growth**                                  | `16 KB` segment padding adds up to ~12–48 KB per `.so` on disk               | Merge multiple small Rust `UniFFI` crates into a single workspace `cdylib` (`libid_mobile.so`) |

---

## Cross-Platform, Wasm & Android Implications

- **Single Consolidated `cdylib`**: Combining `id`, `UniFFI` bindings, and Roc host shims into one consolidated Android `cdylib` minimizes per-`.so` `16 KB` ELF padding overhead and simplifies `readelf -l` verification.
- **Cross-Platform Parity (`x86_64` / `arm64` / `wasm32`)**: Wasm linear memory uses fixed `64 KB` (`65536`-byte) pages—already a clean `4x` multiple of Android's `16 KB` pages. Only native Android `arm64-v8a` and `x86_64` shared libraries require ELF/ZIP alignment enforcement.
- **Emulator Testing Requirement**: CI and local Android verification must boot a `16 KB` page-size Android 15+ system image and assert `adb shell getconf PAGE_SIZE` prints `16384` before running instrumentation tests.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Tooling Specs)

- Official Android guidance (updated Dec 9, 2026) specifies `NDK r28+` default `2**14` (`16 KB`) ELF alignment, `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` for `NDK r27` or older, `AGP 8.5.1+` ZIP alignment, `zipalign -c -P 16 -v 4 APK_NAME.apk` verification, and the four custom allocator rules (`sysconf(_SC_PAGESIZE)`, dense-first allocation, page-size-multiple slabs, immediate `madvise(MADV_DONTNEED)`/`MADV_FREE` for cached buffers `> 64 KB`) ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- Google Play's `16 KB` page-size release block begins **February 1, 2027**, and `adb shell getconf PAGE_SIZE` must return `16384` on `16 KB` test emulators ([DigitalDTech](https://digitaldtech.com/blog/16-kb-page-size-vpn-apps/), [PrimeTestLab](https://primetestlab.com/blog/google-play-16-kb-page-size-error)).
- `readelf -l` must report `0x4000` (`llvm-objdump` `align 2**14`) for every `LOAD` segment (`0x1000` / `2**12` fails), and separating `readelf -l` from `zipalign -c -P 16` isolates ELF linker failures from ZIP packaging failures ([Dev.to 16 KB Audit Guide](https://dev.to/jadenvo259/android-16-kb-page-size-for-react-native-expo-how-to-check-and-fix-before-february-1-2027-5cmc)).

### Vendor Claims

- Android platform documentation attributes lower app launch times, lower power draw during launch, and faster camera/boot performance to reduced TLB pressure on `16 KB` page-size kernels ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).

### Speculation & Open Engineering Questions

- **Roc Standalone Zig Object Linking**: When Roc emits standalone `.o` files via its Zig backend for Android `arm64`, final `PT_LOAD` alignment depends on the host `lld` linker flags rather than Roc's object emitter; this should be verified in CI on every Roc compiler bump.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Android Mobile Client)**: `id`'s Rust `cdylib` (`UniFFI` + Iroh networking + SQLite/storage) must pass both `readelf -l` (`0x4000`) and `zipalign -c -P 16` before February 1, 2027, using Bionic `std::alloc::System` rather than `jemalloc`.
- **Roc (ROC Arcade Mobile Host)**: Routing `roc_alloc`/`roc_dealloc` through the Rust host's Bionic system allocator avoids custom page-size bugs across all 298 ROC Arcade games on Android `arm64`.
- **Launchpad**: Should codify the dual-stage `readelf -l` + `zipalign -c -P 16 -v 4` check as a reusable CI gate in `developing-today/code` for all Android targets.
- **Super & Fleet**: Mobile companion builds for Super/Fleet inherit the same Launchpad Android CI gate and single-`cdylib` packaging template.

---

## Bidirectional Cross-Links

- [Android 16 KB Page-Size Enforcement: NDK r28, AGP 8.5.1 & Allocator Rules (2026)](android-16kb-page-size-enforcement-ndk-r28-agp-851-and-allocator-rules-2026.md)
- [Android 16 KB ELF Alignment CI Gate for Rust & Roc Apps](android-16kb-elf-alignment-ci-gate-for-rust-and-roc-apps.md)
- [Android 16 KB ELF Page-Size Enforcement & Rust `.so` Release Profiles (2025–2026)](android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md)
- [Roc Zig Compiler & Rust Host ABI Matrix for ROC Arcade](roc-zig-compiler-and-rust-host-abi-matrix-for-roc-arcade.md)

## Primary Citations

- [Android Developers — Support `16 KB` Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [DigitalDTech — `16 KB` Page-Size Compliance & Feb 1, 2027 Play Store Enforcement (Dec 1, 2026)](https://digitaldtech.com/blog/16-kb-page-size-vpn-apps/)
- [PrimeTestLab — Fixing the Google Play `16 KB` Page-Size Error (`adb shell getconf PAGE_SIZE`) (Oct 15, 2026)](https://primetestlab.com/blog/google-play-16-kb-page-size-error)
- [Dev.to — Android `16 KB` Page-Size Verification (`readelf -l` vs. `zipalign -c -P 16`) (Dec 21, 2026)](https://dev.to/jadenvo259/android-16-kb-page-size-for-react-native-expo-how-to-check-and-fix-before-february-1-2027-5cmc)
