---
slug: android-16kb-page-alignment-ci-gate-for-rust-and-sdl3
title: "Adding an Android 15/16 16 KB ELF LOAD Alignment CI Gate for Rust cdylib & SDL3 APKs"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-02-01"
related_items:
  - android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026.md
  - ../languages-apps-runtimes/android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md
  - ../languages-apps-runtimes/gradle-992-and-agp-941-migration-checklist-for-id-android-2026.md
---

# Adding an `Android 15`/`16` `16 KB` ELF `LOAD` Alignment CI Gate for Rust `cdylib` & `SDL3` APKs

- **Revision**: `r2` (deep dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Android 15 and Android 16 devices configured with **16 KB kernel memory pages** refuse to `mmap` native shared libraries (`.so`) whose ELF `PT_LOAD` segments remain aligned to legacy `4 KB` (`0x1000`) boundaries, crashing immediately at runtime with `UnsatisfiedLinkError: dlopen failed` ([Android Developers — 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes), [Shopify/react-native-skia#3392](https://github.com/Shopify/react-native-skia/issues/3392)). Because misaligned `.so` binaries pass silently on standard `4 KB` emulators and older phones—and because a **single** misaligned transitive `.so` inside an `.aar` or `SDL3` build breaks the entire APK/AAB—`developing-today/code` needs a deterministic, headless **CI gate** that inspects every packaged `.so` and the final ZIP layout before any Android artifact is published.

This design specifies a two-layer CI verification gate (`llvm-readelf -l` + `zipalign -c -v -P 16 4`) plus the exact toolchain wiring needed to keep **Rust `cdylib` (`cargo-ndk`)**, **`SDL3` CMake**, and transitive native dependencies uniformly aligned to `16 KB` (`0x4000`).

## 2. Architecture & Two-Layer Verification Contract

A complete 16 KB CI gate must validate **two independent layers** on the final assembled APK/AAB (never just intermediate build directories):

| Layer                                       | What Breaks If Misaligned                                                                                       | Authoritative CI Check                                                                                                       | Pass Criterion                                                                                                                    |
| :------------------------------------------ | :-------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------- |
| **1. ELF `PT_LOAD` Segment Alignment**      | Dynamic linker (`dlopen`) fails to `mmap` overlapping `LOAD` segments on 16 KB kernels (`UnsatisfiedLinkError`) | `llvm-readelf -lW <lib.so>` (or Android's `check_elf_alignment.sh`) on **every** `lib/<abi>/*.so` extracted from the APK/AAB | Every `LOAD` program header reports `Align >= 0x4000` (`16384` or `0x10000`) for `arm64-v8a` and `x86_64`                         |
| **2. APK / AAB Uncompressed ZIP Alignment** | Android cannot `mmap` uncompressed `.so` files directly from the APK on 16 KB pages                             | `zipalign -c -v -P 16 4 <app-release.apk>` (Build Tools `>= 35.0.0`, `36.0.0` default in AGP 9.4)                            | Exit code `0` (`Verification succesful`) confirming 16 KB page alignment for `.so` entries and 4-byte alignment for other entries |

### Reference Headless CI Gate Script Logic

1. Unzip all `lib/arm64-v8a/*.so` and `lib/x86_64/*.so` from the built APK/AAB into a temporary directory (failing immediately if zero `.so` files are found in an expected native build).
2. Iterate over every extracted `.so` (covering Rust `cdylib`, `libSDL3.so`, `libc++_shared.so`, and all transitive `.aar` native libs) and parse `llvm-readelf -lW "$so"` for `LOAD` rows; fail the job with the offending `.so` filename and `Align` value if any `LOAD` alignment is `< 16384` (`0x4000`).
3. Run `zipalign -c -v -P 16 4 "$APK"` (for APKs) and fail on non-zero exit.
4. Optionally run an Android 15/16 emulator smoke test booted with a `16 KB` system image on nightly/release branches to catch runtime `PAGE_SIZE` assumptions (e.g., hardcoded `4096` constants) that ELF header checks alone cannot detect.

## 3. Toolchain Configuration: Rust `cdylib` (`cargo-ndk`) & `SDL3`

### 3.1 Rust `cdylib` (`cargo-ndk`) Alignment & the `RUSTFLAGS` Override Trap

- **NDK Default vs. Explicit Flag**: Android NDK `r28+` (`28.2.13676358` default in AGP `9.4.0`, or `r30`) aligns ELF segments to 16 KB by default, whereas NDK `r27` and earlier default to 4 KB ([AGP 9.4.0 Release Notes](https://developer.android.com/build/releases/agp-9-4-0-release-notes), [xn-ptts/android/build.sh](https://github.com/gradium-ai/xn-ptts/blob/main/android/build.sh)). Always pass `-Wl,-z,max-page-size=16384` explicitly so alignment never regresses if a developer or CI image uses an older NDK.
- **Canonical `.cargo/config.toml`**:
  ```toml
  [target.'cfg(target_os = "android")']
  rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]
  ```
- **Critical CI Footgun (`RUSTFLAGS` Precedence)**: Setting the `RUSTFLAGS` environment variable in CI **completely replaces** `rustflags` from `.cargo/config.toml` rather than appending to it ([Azul Mobile Deployment Guide](https://azul.rs/ui/guide/deploying/mobile)). CI scripts that inject extra flags (e.g., `-C strip=symbols` or `-C target-cpu=generic`) must either:
  1. Unset `RUSTFLAGS` and `CARGO_ENCODED_RUSTFLAGS` before invoking `cargo ndk`, OR
  2. Export target-scoped `CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS` / `CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS` that explicitly include `-C link-arg=-Wl,-z,max-page-size=16384` ([xn-ptts/android/build.sh](https://github.com/gradium-ai/xn-ptts/blob/main/android/build.sh)).
- **Stale `jniLibs` Cache Trap**: `cargo-ndk` can skip copying when an older artifact already exists with a newer mtime, leaving stale 4 KB `.so` files in `jniLibs/` across flag changes. Clean the output directory (`rm -rf build/rustJniLibs`) before release builds ([xn-ptts/android/build.sh](https://github.com/gradium-ai/xn-ptts/blob/main/android/build.sh)).

### 3.2 `SDL3` CMake & Transitive Native Dependencies

- **`SDL3` CMake Builds**: Pin Android NDK `>= r28` (`r29`/`r30`) in Gradle (`android.ndkVersion`) and pass `-DCMAKE_SHARED_LINKER_FLAGS="-Wl,-z,max-page-size=16384"` in `externalNativeBuild.cmake.arguments` so `libSDL3.so` and any bundled C/C++ shims emit `0x4000`-aligned `PT_LOAD` segments uniformly.
- **Transitive `.aar` / Prebuilt `.so` Audit**: As documented in PyJNIus `1.8.0` and `react-native-skia#3392`, aligning only your own crate or `libSDL3.so` is insufficient—prebuilt `.so` files pulled in via Gradle `.aar` dependencies (audio, crypto, image codecs, graphics) must also be inspected at the final APK/AAB boundary ([PyJNIus 1.8.0 Docs](https://pyjnius.readthedocs.io/en/latest/android-wheel.html)).

## 4. Failure Modes, Trade-Offs & Performance

| Failure Mode                                                 | Why It Slips Past Standard CI                                                                     | Gate Coverage & Mitigation                                                                           |
| :----------------------------------------------------------- | :------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------- |
| **`RUSTFLAGS` Env Var Silently Drops `max-page-size=16384`** | CI sets `RUSTFLAGS="-D warnings"` or strip flags, overriding `.cargo/config.toml`                 | `llvm-readelf -lW` fails immediately on `Align 0x1000`; standardize on `CARGO_TARGET_*_RUSTFLAGS`    |
| **Transitive Prebuilt `.aar` Ships 4 KB `.so`**              | App's own Rust + SDL3 libs are 16 KB aligned, but a third-party SDK isn't                         | Gate inspects **every** `.so` extracted from the final APK/AAB, not just first-party build outputs   |
| **Unaligned APK ZIP Entry Offset**                           | ELF `PT_LOAD` is `0x4000`, but `zipalign` ran with legacy 4 KB alignment or pre-35 Build Tools    | `zipalign -c -v -P 16 4` catches non-16 KB ZIP offsets; pin Build Tools `>= 36.0.0`                  |
| **Runtime Hardcoded `4096` Page-Size Assumption**            | Passes ELF + ZIP static gates, crashes or corrupts memory on 16 KB hardware                       | Pair static gate with `sysconf(_SC_PAGESIZE)` code audit and 16 KB emulator smoke test               |
| **Minor Binary Size Growth**                                 | Raising `PT_LOAD` alignment from `4 KB` to `16 KB` adds up to `~12 KB` padding per `LOAD` segment | Negligible overhead vs. mandatory Google Play compliance; offset via R8 full mode + symbol stripping |

## 5. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a` & `x86_64`)**: Primary enforcement target. Both 64-bit ABIs must pass the `0x4000` ELF gate; 32-bit `armeabi-v7a` is unaffected by 64-bit 16 KB kernels but should not block 64-bit checks.
- **Linux / macOS / Windows Desktop**: `-Wl,-z,max-page-size=16384` is scoped strictly to `[target.'cfg(target_os = "android")']` and Android CMake toolchains so desktop ELF/Mach-O/PE binaries are untouched.
- **WebAssembly (`wasm32`)**: Wasm linear memory uses fixed `64 KiB` pages (`65536` bytes) natively and is unaffected by Android ELF `PT_LOAD` alignment.

## 6. Evidence Classification

### Verified Facts

- Android 15/16 16 KB page-size devices require 16 KB-aligned ELF `PT_LOAD` segments (`0x4000` / `16384`) and 16 KB ZIP alignment (`zipalign -c -v -P 16 4`); Android Developers documents `check_elf_alignment.sh` and `zipalign` verification ([Android Developers — 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- Misaligned `.so` binaries pass on 4 KB devices/emulators but fail with `UnsatisfiedLinkError: dlopen failed` on 16 KB devices and emulators booted with _Boot with 16KB page size_ ([Shopify/react-native-skia#3392](https://github.com/Shopify/react-native-skia/issues/3392), [PyJNIus 1.8.0 Docs](https://pyjnius.readthedocs.io/en/latest/android-wheel.html)).
- Setting `RUSTFLAGS` in the environment replaces `.cargo/config.toml` `rustflags` rather than merging them, requiring either target-specific `CARGO_TARGET_*_RUSTFLAGS` or unsetting `RUSTFLAGS` ([Azul Mobile Deployment Guide](https://azul.rs/ui/guide/deploying/mobile)).
- AGP `9.4.0` defaults to Build Tools `36.0.0` and NDK `28.2.13676358` ([AGP 9.4.0 Release Notes](https://developer.android.com/build/releases/agp-9-4-0-release-notes)).

### Vendor / Community Claims

- Community `cargo-ndk` integration guides report that cleaning `jniLibs/` before release builds avoids stale cached `.so` files when linker flags change ([xn-ptts/android/build.sh](https://github.com/gradium-ai/xn-ptts/blob/main/android/build.sh), [Medium — Rust in Android with cargo-ndk](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)).

### Speculation & Open Prototype Questions

- Exact APK size delta across `id-android` and ROC Arcade `SDL3` APKs after enforcing `0x4000` alignment on all transitive `.so` libraries has not yet been measured in our CI pipeline.

## 7. Relevance to `developing-today/code`

- **`id` (`id-android`)**: Wire the `llvm-readelf -lW` + `zipalign -c -v -P 16 4` gate into every Android PR check so Rust `cdylib` (`cargo-ndk`) and JNI dependencies can never regress to 4 KB alignment via `RUSTFLAGS` drift.
- **Roc & ROC Arcade (`#28437`)**: Every Android `SDL3`/`wgpu` arcade host APK must pass the same gate across `libSDL3.so`, the Roc native host `.so`, and any audio/graphics transitive `.so` libraries.
- **Launchpad**: Enforce the gate as a required release-lane check before signing or uploading Android builds to Play Console ahead of the February 1, 2027 enforcement milestone.
- **Fleet & Super**: Run the static ELF + ZIP gate cheaply on Linux Fleet CI runners (no Android emulator required for PR checks; reserve 16 KB emulator boot tests for nightly/release lanes), and expose a single `just check-android-16kb` command for Super local dev verification.

## 8. Primary Citations & Related Research

- [Android Developers — Support 16 KB Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [PyJNIus `1.8.0` Docs — Android `16 KB` Page Alignment (`-Wl,-z,max-page-size=16384` & APK Zip-Align)](https://pyjnius.readthedocs.io/en/latest/android-wheel.html)
- [GitHub — `Shopify/react-native-skia#3392` (`UnsatisfiedLinkError: dlopen failed` on 16 KB Page Size)](https://github.com/Shopify/react-native-skia/issues/3392)
- [Azul Mobile Deployment Guide — Rust `16 KiB` Alignment & `RUSTFLAGS` Precedence](https://azul.rs/ui/guide/deploying/mobile)
- [Android Gradle Plugin `9.4.0` Release Notes (Default NDK `28.2.13676358` & Build Tools `36.0.0`)](https://developer.android.com/build/releases/agp-9-4-0-release-notes)
- Parent deep dive: [Android 15/16 16 KB Page Size Alignment & `dlopen` ABI Boundaries](./android-15-16-16kb-page-size-elf-alignment-and-dlopen-abi-traps-2026.md)
- Companion Gradle checklist: [Gradle `9.9.2`–`9.9.4` & AGP `9.4.1` Migration Checklist for `id-android`](../languages-apps-runtimes/gradle-992-and-agp-941-migration-checklist-for-id-android-2026.md)
