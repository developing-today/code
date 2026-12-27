---
slug: android-16kb-alignment-ci-gate-for-id-and-roc-arcade
title: "Implementing an Android 16 KB ELF/RELRO/zipalign CI Gate for id & ROC Arcade"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md
  - rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md
---

# Implementing an `Android` 16 KB ELF/`RELRO`/`zipalign` CI Gate for `id` & `ROC Arcade`

## 1. Architecture, Scope & Hard Deadline

Google Play's **16 KB memory page-size compatibility requirement** applies to every app targeting Android 15 (API 35+) that ships native shared libraries (`.so`) on 64-bit ABIs (`arm64-v8a`, `x86_64`), with **February 1, 2027** documented as the hard cutoff after which non-compliant app updates cannot be published ([Android Developers — Support 16 KB Page Sizes, Dec 9, 2026](https://developer.android.com/guide/practices/page-sizes), [Google Play 16 KB Requirement Guide, Dec 16, 2026](https://testershq.com/blog/google-play-16kb-page-size-requirement-android-app)). Pure Java/Kotlin apps without native code are exempt, but both **`id`** (Rust/UniFFI networking, SQLite/Turso, crypto) and **`ROC Arcade`** (Rust/Zig/Roc native host or libretro `.so` cores) ship native binaries and therefore require an automated, fail-closed CI gate before release.

## 2. Deterministic Toolchain Pinning (Nix & Cargo/Zig/Gradle)

