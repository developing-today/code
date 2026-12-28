# Android NDK `r31 Beta 1` (`31.0.16996043-beta1`): Linux ARM64 Host Support, `clang-r614150`, PAC/BTI & `_FORTIFY_SOURCE=3` Defaults, 16 KB Host `jemalloc` Failure, and `riscv64` Alignment Audit (Dec 2026)

- **Slug**: `android-ndk-r31-beta1-linux-arm64-host-clang-r614150-pac-bti-fortify3-jemalloc-16kb-and-riscv64-alignment-audit-2026`
- **Category**: Android Native Toolchains, ELF/ABI Packaging & Cross-Compilation
- **Lane**: `languages-apps-runtimes` (Lane 3, batch `b137`)
- **Status**: `r1` (researched)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28` (re-check on NDK `r31 Beta 2` / `r31` stable)
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [Android NDK Downloads (`r30` LTS & `r31 beta 1`)](https://developer.android.com/ndk/downloads)
  - [Android NDK Releases (`r31-beta1`)](https://github.com/android/ndk/releases)
  - [Issue #2272 — `r31 Beta 1` Linux ARM64 tools abort on hosts with 16 KB pages](https://github.com/android/ndk/issues/2272)
  - [Issue #2271 — `r31 Beta 1` Linux ARM64 top-level `libc++` aliases resolve to `x86_64` libraries](https://github.com/android/ndk/issues/2271)
  - [Issue #2265 — `riscv64` `libc++_shared.so` is not 16 KB aligned (`LOAD p_align 0x1000`)](https://github.com/android/ndk/issues/2265)
  - [Android NDK Issues Tracker (`#2270` `simpleperf` `libc_musl.so`, `#2268` CMake LTO, `#2269` `r30` `sincos`)](https://github.com/android/ndk/issues)
  - Secondary synthesis cross-checked against upstream: [Phoronix — Android NDK Finally Supporting ARM64 Linux Hosts](https://www.phoronix.com/news/Android-NDK-ARM64-Linux-Host) (Dec 6, 2026), [CommandLinux — Android NDK r31 To Add Support For ARM64 Linux Hosts](https://commandlinux.com/news/android-ndk-r31-to-add-support-for-arm64-linux-hosts/) (Dec 7, 2026)

## 1. Executive Summary

On **December 1, 2026**, Google published **Android NDK `r31 Beta 1`** (`Pkg.Revision = 31.0.16996043-beta1`), marking the first official NDK pre-release to ship a native **Linux ARM64 (`aarch64`) host package** (`android-ndk-r31-beta1-linux-arm64.zip`, `687,475,634` bytes) alongside `linux-x86_64`, `darwin`, and `windows` ([NDK Downloads](https://developer.android.com/ndk/downloads), [CommandLinux](https://commandlinux.com/news/android-ndk-r31-to-add-support-for-arm64-linux-hosts/)). Beyond ARM64 hosting (still labeled alpha inside Beta 1), `r31` advances the toolchain to **`clang-r614150`**, raises the minimum supported Android OS to **Marshmallow (API 23)**, removes deprecated **`cpufeatures`** and **`ndk_helper`** libraries, enables **`_FORTIFY_SOURCE=3`** and **ARM64 PAC/BTI** by default in `ndk-build` and the CMake toolchain file, renames the Linux `x86_64` download archive with an explicit architecture suffix (`android-ndk-r31-beta1-linux-x86_64.zip`), and announces that **`r32` will require `glibc 2.27`** on all Linux hosts (`x86_64` and `arm64`).

Early real-world audits in December 2026 uncovered three sharp **ARM64 Linux host failure modes** that make `r31 Beta 1` a **test-only** build rather than a drop-in CI replacement for **`NDK r30` LTS (`30.0.16248370`)**:

1. **Hard crash on 16 KB page-size ARM64 Linux hosts** ([Issue #2272](https://github.com/android/ndk/issues/2272)): `clang`, `ld.lld`, `llvm-*`, and `lldb.sh` immediately abort with exit status `134` (`<jemalloc>: Unsupported system page size`) because the bundled host `jemalloc 5.1.0` hard-codes `LG_PAGE=12` (4 KB).
2. **Miswired top-level `libc++` symlinks** ([Issue #2271](https://github.com/android/ndk/issues/2271)): `toolchains/llvm/prebuilt/linux-arm64/lib/libc++.so.1` and `libc++abi.so.1` point to `x86_64-unknown-linux-musl/` x86-64 ELFs.
3. **`simpleperf` startup failure on ARM64 Linux** (`android/ndk#2270`): `simpleperf` fails to locate `libc_musl.so` at startup ([NDK Issues](https://github.com/android/ndk/issues)).

Separately on the **target side**, [Issue #2265](https://github.com/android/ndk/issues/2265) confirms that prebuilt **`riscv64-linux-android/libc++_shared.so`** across `r29`, `r30`, and `r30-canary` still ships with **4 KB (`0x1000`) `PT_LOAD` alignment**, failing Android 17's 16 KB page-size check unless apps switch to `ANDROID_STL=c++_static`.

## 2. Package Matrix & Breaking Changes (`r30` LTS vs. `r31 Beta 1`)

| Dimension                | `NDK r30` (2026 LTS)                                         | `NDK r31 Beta 1` (Dec 1, 2026)                                                                                                                           | Impact on Nix / CI & `id` Android                                                                  |
| :----------------------- | :----------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| **Package Revision**     | `30.0.16248370`                                              | `31.0.16996043-beta1`                                                                                                                                    | Pin `r30` for production; evaluate `r31` in an opt-in CI lane                                      |
| **Linux Host Archives**  | `android-ndk-r30-linux.zip` (`738,633,529` B, `x86_64` only) | `android-ndk-r31-beta1-linux-x86_64.zip` (`790,644,945` B) + `android-ndk-r31-beta1-linux-arm64.zip` (`687,475,634` B)                                   | **CI URL break**: scripts constructing `android-ndk-<ver>-linux.zip` must add `-x86_64` / `-arm64` |
| **LLVM / Clang**         | `clang-r574158c`                                             | `clang-r614150`                                                                                                                                          | Re-validate Rust/C++ FFI, ThinLTO, and CMake LTO (`#2268`)                                         |
| **Minimum Target API**   | API 21 (Lollipop)                                            | **API 23 (Marshmallow)**                                                                                                                                 | Align `minSdk` and `cargo-ndk` target triples (`aarch64-linux-android23+`)                         |
| **Default Hardening**    | Standard defaults                                            | **`_FORTIFY_SOURCE=3`** + **PAC/BTI enabled by default**                                                                                                 | Audit C/C++ FFI shims and assembly routines for strict bounds and BTI landing pads                 |
| **Removed Bundled Bits** | Included legacy helpers                                      | Removed deprecated **`cpufeatures`** & **`ndk_helper`**; projects compiling Vulkan shaders or x86 assembly with NDK-bundled copies must supply their own | Use Rust/Zig runtime CPU feature detection and Nix-pinned `shaderc`/`nasm`                         |
| **Future Host Baseline** | —                                                            | **`r32` notice**: will require **`glibc 2.27`** on all Linux hosts (`x86_64` and `arm64`)                                                                | Verify Nix/container builder glibc floors before `r32`                                             |

_Exact published SHA-1 checksums from [Android NDK Downloads](https://developer.android.com/ndk/downloads)_:

- `android-ndk-r31-beta1-linux-x86_64.zip`: `2447e89ff0cba8cfd78a8d9cc5030a8fb9c20c40` (`790,644,945` bytes)
- `android-ndk-r31-beta1-linux-arm64.zip`: `be1d2d5505fcee614bb81e43b77abf06b8751be3` (`687,475,634` bytes)
- `android-ndk-r31-beta1-darwin.dmg`: `f9a75f717fca887488b23cf1345300e4a07d05d3` (`1,134,531,017` bytes)
- `android-ndk-r31-beta1-windows.zip`: `e2881e9df4ef2b150c5aeb01a7a310ee36d301cb` (`763,406,116` bytes)

## 3. Deep Dive: Linux ARM64 Host Failure Modes (Dec 2026)

### 3.1 Host `jemalloc` 16 KB Page-Size Abort (`Issue #2272`)

- **Symptom**: On an ARM64 Linux host running a **16 KB page-size kernel** (reported on Arch Linux ARM, kernel `7.1.13-3-2-ARCH`, `uname -m: aarch64`, `getconf PAGE_SIZE: 16384`), every bundled LLVM host binary (`clang`, `clang++`, `ld.lld`, `clangd`, `clang-tidy`, `llvm-*`, `lldb.sh`) aborts immediately with **exit status `134`** and repeated `<jemalloc>: Unsupported system page size` errors ([Issue #2272](https://github.com/android/ndk/issues/2272)).
- **Scope**: Bundled Python (all 69 packaged native extension modules) and bundled Make start normally on 16 KB pages; the crash is isolated to LLVM host tools linked against AOSP's bundled `libjemalloc5` (`5.1.0-0-g61efbda7098de6fe64c362d309824864308c36d4`).
- **Root Cause**: AOSP's `platform/external/jemalloc_new/include/jemalloc/internal/jemalloc_internal_defs_host.h` hard-codes `LG_PAGE=12` (4 KB), and the checked-in `size_classes.h` only contains generated tables for `LG_PAGE == 12`. Because the binary rejects any runtime page size `> 4096`, any 16 KB (e.g., Apple Silicon Linux VMs, Asahi Linux, newer ARM64 kernels) or 64 KB ARM64 host fails before emitting a single object file.
- **Upstream Fix Status**: Proposed in **AOSP Gerrit change `4483635`** (pending review as of December 2026): either upgrade host `jemalloc` to `5.3.1+` (which defaults to 64 KB allocator pages on AArch64 Linux, covering 4 KB, 16 KB, and 64 KB hosts) or regenerate `size_classes.h` with `LG_PAGE=16`. In reporter benchmarks on a 16 KB host, rebuilding `jemalloc` with 16 KB pages ran ~`0.8%` faster with `1.2%` less memory than 4 KB, while 64 KB pages ran `2.8%` faster at `+8.6%` memory ([CommandLinux](https://commandlinux.com/news/android-ndk-r31-to-add-support-for-arm64-linux-hosts/)).

### 3.2 Stray `x86_64` `libc++` Symlinks in `linux-arm64` (`Issue #2271`)

- **Symptom**: Inside `toolchains/llvm/prebuilt/linux-arm64/lib/`, the top-level symlinks `libc++.so.1` and `libc++abi.so.1` resolve to `x86_64-unknown-linux-musl/libc++.so.1` and `x86_64-unknown-linux-musl/libc++abi.so.1` (`ELF64`, `Machine: Advanced Micro Devices X86-64`), even though genuine AArch64 libraries exist under `lib/aarch64-unknown-linux-musl/` ([Issue #2271](https://github.com/android/ndk/issues/2271)).
- **Impact**: Static ELF inspection shows ARM64 host binaries do not list those top-level aliases in direct `DT_NEEDED` entries, so normal builds do not load them—but Nix `autoPatchelfHook`, `patchelf` / LIEF binary audits, or third-party wrappers scanning `prebuilt/linux-arm64/lib/` can trip on the cross-architecture symlinks.

### 3.3 `simpleperf` Missing `libc_musl.so` (`Issue #2270`)

- Filed alongside `#2271` and `#2272` on the `r31 Beta 1` Linux ARM64 host package: `simpleperf` fails at startup because it cannot locate `libc_musl.so` ([NDK Issues](https://github.com/android/ndk/issues)).

## 4. Target-Side ABI & Alignment Note: `riscv64` `libc++_shared.so` (`Issue #2265`)

While `arm64-v8a` and `x86_64` prebuilt `libc++_shared.so` libraries in NDK `r29`, `r30` (`30.0.16248370`), and `r30-canary` (`30.0.16868822`) are properly **16 KB aligned** (`LOAD p_align 0x4000`), **`riscv64-linux-android/libc++_shared.so` still ships with `LOAD p_align 0x1000` (4 KB)** ([Issue #2265](https://github.com/android/ndk/issues/2265)). On an Android 17 Cuttlefish `riscv64` image (`aosp_cf_riscv64_phone`), packaging `lib/riscv64/libc++_shared.so` triggers `PAGE_SIZE_APP_COMPAT_FLAG_ELF_NOT_ALIGNED` and `PageSizeMismatchDialog` (`pageSizeCompat=4`) even if all app-built libraries pass `-Wl,-z,max-page-size=16384`. Switching to `ANDROID_STL=c++_static` avoids shipping `libc++_shared.so` and eliminates the warning.

## 5. Concrete Relevance to `developing-today/code` (`id`, Fleet, ROC Arcade & Nix/Cloudflare CI)

1. **Keep Production Android Builds Pinned to `NDK r30` LTS (`30.0.16248370`)**: Do not move `id` Android or ROC Arcade release pipelines to `r31 Beta 1` until `r31 Beta 2` / stable lands the AOSP Gerrit `4483635` host `jemalloc` fix (`#2272`), cleans up the `linux-arm64` `libc++` symlinks (`#2271`), and fixes `simpleperf` (`#2270`).
2. **Prepare Nix / CI Fetchers for the Linux Archive Rename**: Any Nix derivation or CI script fetching `android-ndk-<ver>-linux.zip` will break on `r31+`. Parameterize archive URLs by host architecture (`linux-x86_64` vs. `linux-arm64`) now so adopting ARM64 Linux builders (e.g., Ampere/Graviton/Apple Silicon Linux VMs) is a one-line pin bump once `r31` stabilizes.
3. **Audit `_FORTIFY_SOURCE=3` & PAC/BTI Early**: Any C/C++ FFI glue (JNI shims, audio/Oboe bridges, C-ABI wrappers around Rust/Zig/Roc) should be smoke-tested under `r31` defaults to ensure assembly trampolines emit valid BTI landing pads and buffer-size annotations satisfy `_FORTIFY_SOURCE=3`.
4. **Extend 16 KB ELF CI Gates to Host + `riscv64` Checks**: Our 16 KB alignment CI gate should verify `PT_LOAD p_align >= 0x4000` on every shipped `.so` including `libc++_shared.so` (preferring `c++_static` or pure Rust/Zig `.so` artifacts without `libc++_shared.so` if `riscv64` targets are enabled), and on ARM64 Linux CI runners explicitly verify `getconf PAGE_SIZE` (`4096` vs. `16384`) before testing `r31 Beta 1`.

## 6. Verification & Epistemic Notes

- **Verified Primary Facts**: Exact `r30` and `r31-beta1` package revisions, byte sizes, and SHA-1 checksums ([NDK Downloads](https://developer.android.com/ndk/downloads)); exact issue numbers, reproduction details, ELF headers, and AOSP Gerrit change `4483635` ([Issue #2272](https://github.com/android/ndk/issues/2272), [Issue #2271](https://github.com/android/ndk/issues/2271), [Issue #2265](https://github.com/android/ndk/issues/2265), [NDK Issues](https://github.com/android/ndk/issues)).
- **Secondary Coverage Cross-Checked**: `clang-r614150`, API 23 floor, `_FORTIFY_SOURCE=3`, PAC/BTI defaults, `cpufeatures`/`ndk_helper` removals, `r32` `glibc 2.27` notice, and reporter jemalloc 16 KB / 64 KB microbenchmarks are reported via [Phoronix](https://www.phoronix.com/news/Android-NDK-ARM64-Linux-Host) and [CommandLinux](https://commandlinux.com/news/android-ndk-r31-to-add-support-for-arm64-linux-hosts/) because the `Changelog-r31` wiki page returned a GitHub load error in search indexing; re-verify directly against `Changelog-r31` at `r31 Beta 2`.

## 7. Related Catalog Entries

- [Android NDK r29 → r30 (API 37) & r31 Beta 1: clang-r574158c, Build-ID ndk-stack & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [Android NDK r28–r29 & cargo-ndk 4.1.2 (Feb 2027 16 KB Enforcement)](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [Android 16 KB Alignment CI Gate for id and ROC Arcade](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)
- [Android NDK r30 API 37 & Build-ID Symbolication for id Starter](./android-ndk-r30-api37-and-build-id-symbolication-for-id-starter.md)
- [PatchELF 0.19.3, ld.so.cache & Android 16 KB ELF Hygiene for Nix and id](./patchelf-0193-ldcache-and-android-16kb-elf-hygiene-for-nix-and-id-2026.md)
- [tikv-jemallocator 0.8, jemalloc 5.4.0 & mimalloc v3 Allocator Audit](./tikv-jemallocator-08-jemalloc-540-dec-2026-and-rustfs-mimalloc-v3-allocator-api-audit-2026.md)

## 8. Follow-Up Research Queue

1. **`roc-lang/roc-overlay` & `roc-lang/setup-roc` Nix/CI Distribution for Roc 0.1.0 & New Zig Compiler Nightlies**: Audit prebuilt binary pinning, Darwin x86_64 Nixpkgs 26.05 fallback, and `roc format --migrate` (`Task` -> effectful `!` functions) for `developing-today/code` Nix flakes.
2. **Android NDK `r31 Beta 2` / Stable Follow-Up**: Re-check `Changelog-r31`, AOSP Gerrit `4483635` landing (`#2272`), `#2271` symlink cleanup, `#2270` `simpleperf` musl fix, and `#2268` CMake LTO breakage.
3. **Android 17 Bionic `wcscspn()`/`wcspbrk()` Regression (`#2260`) & API 37 C++ `free_sized` (`#2258`)**: Track native C/C++ runtime ABI impacts on Android 17 targets.
