# Android NDK r29 → r30 (API 37) & r31 Beta 1: clang-r574158c, Build-ID ndk-stack & LLDB APK Fixes (Late 2026 Refresh)

- **Slug**: `android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026`
- **Category**: Android Native Toolchains, C/Rust/Zig NDK & Debugging
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Android NDK r30 API 37 & Build-ID Crash Symbolication for id Android Starter](./android-ndk-r30-api37-and-build-id-symbolication-for-id-starter.md)
  - [Android NDK r28–r29 & cargo-ndk 4.1.2 (Feb 2027 16 KB Enforcement)](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [NDK r29, cargo-ndk 4.1.2 & 16 KB ZRAM Allocator Audit Starter](./starter-ndk-r29-cargo-ndk-412-and-16kb-zram-allocator-audit-for-id-android-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By December **2026**, the **Android NDK** advanced well past `r29` (October 6, 2025, `clang-r563880c`): **`NDK r30`** shipped on **September 8, 2026** (`clang-r574158c`, raising max sysroot API to **37**), and **`NDK r31 Beta 1`** landed in early December 2026 ([Android NDK Releases](https://github.com/android/ndk/releases), [NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29)). Across `r29`→`r30`, Google fixed several high-friction native-code bugs that directly affect Rust/Zig/C++ Android apps: build-ID symbol lookup and `native-debug-symbols.zip` support in `ndk-stack`, an LTO + nested exception-handler runtime segfault (`Issue 2073`), an `-O3` ARM compiler hang (`Issue 2215`), and an LLDB bug that prevented reading a shared library when it was the **last entry in an APK** (`Issue 2234`).

## 2. Release Matrix (`r29` → `r30` → `r31 Beta 1`)

| Release              | Date & Toolchain              | Key Fixes & Breaking Changes                                                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`NDK r29`**        | Oct 6, 2025; `clang-r563880c` | `ndk-stack` resolves symbols by **ELF build ID** even when filenames differ/are absent and accepts `native-debug-symbols.zip` (`--sym`, `Issue 2078`); removed `llvm-lipo` (`Issue 2109`); `simpleperf` dropped Tkinter in non-GUI mode (`Issue 2135`) ([NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29), [NDK Releases](https://github.com/android/ndk/releases))                                                            |
| **`NDK r30`**        | Sep 8, 2026; `clang-r574158c` | Upgraded max sysroot **API to 37**; fixed LTO + nested exception segfault (`Issue 2073`), `-O3` ARM hang (`Issue 2215`), AArch64 defaulted-equality crash (`Issue 2226`), pointer/ref miscompilation (`Issue 2225`), and LLDB failing on the **last `.so` entry in an APK** (`Issue 2234`); improved ARM dot-product codegen; `simpleperf` prebuilts working on Android 10 (`Issue 2198`) ([NDK Releases](https://github.com/android/ndk/releases)) |
| **`NDK r31 Beta 1`** | Early Dec 2026                | First beta of the 2027 NDK cycle ([NDK Releases](https://github.com/android/ndk/releases))                                                                                                                                                                                                                                                                                                                                                          |

## 3. Operational Trade-Offs & Failure Modes

- **Build-ID Symbolication Hygiene**: `ndk-stack` in `r29+` can symbolicate stripped production crash traces directly from Play Console `native-debug-symbols.zip` archives **only if** Rust/Zig/C++ `.so` builds retain `--build-id` (enabled by default in NDK Clang, but worth explicitly verifying in custom `cargo-ndk` / `zig cc` linker flags) ([NDK Revision History](https://developer.android.com/ndk/downloads/revision_history), [NDK r29 Changelog](https://github.com/android/ndk/wiki/Changelog-r29)).
- **LTO & Last-Entry APK Debugging**: Teams still pinned on `< r30` risk hitting `Issue 2073` (LTO exception segfault) and `Issue 2234` (LLDB silently failing to load symbols for the final `.so` entry in an uncompressed APK).

## 4. Concrete Relevance to `developing-today/code` (`id` Android & ROC Arcade)

- **Pin `NDK r30` for 2026–2027 Android Builds**: Upgrade Nix/CI `ANDROID_NDK_HOME` pins from `r28`/`r29` to **`NDK r30`** (API 37 sysroots, `clang-r574158c`, `Issue 2234` LLDB fix) while archiving `native-debug-symbols.zip` with ELF `--build-id` for headless `ndk-stack` triage.

## 5. Verification & Epistemic Notes

- **Verified Facts**: `NDK r29` (Oct 6, 2025, `clang-r563880c`), `NDK r30` (Sep 8, 2026, `clang-r574158c`, max API 37), `NDK r31 Beta 1` (Dec 2026), and exact issue numbers (`2073`, `2078`, `2109`, `2135`, `2198`, `2215`, `2225`, `2226`, `2234`) are verified directly from `github.com/android/ndk/releases` and `Changelog-r29`.
