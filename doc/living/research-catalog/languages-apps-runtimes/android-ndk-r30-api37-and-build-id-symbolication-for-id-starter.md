# Android NDK r30 (API 37) & Build-ID Crash Symbolication for `id` Android

- **Slug**: `android-ndk-r30-api37-and-build-id-symbolication-for-id-starter`
- **Category**: Android Toolchains & Crash Triage
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (promoted deep research & upgrade guide; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [Android NDK r29 → r30 (API 37) & r31 Beta 1: `clang-r574158c`, Build-ID `ndk-stack` & LLDB APK Fixes (Late 2026 Refresh)](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
  - [Android NDK r28–r29 & `cargo-ndk 4.12` (Feb 2027 16 KB Enforcement & ZRAM Rules)](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [Pre-Feb-2027 Android 16 KB Allocator & ZRAM Verification Checklist for `id` & ROC Arcade](./android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter.md)

## 1. Executive Summary

Upgrading `id` Android and ROC Arcade Android CI toolchains to **`Android NDK r30`** (released **September 8, 2026**, shipping **`clang-r574158c`** and raising max sysroot support to **API 37**) closes four high-impact native compilation and debugging hazards—while preserving **NDK `r28+` default 16 KB ELF alignment** ahead of the February 1, 2027 Play Store gate and **NDK `r29+` ELF Build-ID `ndk-stack` symbolication** ([Android NDK Releases](https://github.com/android/ndk/releases), [NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29), [Android Developers Page Sizes](https://developer.android.com/guide/practices/page-sizes)).

Although **`NDK r31 Beta 1`** landed in early December 2026, **`NDK r30`** is the recommended production pin for late-2026 / early-2027 builds because it is stable, fixes LTO exception segfaults (`Issue 2073`) and last-entry APK `.so` LLDB failures (`Issue 2234`), and pairs cleanly with `cargo-ndk` and Play Console `native-debug-symbols.zip` pipelines.

## 2. Why `NDK r30` (`clang-r574158c`, API 37) Over `r28` / `r29` / `r31 Beta 1`

| Version              | Release Date & Compiler        | Critical Fixes & Operational Impact                                                                                                                                                                                                                                                                                                                                                                       | Recommendation for `id` / ROC Arcade                                           |
| :------------------- | :----------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **`NDK r28`**        | 2025                           | Default 16 KB ELF `PT_LOAD` alignment; lacks `r29+` build-ID `ndk-stack` zip support and `r30` LTO/LLDB fixes                                                                                                                                                                                                                                                                                             | Retire in favor of `r30`                                                       |
| **`NDK r29`**        | Oct 6, 2025 (`clang-r563880c`) | Added ELF build-ID lookup + `--sym native-debug-symbols.zip` in `ndk-stack` (`Issue 2078`), removed `llvm-lipo` (`Issue 2109`), dropped `simpleperf` Tkinter in CLI mode (`Issue 2135`)                                                                                                                                                                                                                   | Superseded by `r30`                                                            |
| **`NDK r30`**        | Sep 8, 2026 (`clang-r574158c`) | Max sysroot **API 37**; fixed **LTO + nested exception segfault (`Issue 2073`)**, **`-O3` ARM hang (`Issue 2215`)**, AArch64 defaulted-equality crash (`Issue 2226`), pointer/ref miscompile (`Issue 2225`), **LLDB failing on last `.so` entry in APK (`Issue 2234`)**, `ndk-stack` invalid UTF-8 tolerance (`Issue 1993`), `simpleperf` Android 10 fix (`Issue 2198`), improved ARM dot-product codegen | **Recommended stable CI pin**                                                  |
| **`NDK r31 Beta 1`** | Early Dec 2026                 | First beta of the 2027 NDK cycle                                                                                                                                                                                                                                                                                                                                                                          | Track in canary/experimental lane only; do not pin production releases on beta |

## 3. Build-ID Symbolication Pipeline (`ndk-stack` + Play Console)

Since `NDK r29` (`Issue 2078`), `ndk-stack` resolves symbols using the **ELF GNU Build ID** (`.note.gnu.build-id`) even when filenames are stripped, renamed, or missing from the crash trace, and reads Play Console **`native-debug-symbols.zip`** archives directly (`ndk-stack --sym native-debug-symbols.zip -dump crash.txt`) ([NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29), [Android NDK Releases](https://github.com/android/ndk/releases)).

### Mandatory CI Verification Steps for Rust (`cargo-ndk`) & Zig (`zig cc`)

1. **Preserve `.note.gnu.build-id` in Every `.so`**: While NDK Clang passes `--build-id` by default, custom Rust/Zig linker invocations can inadvertently strip or omit build IDs. Pass `-C link-arg=-Wl,--build-id=sha1` (or `fast`) in Cargo's Android target config and verify with:
   ```bash
   llvm-readelf -n target/aarch64-linux-android/release/libid_android.so | grep "Build ID"
   ```
2. **Keep Unstripped Symbols Before Packaging**: Archive unstripped `.so` binaries (built with `debug = "line-tables-only"` or `debug = 1` + `strip = "none"` in the unstripped artifact dir) into `native-debug-symbols.zip` mirroring the `arm64-v8a/` / `x86_64/` ABI layout before Gradle strips the APK/AAB `jniLibs/`.
3. **Smoke-Test Headless Symbolication**: Feed a synthetic tombstones/logcat crash trace containing only the stripped `.so` Build ID + PC offset into `ndk-stack --sym native-debug-symbols.zip` in CI and assert that file + line numbers resolve cleanly (benefiting from `Issue 1993`'s invalid-UTF-8 tolerance in `ndk-stack`).

## 4. LTO & Last-Entry APK LLDB Verification (`Issue 2073` & `Issue 2234`)

- **LTO Exception Safety (`Issue 2073`)**: Native libraries compiled with ThinLTO/Full LTO and C++ exceptions (e.g., C++ JNI bridges, game physics engines, or C++ crypto/storage deps) suffered runtime segfaults on nested exception handlers prior to `NDK r30` ([Android NDK Releases](https://github.com/android/ndk/releases)). After bumping to `r30`, run an instrumented on-device/AVD test exercising C++ exception unwind across an LTO-compiled `.so` boundary.
- **Last-Entry APK `.so` Debugging (`Issue 2234`)**: Prior to `r30`, LLDB failed to read symbols for a shared library when it happened to be the **final zip entry** in an uncompressed APK—a maddeningly non-deterministic failure depending on zip entry ordering ([Android NDK Releases](https://github.com/android/ndk/releases)). Confirm `r30`'s LLDB attaches and resolves breakpoints cleanly on `libid_android.so` even when placed last in the APK zip directory.
- **ARM `-O3` Hang & Miscompile Guard (`Issue 2215`, `Issue 2225`, `Issue 2226`)**: Upgrading to `clang-r574158c` eliminates known `-O3` ARM compilation hangs and AArch64 codegen bugs without forcing `-O2` workarounds.

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: `NDK r29` (Oct 6, 2025, `clang-r563880c`), `NDK r30` (Sep 8, 2026, `clang-r574158c`, max API 37), `NDK r31 Beta 1` (early Dec 2026), and exact fixed issue numbers (`1993`, `2073`, `2078`, `2109`, `2135`, `2198`, `2215`, `2225`, `2226`, `2234`) verified from upstream NDK release notes and changelogs ([Android NDK Releases](https://github.com/android/ndk/releases), [NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29)).
- **Vendor Claims**: NDK r30 release notes highlight improved ARM dot-product codegen in `clang-r574158c` ([Android NDK Releases](https://github.com/android/ndk/releases)).
- **Speculation / Pending Repo Verification**: Confirming that our exact `cargo-ndk` + Nix flake `ANDROID_NDK_HOME` pin upgrades cleanly to `NDK r30` without breaking any C/C++ vendored crate builds (such as BoringSSL or SQLite) and verifying `ndk-stack --sym native-debug-symbols.zip` end-to-end on our `id` Android CI pipeline remain to be executed in CI.

## 6. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a`, `x86_64`)**: Directly governs native toolchain stability, API 37 sysroot access, 16 KB page-size compliance, and headless crash triage for `id` and ROC Arcade Android builds.
- **Desktop / Wasm**: NDK r30 is Android-specific; however, standardizing on `Build ID` + `line-tables-only` symbol archives aligns Android crash triage with Linux `Fleet` `perf`/minidump workflows.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`id` Android**: Pin **`NDK r30`** (`clang-r574158c`) in Nix/CI, enforce `-Wl,--build-id` on Rust/Zig `.so` targets, and archive `native-debug-symbols.zip` on every release build so Play Console and user-submitted crash dumps symbolicate headlessly via `ndk-stack`.
- **Roc & ROC Arcade Android**: Upgrading the C99/Rust arcade host to `NDK r30` unlocks API 37 sysroots, keeps default 16 KB ELF alignment, and avoids `-O3` ARM hangs (`Issue 2215`) and LLDB last-entry APK failures (`Issue 2234`) during on-device game debugging.
- **`Fleet`, `Launchpad` & `Super`**: `Fleet` CI builders cache the `NDK r30` Nix derivation once for both `id` and ROC Arcade, while `Launchpad`/`Super` release artifacts can attach `native-debug-symbols.zip` checksums alongside Play Console uploads.

## 8. Primary Citations

1. [Android NDK Releases (`r29`, `r30`, `r31 Beta 1`) — GitHub (`android/ndk`)](https://github.com/android/ndk/releases)
2. [Android NDK `r29` Changelog (`Issue 2078`, `2109`, `2135`) — GitHub Wiki](https://github.com/android/ndk/wiki/Changelog-r29)
3. [Android NDK Revision History — Android Developers](https://developer.android.com/ndk/downloads/revision_history)
4. [Support 16 KB Page Sizes — Android Developers (updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