1. **Pin `Android NDK r28+` in Nix/CI**: `NDK r28+` emits 16 KB (`0x4000`) aligned ELF `PT_LOAD` segments by default and undefines legacy `PAGE_SIZE` macros in 16 KB mode so compile-time 4 KB assumptions fail loudly ([Android Developers](https://developer.android.com/guide/practices/page-sizes), [TestersHQ](https://testershq.com/blog/google-play-16kb-page-size-requirement-android-app)).
2. **Rust (`cargo-ndk` / `.cargo/config.toml`) & Zig Linker Guardrails**: Even on `NDK r28+`, explicitly pass `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` in Rust `RUSTFLAGS` (via `-C link-arg=...`) and Zig `-z max-page-size=16384` so mixed host linkers or older NDK r27 fallbacks never silently emit `2**12` (`4096`) segments.
3. **Pin `AGP 8.5.1+` & Uncompressed `jniLibs`**: `AGP 8.5.1+` aligns uncompressed `.so` files on 16 KB ZIP boundaries automatically (`packagingOptions { jniLibs { useLegacyPackaging = false } }`). Avoid `AGP 8.3–8.5`, where `bundletool` can produce AABs that pass local install yet fail Play Store installation ([TestersHQ](https://testershq.com/blog/google-play-16kb-page-size-requirement-android-app)).

## 3. Five-Stage Fail-Closed CI Gate Specification

Every PR touching native Rust/Zig/C/C++ crates, Gradle dependencies, or Android packaging should run these five checks in order—**do not stop at `check_elf_alignment.sh` alone**, because real Play Store rejections have occurred when `PT_LOAD` passed `2**14` while `PT_GNU_RELRO` end alignment failed ([Stack Overflow #79956363, Jun 2026](https://stackoverflow.com/questions/79956363/google-play-rejects-for-16-kb-page-size-load-segments-are-aligned-but-pt-gn)):

| Gate Stage                                    | Command / Tool                                                                                                                                         | Pass Criterion                                                                                                                    | Failure Mode Caught                                                                                   |
| :-------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| **1. Transitive `.so` Inventory & `PT_LOAD`** | `llvm-objdump -p <lib.so>` (`LOAD` lines) + AOSP `check_elf_alignment.sh` across every `.so` unpacked from the release AAB/APK (`arm64-v8a`, `x86_64`) | Every `LOAD` segment shows `align 2**14` (16 KB) or higher                                                                        | Unpatched third-party prebuilt `.so` (audio, WebRTC, crypto, OpenBLAS) compiled with NDK `<= r26`     |
| **2. `PT_GNU_RELRO` Safety Check**            | `llvm-readelf -l <lib.so>` (automated Python/shell check)                                                                                              | Either no `GNU_RELRO` segment, `(VirtAddr + MemSiz) % 0x4000 == 0`, or no writable data follows in the same `LOAD` segment        | Load-time `SIGSEGV` on 16 KB kernels and Play Store rejection despite passing `PT_LOAD` (`#79956363`) |
| **3. ZIP / AAB Packaging Alignment**          | `zipalign -v -c -P 16 4 <app.apk>` and `bundletool dump config --bundle=<app.aab>`                                                                     | `zipalign` exits `0` (`Verification successful`); `bundletool` reports `PAGE_ALIGNMENT_16K`                                       | Misaligned uncompressed `.so` entries inside APK/AAB archives                                         |
| **4. Static Source Audit (4 KB Assumptions)** | `rg` / lint over Rust, Zig, C/C++ sources for hardcoded `4096`, `PAGE_SIZE`, or fixed `mmap` offsets                                                   | Zero hardcoded 4 KB page constants in allocator/`mmap` paths; uses `sysconf(_SC_PAGESIZE)` / `getpagesize()`                      | Runtime memory corruption or `EINVAL` in `mmap()`/`mprotect()` on 16 KB devices                       |
| **5. 16 KB Emulator Smoke Test**              | Boot Android 15/16 `arm64-v8a` or `x86_64` 16 KB system image; verify `adb shell getconf PAGE_SIZE` == `16384`                                         | App installs cleanly, exercises native FFI + background sync + audio/render loop with zero compatibility-mode warnings or crashes | Subtle runtime allocator/JNI bugs missed by static ELF checks                                         |

## 4. Custom Allocator & Memory-Pool Rules on 16 KB Kernels

Google's December 2026 16 KB guide documents five allocator-level failure modes that directly affect Rust/Zig native libraries (`mimalloc`, `jemalloc`, custom arena/slab pools in `id` and Roc runtimes) ([Android Developers — Support 16 KB Page Sizes, Dec 9, 2026](https://developer.android.com/guide/practices/page-sizes)):

1. **Dynamic Page-Release Thresholds**: Never hardcode byte thresholds (e.g., `< 8 KB` active objects) to trigger `madvise(MADV_DONTNEED)`; on a 16 KB page, a single 16-byte live object pins all 16 KB, so an 8 KB threshold is never met. Scale thresholds dynamically from `sysconf(_SC_PAGESIZE)`.
2. **Dense-First Allocation**: Prefer allocating from the fullest partial slab/page rather than FIFO/round-robin so lightly used 16 KB pages can drain to zero and return to the OS.
3. **16 KB Slab Alignment & Moderate Spans**: Align slab boundaries and size classes to multiples of runtime page size to eliminate tail-page slack.
4. **Immediate `madvise` on Cached Large Buffers (`> 64 KB`)**: Call `madvise(..., MADV_DONTNEED)` or `MADV_FREE` immediately when returning large buffers to an in-memory cache so physical RAM is reclaimed while keeping virtual addresses reserved.
5. **Zero-on-Free for ZRAM**: When zeroing memory for security/initialization, zeroing at `free()` time (while cache-hot) allows partially pinned 16 KB pages to compress down to near-zero in Android ZRAM swap.

## 5. Trade-Offs, Cross-Platform & Wasm Implications

- **Binary Size Overhead**: 16 KB ELF segment padding adds several kilobytes per `.so`. Consolidate multiple small Rust `cdylib` crates in `id` and `ROC Arcade` into a single unified FFI `.so` per app to minimize APK bloat.
- **No Wasm Impact, High Android/ARM64 Alignment**: WebAssembly linear memory uses 64 KiB pages (already a multiple of 16 KB); on Apple Silicon (macOS/iOS, already 16 KB pages) and modern ARM64 Android devices, aligning slabs to `sysconf(_SC_PAGESIZE)` unifies mobile memory tuning across both ecosystems.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: February 1, 2027 Play Store update block for API 35+ 64-bit apps with native code, `NDK r28+` default alignment, `NDK <= r27` `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`, `AGP 8.5.1+` uncompressed `.so` packaging, `zipalign -v -c -P 16 4`, `PAGE_ALIGNMENT_16K`, `getconf PAGE_SIZE == 16384`, and all five custom-allocator rules (`sysconf(_SC_PAGESIZE)`, dense-first, 16 KB spans, immediate `madvise(MADV_DONTNEED)`, zero-on-free for ZRAM) are verified directly from `developer.android.com/guide/practices/page-sizes` (Dec 9, 2026) and `testershq.com` (Dec 16, 2026). Real-world Play rejection on misaligned `PT_GNU_RELRO` despite passing `PT_LOAD` is documented in `stackoverflow.com/questions/79956363`.
- **Speculation / Open Engineering Work**: Exact APK size delta from consolidating `id`'s Rust FFI crates into a single `.so` and CI runtime cost of headless 16 KB emulator tests on GitHub Actions / `Fleet` runners remain to be measured in-repo.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id` Android Client**: Pin `NDK r28+` and `AGP 8.5.1+`, audit transitive SQLite/Turso/crypto/Iroh `.so` artifacts on every build, and verify `mimalloc`/`jemalloc` or Rust's system allocator honors `sysconf(_SC_PAGESIZE)`.
- **`ROC Arcade` (`#28437`)**: Gate any Android native host or compiled Roc/libretro `.so` cores through the 5-stage ELF/`RELRO`/`zipalign`/emulator pipeline well ahead of February 1, 2027.
- **`Fleet` & `Launchpad` CI**: Add a reusable Nix-packaged `android-16kb-gate` check script (wrapping `llvm-objdump`, `llvm-readelf`, `zipalign`, and `bundletool`) to `Fleet` self-hosted Android runners so no unaligned third-party SDK can slip into a release train.
- **`Super`**: Track Play Store 16 KB compliance as a mandatory pre-release checklist item in automated release telemetry.

## 8. Primary Citations

- [Android Developers — Support 16 KB Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [TestersHQ — Google Play 16 KB Page Size Requirement: Check Your App and Fix It (Dec 16, 2026)](https://testershq.com/blog/google-play-16kb-page-size-requirement-android-app)
- [Stack Overflow #79956363 — Play Rejection When `PT_LOAD` Passes but `PT_GNU_RELRO` End Is Misaligned (Jun 2026)](https://stackoverflow.com/questions/79956363/google-play-rejects-for-16-kb-page-size-load-segments-are-aligned-but-pt-gn)
- [Companion Deep Dive — Android 16 KB Page-Size Enforcement (2025–2027)](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
