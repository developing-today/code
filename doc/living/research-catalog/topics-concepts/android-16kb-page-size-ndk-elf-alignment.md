# Android 16 KB Memory Page Sizes, NDK ELF Alignment & Native `.so` Packaging

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Starting with **Android 15**, AOSP supports ARM64 devices configured with **16 KB virtual memory pages** instead of the historical 4 KB Linux default, reducing page-table overhead and TLB misses (yielding faster app launches and lower launch power draw) ([Android Developers: Support 16 KB page sizes](https://developer.android.com/guide/practices/page-sizes), [Android Developers Blog](https://android-developers.googleblog.com/2025/07/transition-to-16-kb-page-sizes-android-apps-games-android-studio.html)). Pure Java/Kotlin apps are largely unaffected, but any app shipping native `.so` libraries (Rust `cdylib`, Zig, C/C++ NDK, game engines, or third-party SDKs) must align ELF `LOAD` segments to `16 KB` (`2**14`) and eliminate hardcoded `4096`-byte page assumptions—with Google Play's updated enforcement guide stating that **starting February 1, 2027**, non-compliant app updates targeting Android 15+ cannot be released ([Android Developers: Support 16 KB page sizes](https://developer.android.com/guide/practices/page-sizes)).

## Verified Build, Packaging & Allocator Requirements

### 1. Toolchain & Linker Alignment

- **NDK r28+ & AGP 8.5.1+**: **Android NDK r28** and higher compile 16 KB-aligned ELF segments by default, and **Android Gradle Plugin (AGP) 8.5.1+** aligns uncompressed shared libraries on 16 KB boundaries during APK/AAB packaging ([Android Developers Blog](https://android-developers.googleblog.com/2025/07/transition-to-16-kb-page-sizes-android-apps-games-android-studio.html)).
- **NDK r27 & Earlier / Custom Rust & Zig Linkers**: Pass explicit linker flags:
  ```text
  -Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384
  ```
  For Rust `aarch64-linux-android` / `x86_64-linux-android` targets using older NDK linkers or custom `RUSTFLAGS`, pass `-C link-arg=-Wl,-z,max-page-size=16384` and verify every emitted `.so` inside `lib/<abi>/` ([Android Developers: Support 16 KB page sizes](https://developer.android.com/guide/practices/page-sizes)).

### 2. Custom Memory Allocator & Pool Pitfalls on 16 KB Kernels

Android's December 2026 guidance highlights four subtle RAM-regression traps for native allocators, game engines, and runtimes (including custom arenas in Rust, Zig, or Roc hosts) ([Android Developers: Support 16 KB page sizes](https://developer.android.com/guide/practices/page-sizes)):

1. **No Hardcoded `4096` or Fixed Byte Release Thresholds**: Never hardcode `PAGE_SIZE = 4096` or fixed byte thresholds (e.g., 8 KB) for `madvise(MADV_DONTNEED)`—a single 16-byte live object pins an entire 16 KB page, preventing reclamation forever. Query `sysconf(_SC_PAGESIZE)` or `getpagesize()` dynamically at runtime.
2. **Dense-First Page Allocation**: Avoid FIFO/round-robin slab allocation that scatters live objects across many partially filled 16 KB pages; pack new allocations into the densest already-dirty page so lightly used pages drain to zero and return to the OS.
3. **16 KB-Aligned Pool Boundaries**: Align memory pools and slab sizes to exact multiples of the runtime page size and re-size small-object multi-page spans so idle slack does not quadruple.
4. **Immediate Physical Reclamation for Cached Large Buffers (`> 64 KB`)**: Keep virtual address ranges reserved for fast reuse, but invoke `madvise(..., MADV_DONTNEED)` or `madvise(..., MADV_FREE)` immediately when returning large buffers to an in-memory cache.

### 3. CI Verification Checklist

1. Boot a 16 KB emulator image (`Google APIs Experimental 16 KB Page Size`) or Pixel 8+ developer-option 16 KB mode and verify `adb shell getconf PAGE_SIZE` prints `16384`.
2. Run `zipalign` 16 KB alignment checks and inspect every `.so` in the APK/AAB (including transitive third-party SDKs) with `readelf -l` to confirm `LOAD` segment `Align` is `0x4000` (`2**14`) ([16 KB Page Size Audit Guide](https://digitaldtech.com/blog/16-kb-page-size-vpn-apps/)).

## Related Catalog Entries

- [Zig Cross-Compilation & `zig cc` Hermetic Toolchains](../software-tools/zig-cross-compilation-abi-hermetic-toolchains.md)
- [ELF Symbol Versioning, `DT_SONAME` & `dlopen` ABI Boundaries (Starter Draft)](../topics-concepts/elf-symbol-versioning-soname-dlopen-abi.md)
- [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## Sources

- [Android Developers — Support 16 KB page sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [Android Developers Blog — Transition to 16 KB page sizes (Jul 10, 2025)](https://android-developers.googleblog.com/2025/07/transition-to-16-kb-page-sizes-android-apps-games-android-studio.html)
- [DigitalDTech — 16 KB Page Size Audit & Play Deadline Check (Dec 1, 2026)](https://digitaldtech.com/blog/16-kb-page-size-vpn-apps/)
