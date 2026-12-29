# Android NDK `r28`–`r29` & `cargo-ndk v4.1.2` (`2025`–`2026`): Feb 1, 2027 16 KB Deadline, Custom Allocator ZRAM Rules & Rust `jniLibs` Tooling

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b050`)
- **Status**: `r2` (Deep Research Complete — extends `android-16kb-page-size-enforcement`)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Android 16 KB Page Size Enforcement (Prior Baseline)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Android 16 KB Alignment CI Gate for `id` and ROC Arcade](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)
  - [Gradle 9.9.2 & AGP 9.4.1 Migration Checklist](./gradle-992-and-agp-941-migration-checklist-for-id-android-2026.md)
  - [Starter: NDK `r29`, `cargo-ndk 4.1.2` & 16 KB ZRAM Allocator Audit for `id` Android](./starter-ndk-r29-cargo-ndk-412-and-16kb-zram-allocator-audit-for-id-android-2026.md)

## 1. Executive Summary

By late 2026, Android's native toolchain has consolidated around **Android NDK `r29`** (`29.0.14206865`, released October 2025 alongside `r27d` LTS, with `r28` no longer offered as a primary download) ([NDK Revision History](https://developer.android.com/ndk/downloads/revision_history), [O3DE #19294](https://github.com/o3de/o3de/issues/19294)). Two December 2026 updates directly affect Rust/Zig Android apps like `id` and ROC Arcade:

1. **Hard Play Store Enforcement Date**: Official [Android Developers 16 KB guidance](https://developer.android.com/guide/practices/page-sizes) (updated December 9, 2026) states that **starting February 1, 2027, app updates without 16 KB page-size support will be blocked from release**.
2. **Custom Memory-Pool & ZRAM Rules**: Beyond ELF `PT_LOAD` alignment (default in NDK `r28+`), Google published five concrete runtime rules for custom allocators and memory pools on 16 KB devices—most notably **dense-first slab allocation**, immediate `madvise(MADV_DONTNEED)` on cached >64 KB buffers, and **zeroing on `free()`** so partially pinned 16 KB pages compress cleanly in ZRAM.

## 2. Android NDK `r28` → `r29` Toolchain Changes

Verified from [android/ndk Releases](https://github.com/android/ndk/releases) and [NDK Revision History](https://developer.android.com/ndk/downloads/revision_history):

- **16 KB Default Alignment (`r28+`)**: NDK `r28` (Feb 2025) and `r29` (Oct 2025) compile shared libraries (`.so`) 16 KB-aligned by default.
- **LLVM & Codegen (`r29` / point updates)**: Updated LLVM to `clang-r574158c` (fixing LTO + nested exception handler segfaults `#2073`, ARM `-O3` hangs `#2215`, AArch64 defaulted `operator==` crashes `#2226`, and LLDB failing on the last `.so` entry in an APK `#2234`), improved ARM dot-product codegen, and bumped max NDK sysroot API to **API 37**.
- **Debugging & Profiling Hygiene**: `ndk-stack` now resolves symbols by ELF build ID even when filenames differ or are absent, and accepts `native-debug-symbols.zip` directly via `--sym` (`#2078`). `simpleperf` dropped its Tk-Inter dependency in non-GUI mode (`#2135`) and fixed invalid report data (`#2146`). `llvm-lipo` (macOS-only) was removed (`#2109`).

## 3. The Five 16 KB Custom Allocator & Memory-Pool Rules (Dec 2026)

Per [Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes):

1. **Never Hard-Code Byte Release Thresholds**: Scale `madvise(MADV_DONTNEED)` thresholds dynamically via `sysconf(_SC_PAGESIZE)` (an 8 KB threshold can never trigger on a 16 KB page holding a single 16-byte object).
2. **Dense-First Slab Allocation**: Allocate from the fullest active 16 KB page first instead of FIFO/round-robin, letting lightly used pages drain to zero so the kernel can reclaim them.
3. **16 KB Pool & Size-Class Alignment**: Align slabs/pools to exact multiples of runtime page size and trim oversized multi-page spans for small objects.
4. **Immediate Physical Reclamation on Cached Large Buffers (>64 KB)**: Keep virtual address ranges reserved for fast reuse, but call `madvise(..., MADV_DONTNEED)` or `MADV_FREE` immediately when returning a buffer to the cache.
5. **Zero on `free()` for ZRAM Compression**: Because Android swaps background apps to ZRAM and stale pointers/strings on partially pinned 16 KB pages compress poorly, zeroing freed slots while they are still CPU-cache-hot drastically shrinks ZRAM footprint.

## 4. Rust Android Tooling: `cargo-ndk v4.1.2` & Gradle Integration

- **`cargo-ndk`** ([`bbqsrc/cargo-ndk`](https://github.com/bbqsrc/cargo-ndk), `v4.1.2` observed in Dec 2026 [F-Droid build logs](https://monitor.f-droid.org/builds/log/rs.ruffle/2612073)):
  - Maps Android ABI names (`-t arm64-v8a`, `-t armeabi-v7a`) directly to Rust triples and writes `.so` outputs into standard `jniLibs/<abi>/` layouts (`-o ./jniLibs`).
  - Auto-detects the newest installed NDK (overridable via `ANDROID_NDK_HOME` or `CARGO_NDK_PLATFORM` / `CARGO_NDK_TARGET` / `CARGO_NDK_OUTPUT_PATH`).
  - Ships `cargo ndk-test` (pushes and executes Rust unit tests over `adb`), `cargo ndk-env --json` (exports NDK env vars cleanly for `rust-analyzer`), and `--link-builtins` when compiler builtins are missing.
- **One-Click Gradle Integration**: Registering a Gradle `Exec` task invoking `cargo ndk` into `app/build/rustJniLibs/<variant>/` (building only the active debug ABI locally and all ABIs on release, per [Nov 2026 Rust-in-Android Gradle pattern](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)) eliminates manual `.so` copy drift and guarantees 16 KB compliance under NDK `r29`.
- **Emerging Alternative**: [`rndk 0.25.1`](https://lib.rs/crates/rndk) (Nov 2, 2026, Rust 2024) powers `cargo-rapk` for pure-Rust APK cross-compilation/packaging workflows.

## 5. Failure Modes & Verification Traps

- **APK Analyzer False Negatives**: Android Studio 2025.1.2 (Narwhal) had a bug where APK Analyzer missed unaligned AAB libraries that Play Console later rejected ([ProAndroidDev](https://proandroiddev.com/androids-16-kb-page-size-requirement-what-it-is-and-how-to-prepare-2d8b72bbcc3e)); always verify ELF `PT_LOAD` alignment with `readelf`/`llvm-readobj` in CI and check Play Console's App Bundle Explorer (`Memory page size: Supports 16 KB`).
- **Duplicate `.so` Packaging Errors**: Leaving stale hand-copied `src/main/jniLibs/` alongside generated `build/rustJniLibs/` triggers Gradle duplicate-file failures.

## 6. Concrete Relevance to `developing-today/code`

- **`id` Android & ROC Arcade**: Pin NDK `r29` + `cargo-ndk 4.1.2` well ahead of the **February 1, 2027** Play Store cutoff, verify all vendored C/Rust `.so` files (and any custom Rust/Zig arena allocators) against the 5 Dec 2026 16 KB memory-pool rules, and wire `cargo ndk-test` into Android emulator CI.
