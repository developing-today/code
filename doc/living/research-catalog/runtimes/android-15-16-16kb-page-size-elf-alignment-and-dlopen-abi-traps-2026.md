---
slug: android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026
title: "Android 15/16 16 KB Page Size Alignment & dlopen ABI Boundaries (2025–2026): -Wl,-z,max-page-size=16384 & APK Zip Alignment"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - android-16kb-page-alignment-ci-gate-for-rust-and-sdl3.md
---

# `Android 15`/`16` `16 KB` Page Size Alignment & `dlopen` ABI Boundaries (2025–2026): `-Wl,-z,max-page-size=16384` & APK Zip Alignment

## Summary

Starting with **`Android 15` and `Android 16`** (`16 KB` kernel page devices), every native shared library (`.so`) loaded via `dlopen`—including Rust `cdylib` crates, `SDL3`, `Skia`, and transitive C/C++ dependencies—must ship **`16 KB`-aligned ELF `LOAD` segments** (`-Wl,-z,max-page-size=16384`) **and** `16 KB` zip-aligned APK packaging, or apps crash immediately at runtime with `UnsatisfiedLinkError: dlopen failed`.

## Architecture & Evolution

- **Why `4 KB` `.so` Binaries Fail on `16 KB` Devices**:
  - Historically, Android NDK toolchains aligned ELF `PT_LOAD` segments to `4096` bytes (`4 KB`). On `16 KB`-page ARM64 kernels, the dynamic linker refuses to `mmap` overlapping/misaligned `LOAD` segments, throwing `UnsatisfiedLinkError` during `dlopen`.
- **Two Required Alignment Layers (`pyjnius 1.8.0` / Android NDK Docs)**:
  1. **ELF `LOAD` Segment Alignment**: Pass `LDFLAGS="-Wl,-z,max-page-size=16384"` (or equivalent Rust `RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"`) when linking every `.so`—explicitly independent of the NDK default.
  2. **APK Zip Alignment & Transitive Libs**: Aligning only your own `.so` is insufficient—the packager must **also** rebuild/align every bundled bootstrap `.so` (`SDL`, `libpython`, `Skia`, etc.) and `16 KB` zip-align the final APK/AAB.

## Design Trade-Offs & Failure Modes

- **Silent Pass on `4 KB` Emulators**: A misaligned `.so` runs fine on legacy `4 KB` devices and CI emulators, only crashing on `16 KB` Android 15/16 hardware or emulators booted with _Developer Options -> Boot with 16KB page size_ (as seen in `react-native-skia#3392`).
- **Transitive Dependency Drift**: Prebuilt third-party `.aar`/`.so` dependencies (audio, crypto, BLAS, graphics) silently break `16 KB` compliance if even a single transitive `.so` stays `4 KB`-aligned.

## Cross-Platform, Wasm & Android Implications

- Direct impact on every Android build in `developing-today/code` (Rust `cdylib`s for `id`, `SDL3`/`wgpu` shells for `#28437` ROC Arcade, and JNI bridges).

## Concrete Relevance to `developing-today/code`

- **Android CI Gate**: Implement an **[`Android 15`/`16` `16 KB` ELF `LOAD` alignment CI gate for Rust `cdylib` & `SDL3` APKs](android-16kb-page-alignment-ci-gate-for-rust-and-sdl3.md)** using `llvm-readelf -l` / `zipalign -c` before any APK ships.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Android 15/16 `16 KB`-aligned `LOAD` segment requirement, `LDFLAGS="-Wl,-z,max-page-size=16384"` flag, requirement to align both transitive bootstrap `.so` files and APK zip alignment, and `UnsatisfiedLinkError: dlopen failed` reproduction under Android 15+ _Boot with 16KB page size_ are verified from `pyjnius 1.8.0` docs and `Shopify/react-native-skia#3392`.

## Primary Citations

- [PyJNIus `1.8.0` Docs — Android `16 KB` Page Alignment (`-Wl,-z,max-page-size=16384` & APK Zip-Align)](https://pyjnius.readthedocs.io/en/latest/android-wheel.html)
- [GitHub — `Shopify/react-native-skia#3392` (`UnsatisfiedLinkError: dlopen failed` on Android 15+ `16 KB` Page Size)](https://github.com/Shopify/react-native-skia/issues/3392)
