---
slug: android-16kb-page-size-ndk-rust-zig-elf-alignment-2026
title: "Android 16 KB Page Size Enforcement (2025–2026): ELF LOAD Alignment, NDK r27+, cargo-ndk & Native .so Audits"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - android-16kb-alignment-ci-check-for-id-mobile.md
  - ../crosscutting/latency-ladder.md
---

# Android `16 KB` Page Size Enforcement (2025–2026): ELF `LOAD` Alignment, `NDK r27+`, `cargo-ndk` & Native `.so` Audits

## Summary

Newer Android devices (targeting **Android 15+**) use **`16 KB` memory pages** instead of legacy `4 KB` pages for improved memory/energy efficiency, and **Google Play enforces `16 KB` ELF segment alignment** for all native `.so` libraries (Rust, Zig, C/C++, Go). Unaligned native libraries fail to load on 16 KB devices and trigger Play Console rejections—making **NDK r27+**, explicit linker flags, and automated APK/ELF alignment checks mandatory.

## Architecture & Evolution

- **Why `16 KB` Alignment Matters at the ABI/DLL Boundary**:
  - Pure Java/Kotlin apps without native code are unaffected; any APK/AAB containing `.so` shared libraries (including transitive dependencies!) must align ELF `PT_LOAD` segments to a multiple of **16 KB** (e.g., `-Wl,-z,max-page-size=16384` or `65536`, which Go already defaults to on Android/ARM).
- **Modern Rust-in-Android Workflow (`cargo-ndk` + Gradle, Nov 2026)**:
  - Wire Gradle tasks to invoke `cargo-ndk` automatically inside `rust/`: compile **only the connected device's debug ABI** locally for fast iteration, and build **all release ABIs with 16 KB alignment** on GitHub Actions CI.
  - Upgrade to **NDK r27+** and verify every packaged `.so` (including transitive C/Rust/Kotlin-native deps) using **Android Studio's APK Analyzer (`Build -> Analyze APK`)**, which flags non-16 KB-aligned shared objects before upload.

## Design Trade-Offs & Failure Modes

- **Transitive Dependency Trap**: Even if your own Rust/Zig crate uses NDK r27+ and `-Wl,-z,max-page-size=16384`, a single outdated prebuilt `.so` from a third-party SDK breaks 16 KB device compatibility and Play Console validation.
- **Hardcoded `4096` Page Assumptions**: Native allocators or `mmap` code assuming `PAGE_SIZE == 4096` instead of querying `sysconf(_SC_PAGESIZE)` will fail subtly at runtime on 16 KB kernels.

## Cross-Platform, Wasm & Android Implications

- Directly governs every Rust, Zig, and C/C++ shared library shipped into Android APKs/AABs (`arm64-v8a`, `x86_64` emulators).

## Concrete Relevance to `developing-today/code`

- **Mobile CI Guardrail (`id`, `launchpad`, Android apps)**: Implement an automated **[`16 KB` ELF alignment CI check (`readelf -l` / `cargo-ndk`)](android-16kb-alignment-ci-check-for-id-mobile.md)** so every native `.so` in our Android builds is verified before release.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Google Play `16 KB` page size requirement for native `.so` libraries targeting Android 15+, NDK r27+ baseline, Go's 64 KB default / `-Wl,-z,max-page-size=65536` flag, `cargo-ndk` + Gradle single-ABI debug / multi-ABI release workflow, and Android Studio `Build -> Analyze APK` compliance inspection are verified from `medium.com/@ali.alacan` (Nov 9, 2026) and `r/androiddev` developer guidance referencing `developer.android.com/guide/practices/page-sizes`.

## Primary Citations

- [Medium (Ali Alacan) — Rust in Android, Part 2: `cargo-ndk`, Gradle & `16 KB` Page Sizes (Nov 9, 2026)](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)
- [Android Developer Community Guide — `16 KB` Page Sizes, `NDK r27`, Linker Flags & APK Analyzer (referencing `developer.android.com/guide/practices/page-sizes`)](https://www.reddit.com/r/androiddev/comments/1meqoy4/what_do_i_need_to_know_as_a_dev_about_this_16_kb/)
