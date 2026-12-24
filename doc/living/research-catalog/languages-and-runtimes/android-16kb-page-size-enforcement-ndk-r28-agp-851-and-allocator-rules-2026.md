---
slug: android-16kb-page-size-enforcement-ndk-r28-agp-851-and-allocator-rules-2026
title: "Android 16 KB Page-Size Enforcement (Dec 2026 Docs / Feb 1, 2027 Release Block): NDK r28+, AGP 8.5.1+, 2**14 ELF Alignment & Custom Allocator Rules"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - android-16kb-compliance-audit-for-rust-cdylib-and-roc-mobile.md
---

# Android `16 KB` Page-Size Enforcement (Dec 2026 Docs / Feb 1, 2027 Release Block): `NDK r28+`, `AGP 8.5.1+`, `2**14` ELF Alignment & Custom Allocator Rules

## Summary

Google Play's **`16 KB` memory page-size mandate** (targeting API 35+ 64-bit devices, with **release blocks starting Feb 1, 2027**) requires every native `.so` shared library—including Rust `cdylib`s, `UniFFI` bridges, and third-party SDKs—to ship **`2**14` (`16384`-byte) ELF segment alignment** (cleanly backward-compatible with `4 KB` devices) plus `16 KB`-aligned uncompressed ZIP packaging (**`NDK r28+` + `AGP 8.5.1+`**), while Google's **December 9, 2026** guidance adds strict runtime rules for **custom memory allocators**.

## Architecture & Evolution

- **Why `16 KB` Pages**: Fewer page-table entries and TLB misses yield ~`3%` average app launch speedups (up to `30%` in best cases) on modern ARM64 SoCs.
- **Two Independent Compliance Gates**:
  1. **ELF Segment Alignment (`2**14`)**: **`NDK r28+`** compiles `16 KB`-aligned `.so` binaries by default (`NDK r27` and older require `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`). Because `16384` is an exact multiple of `4096`, `16 KB`-aligned binaries work transparently on `4 KB` devices.
  2. **ZIP/AAB Packaging Alignment (`AGP 8.5.1+`)**: **`AGP 8.3`–`8.5`** have a subtle mismatch where local builds look aligned but Play-generated APKs fail on `16 KB` devices—upgrading to **`AGP 8.5.1+`** is mandatory.
- **Four Custom Allocator Rules (Android Developers, Dec 9, 2026)**:
  1. Never hardcode `PAGE_SIZE = 4096` or `< 8 KB` `madvise(MADV_DONTNEED)` release thresholds (a single 16-byte object pins an entire `16 KB` page!); query `sysconf(_SC_PAGESIZE)` dynamically.
  2. Use **dense-first allocation** (fill already-dirty pages before touching empty pages so sparse pages drain to zero and return to the OS).
  3. Align memory pools/slabs to exact runtime page-size multiples.
  4. Immediately `madvise(MADV_DONTNEED)` / `MADV_FREE` cached large buffers (`> 64 KB`) while keeping VA ranges reserved.

## Design Trade-Offs & Failure Modes

- **Third-Party `.so` Trap**: Upgrading your own NDK/AGP _never_ rewrites a precompiled `.so` inside a third-party AAR/SDK; every transitive `.so` must be audited with `zipalign`, APK Analyzer, and `bundletool`.
- **Silent `4 KB` Emulator False Pass**: Always verify `adb shell getconf PAGE_SIZE` returns `16384` before trusting any test run.

## Cross-Platform, Wasm & Android Implications

- Directly impacts any Rust `cargo-ndk` / `UniFFI` / `SDL3` / `Godot` Android app in `developing-today/code`, as well as custom arena allocators in `Roc`/`Zig` native mobile builds.

## Concrete Relevance to `developing-today/code`

- **Android Compliance Gate**: Run **[an Android `16 KB` compliance audit for Rust `cdylib` & `Roc` mobile builds](android-16kb-compliance-audit-for-rust-cdylib-and-roc-mobile.md)** ahead of the Feb 1, 2027 Play release block.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `NDK r28+` default `16 KB` alignment, `NDK r27` linker flags (`-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`), `AGP 8.5.1+` ZIP alignment fix, `adb shell getconf PAGE_SIZE` (`16384`) check, Feb 1, 2027 release block, and Google's 4 custom-allocator rules (Dec 9, 2026) are verified from `developer.android.com/guide/practices/page-sizes` and `primetestlab.com` (Oct 15, 2026).

## Primary Citations

- [Android Developers — Support `16 KB` Page Sizes & Custom Allocator Rules (Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [PrimeTestLab — Fix "App Must Support `16 KB` Memory Page Sizes" (`NDK r28+`, `AGP 8.5.1+`, Feb 1, 2027 Block, Oct 15, 2026)](https://primetestlab.com/blog/google-play-16-kb-page-size-error)
- [Medium (DFS Tech) — Android's `16 KB` Page Size Benchmarks (`3%` avg / `30%` max launch speedup, Aug 26, 2025)](https://medium.com/@dfs.techblog/androids-16-kb-page-size-what-it-means-for-your-app-and-why-you-should-act-now-b0c65cee86d4)
