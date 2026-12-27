# Android 15+ 16 KB ELF Page-Size Alignment for Native Libraries

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `#20785` (Research Epic)
- **Related Entries:** [`openblas-faer-blas-lapack-simd-abi.md`](../software-tools/openblas-faer-blas-lapack-simd-abi.md), [`zig-build-system-cross-compilation-c-abi.md`](../software-tools/zig-build-system-cross-compilation-c-abi.md), [`rust-faer-pure-rust-linear-algebra.md`](../software-tools/rust-faer-pure-rust-linear-algebra.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-01-21`

## 1. Overview

Starting with **Android 15**, OEMs can boot ARM64 devices with **16 KB memory pages** (replacing the historical 4 KB page size) for reduced TLB pressure and faster app launch. Google Play requires all new apps and updates targeting Android 15+ to support 16 KB page sizes (mandate effective November 1, 2025); apps bundling unaligned native `.so` shared libraries fail to load cleanly or fall back to degraded compatibility mode ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).

## 2. Key Technical Highlights (Initial Extraction)

- **ELF `LOAD` & `GNU_RELRO` Alignment:** Native `.so` libraries built with **Android NDK r28+** default to 16 KB ELF segment alignment; NDK r27 and earlier require explicit linker flags `-Wl,-z,max-page-size=16384` (and `-Wl,-z,common-page-size=16384` or `4096` for 4 KB backward compat).
- **APK/AAB Packaging:** Android Gradle Plugin (AGP) 8.5.1+ handles uncompressed shared-library 16 KB ZIP alignment; verify locally with `zipalign -c -P 16 -v 4 <app>.apk`, `check_elf_alignment.sh`, or APK Analyzer, and test on a 16 KB emulator/device (`adb shell getconf PAGE_SIZE` -> `16384`).
- **Custom Allocator & `PAGE_SIZE` Traps:** Native Rust/Zig/C code must query `sysconf(_SC_PAGESIZE)` / `getpagesize()` rather than hard-coding `4096`, align custom memory pools to 16 KB, and rebuild every third-party prebuilt `.so` inside AARs.

## 3. Open Research Questions for Dedicated Run

- Document exact `RUSTFLAGS` (`-C link-arg=-Wl,-z,max-page-size=16384`) and `cargo-ndk` / `zig cc` configurations for Rust + UniFFI Android libraries.
- Audit third-party native crates (SQLite/libSQL, OpenBLAS, Skia, WebRTC) for hidden 4 KB page-size assumptions or `jemalloc`/`mimalloc` page-size compile flags.
