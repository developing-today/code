# Android 15+ 16 KB ELF Page-Size Alignment for Native Libraries

- **Status:** `r2` (Deep Technical Audit — Promoted from Starter Draft)
- **Category:** `topic-concept`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `Refs #20785` (Research Epic)
- **Related Entries:** [`openblas-faer-blas-lapack-simd-abi.md`](../software-tools/openblas-faer-blas-lapack-simd-abi.md), [`zig-build-system-cross-compilation-c-abi.md`](../software-tools/zig-build-system-cross-compilation-c-abi.md), [`rust-faer-pure-rust-linear-algebra.md`](../software-tools/rust-faer-pure-rust-linear-algebra.md), [`extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md`](../languages-apps-runtimes/extism-vs-wasmtime-wit-and-hyperlight-wasm-for-id-fleet-and-roc-plugins-2026.md)
- **Last Researched:** `2026-12-25`
- **Next Refresh:** `2027-06-25`

## 1. Overview & Policy Timeline

Beginning with **Android 15 (API level 35)**, AOSP supports 64-bit devices configured with **16 KB memory pages** instead of the historical 4 KB page size to reduce TLB pressure and accelerate system/app startup on high-RAM handsets ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).

- **Google Play Enforcement**: Google Play mandates 16 KB page-size support for all 64-bit native libraries (`arm64-v8a` and `x86_64`) in apps targeting Android 15+; initial enforcement began November 1, 2025, and Google Play's updated documentation (Dec 9, 2026) explicitly states that **starting February 1, 2027**, non-compliant app updates will be blocked from release ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes), [davthecoder — Android 16 KB Page Size for Rust](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)).
- **Scope**: Pure Java/Kotlin apps with zero native dependencies are already compatible, and 32-bit `armeabi-v7a` binaries are out of scope for the 64-bit Play mandate. However, **every single `.so` inside `lib/arm64-v8a/` and `lib/x86_64/`**—including transitive third-party AAR/SDK binaries—must be 16 KB aligned, or `System.loadLibrary` fails on 16 KB kernels (or falls back to degraded backcompat mode).

## 2. ELF Mechanics: `LOAD` Segments, `GNU_RELRO` & ZIP Alignment

A 16 KB kernel cannot map an ELF shared object whose `PT_LOAD` segments assume 4 KB (`0x1000`) page boundaries because read-only, executable, and writable sections would collide inside the same hardware page. Three distinct binary invariants must hold simultaneously:

1. **`PT_LOAD` Alignment (`>= 2**14` / `0x4000`)**: Every `LOAD` program header must have alignment `0x4000` (or higher, e.g., `0x10000`). A value of `0x1000` (`2**12`) fails on 16 KB kernels ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
2. **`GNU_RELRO` End-Address Boundary**: After dynamic relocations complete, the Android linker marks the `GNU_RELRO` range (`.got`, `.data.rel.ro`) read-only at 16 KB page granularity. If `GNU_RELRO` shares a writable `LOAD` segment with subsequent `.data` or `.bss` sections and `(RELRO.VirtAddr + RELRO.MemSiz) % 0x4000 != 0`, the linker rounds the read-only protection up to the next 16 KB boundary—silently write-protecting `.data`/`.bss` and triggering a runtime **`SIGSEGV`** on first write. A library is RELRO-compliant if:
   - No `GNU_RELRO` segment exists (not recommended for security), OR
   - `(RELRO.VirtAddr + RELRO.MemSiz) % 0x4000 == 0`, OR
   - `GNU_RELRO` occupies the entire remainder of its containing `LOAD` segment (`LOAD.VirtAddr + LOAD.MemSiz == RELRO.VirtAddr + RELRO.MemSiz`) ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
3. **APK/AAB Uncompressed ZIP Offset Alignment (`-P 16`)**: When `extractNativeLibs="false"` (modern default), Android maps `.so` files directly from the APK via `mmap`. Each uncompressed `.so` entry inside the ZIP must start on a 16 KB file offset. **AGP 8.5.1+** handles this automatically; AGP 8.3–8.5 had a subtle trap where local APKs appeared aligned but `bundletool` emitted `PAGE_ALIGNMENT_4K` from AABs unless upgraded or forced to legacy compressed packaging (`useLegacyPackaging = true`, which increases installed disk footprint) ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).

## 3. Toolchain & Build-System Matrix (NDK, Rust/`cargo-ndk`, Zig, CMake)

| Toolchain / Layer                | 16 KB Default?  | Required Configuration for 16 KB Compliance                                                         | Notes & Gotchas                                                                                                                                                           |
| :------------------------------- | :-------------- | :-------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Android NDK r28+**             | Yes             | None for ELF alignment; `PAGE_SIZE` macro undefined on 64-bit ABIs by default                       | Preferred baseline; catches hard-coded `PAGE_SIZE` at compile time                                                                                                        |
| **Android NDK r27 & lower**      | No              | `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`                                          | Also set `ANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES` / `__BIONIC_NO_PAGE_SIZE_MACRO`; NDK r26- `libc++_shared.so` may be 4 KB unless static-linked or using r23/r25 CI canaries |
| **Rust (`cargo-ndk` / `cargo`)** | Depends on NDK  | `[target.'cfg(target_os = "android")']` `rustflags = ["-C", "link-arg=-Wl,-z,max-page-size=16384"]` | Safe to keep even on NDK r28+; pair with `lto = "fat"`, `codegen-units = 1`, `opt-level = "z"`, `panic = "abort"` (trade-off: disables `catch_unwind` FFI firewall)       |
| **Android Gradle Plugin (AGP)**  | Yes on `8.5.1+` | Upgrade to AGP `8.5.1+`; verify `bundletool dump config` shows `PAGE_ALIGNMENT_16K`                 | AGP `<= 8.0` also requires `android.bundle.enableUncompressedNativeLibs=false` if falling back to compressed libs                                                         |
| **`zig cc` Cross-Compiler**      | Explicit flag   | Pass `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`                                     | Ensure any bundled C static libs (`sqlite`, `openblas`) are compiled with runtime `sysconf(_SC_PAGESIZE)`                                                                 |

Concrete `.cargo/config.toml` pattern for Rust + UniFFI / `cargo-ndk` crates ([Ali Alacan — Rust in Android Part 2, Nov 2026](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79), [CoolbarEmu Android Guide](https://github.com/AloysHF/CoolbarEmu/blob/master/docs/Android-Libretro-Core.md)):

```toml
[target.'cfg(target_os = "android")']
rustflags = [
  "-C", "link-arg=-Wl,-z,max-page-size=16384",
  "-C", "link-arg=-Wl,-z,common-page-size=16384",
]
```

## 4. Runtime Traps, Custom Allocators & Third-Party Crate Audit

Even a 16 KB-aligned ELF binary will crash or bloat RSS at runtime if native code assumes 4 KB pages:

- **Hard-Coded `PAGE_SIZE` / `4096`**: Replace all `PAGE_SIZE` macro uses and literal `4096` assumptions in `mmap()` / `mprotect()` calls with runtime `sysconf(_SC_PAGESIZE)` or `getpagesize()`. On NDK r28+, `PAGE_SIZE` is intentionally undefined on 64-bit ABIs to surface violations at compile time ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- **Custom Allocator 5-Point Discipline (Google Android Guidance)**: On 16 KB kernels, the minimum OS allocation unit is 4× larger, so a single 16-byte live object pins an entire 16 KB page. For custom engines, embedded DBs, or runtimes embedding `jemalloc` or `mimalloc` (skip if using Android's default `scudo`):
  1. **Dynamic Purge Thresholds**: Scale `madvise(MADV_DONTNEED)` thresholds via `sysconf(_SC_PAGESIZE)`; fixed thresholds like `8 KB` deadlock permanently on 16 KB pages.
  2. **Dense-First Allocation**: Allocate from the most-full slab/page first (not FIFO/round-robin) so lightly used 16 KB pages drain to zero and return to the kernel.
  3. **16 KB Span Alignment**: Align slab boundaries and size classes to exact multiples of the runtime page size to eliminate tail-page slack.
  4. **Immediate Reclaim on Cached Large Buffers (`> 64 KB`)**: Call `madvise(..., MADV_DONTNEED)` or `MADV_FREE` immediately when returning large buffers to a reuse cache so virtual ranges stay warm while physical RAM is reclaimed.
  5. **Zero-on-Free for ZRAM**: Zero freed slots on `free()` while cache-hot so partially pinned 16 KB pages compress cleanly in Android ZRAM ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- **Third-Party Native Dependencies Audit**:
  - **`jemalloc`**: Historically notorious for compile-time page-size baking (`--with-lg-page=12` fails on 16 KB kernels; requires `--with-lg-page=14` or runtime page-size config) ([Hacker News — Android 16 KB Page Size Discussion](https://news.ycombinator.com/item?id=41330852)). Prefer Android's system `scudo` allocator on mobile unless benchmarked.
  - **`mimalloc`**: Supports larger/huge pages, but embeds custom segment/page heuristics that must be audited against Android's ZRAM and RSS budgets (see companion `mimalloc v3.7.2` audit).
  - **Linear Algebra (`OpenBLAS` vs. `faer`)**: Shipping prebuilt `libopenblas.so` inside Android AARs adds a 16 KB relinking and `libc++_shared.so` maintenance burden; pure-Rust **`faer`** compiles directly into the Rust `cdylib` and inherits Cargo's 16 KB linker flags automatically ([`openblas-faer-blas-lapack-simd-abi.md`](../software-tools/openblas-faer-blas-lapack-simd-abi.md)).
  - **SQLite / libSQL, Skia, WebRTC**: Always audit every transitive `.so` inside the final APK/AAB—you cannot relink a closed-source third-party `.so` yourself; non-compliant vendor SDKs require an upstream vendor upgrade ([davthecoder](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)).

## 5. Verification, CI Gates & Backcompat Mode

Automate all four verification checks in CI before Play upload ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)):

1. **ELF `LOAD` alignment**: `llvm-objdump -p <lib>.so | grep LOAD` (or `llvm-readelf -lW <lib>.so | grep LOAD`) — every `LOAD` segment must show `align 2**14` (`0x4000`) or higher.
2. **`GNU_RELRO` boundary**: `llvm-readelf -Wl <lib>.so | grep 'LOAD\|RELRO\|Type'` — confirm `(VirtAddr + MemSiz) % 0x4000 == 0` or that `GNU_RELRO` ends at the exact end of its containing `LOAD` segment.
3. **ZIP & AAB alignment**: `zipalign -v -c -P 16 4 <app>.apk` (Build-Tools `35.0.0+`) and `bundletool dump config --bundle=<app>.aab | grep alignment` (`PAGE_ALIGNMENT_16K`).
4. **Live 16 KB Runtime Test**: Boot an Android 15+ 16 KB Emulator image (`arm64-v8a` or `x86_64`), Cuttlefish, or Pixel 8/8a/9/9a Developer Option (_Boot with 16KB page size_), verify `adb shell getconf PAGE_SIZE` returns `16384`, and test with backcompat disabled (`adb shell setprop bionic.linker.16kb.app_compat.enabled false` and `pm.16kb.app_compat.disabled true`; Android 17 also supports `enabled fatal` to abort immediately on incompatible binaries).

## 6. Benchmarks & Performance Characteristics

Google's initial Android 15 testing on 16 KB devices reported slightly higher average memory usage alongside measurable latency and power improvements ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)):

- **App launch under memory pressure**: **3.16% faster on average** (up to **30%** faster for select tested apps).
- **Power draw during app launch**: **4.56% reduction** on average.
- **Camera launch**: **4.48% faster hot starts** and **6.60% faster cold starts** on average.
- **System boot time**: **8% faster** (~**950 ms** reduction) on average.
- **APK Binary Size Trade-Off**: 16 KB ELF segment padding adds modest padding per `.so` (up to ~12 KB per segment boundary), which Android 15 package-manager optimizations offset at runtime; keep `strip = "symbols"` in release APKs while retaining unstripped copies for `ndk-stack` symbolication ([davthecoder](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)).

## 7. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - Android 15+ supports 16 KB page sizes on 64-bit ABIs (`arm64-v8a`, `x86_64`); NDK r28+ aligns to 16 KB and undefines `PAGE_SIZE` by default; AGP 8.5.1+ emits 16 KB-aligned uncompressed native libs; Google Play blocks non-compliant updates starting February 1, 2027 ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
  - Misaligned `GNU_RELRO` sharing a writable `LOAD` segment causes runtime `SIGSEGV` when `.data`/`.bss` is written ([Android Developers — Support 16 KB Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- **Vendor Claims**:
  - Google's 3.16% launch speedup (up to 30%), 4.56% power savings, 4.48%/6.60% camera gains, and 8% (~950 ms) boot improvement are Google's initial internal measurements; Google explicitly notes that real-device results vary.
- **Speculation / Open Questions**:
  - Whether future Android releases will expand to **64 KB pages** (already supported by ARM64 Linux kernels); writing strictly page-size-agnostic code via `sysconf(_SC_PAGESIZE)` future-proofs against 64 KB without another migration.

## 8. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Android Native & UniFFI)**: Pin Android builds to **NDK r28+** and **AGP 8.5.1+**, keep `-Wl,-z,max-page-size=16384` in `.cargo/config.toml` for defense-in-depth, and add an automated CI step running `llvm-readelf -Wl` (checking both `LOAD` and `GNU_RELRO`) plus `zipalign -v -c -P 16 4` on every Android APK/AAB. Keep Android's default `scudo` allocator instead of bundling `jemalloc` on mobile.
- **Roc & `ROC Arcade` Android Host**: Any Roc-to-native Android `.so` host or Wasmtime/audio/graphics FFI library must avoid hard-coded `4096` ring-buffer or `mmap` page assumptions; use `sysconf(_SC_PAGESIZE)` and pure-Rust crates (`faer` over `libopenblas.so`) wherever possible to minimize prebuilt `.so` surface.
- **Launchpad, Super & Fleet**: While `fleet` and `super` primarily target Linux/browser hosts, any shared Rust core crates compiled into both `fleet` Linux binaries and `id` Android `cdylib`s must gate allocator overrides (`mimalloc`/`jemalloc`) behind `#[cfg(not(target_os = "android"))]` and avoid `panic = "abort"` if UniFFI or JNI boundaries rely on `catch_unwind`.

## 9. Primary Citations

- [Android Developers — Support 16 KB Page Sizes (Updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
- [davthecoder — Android 16 KB Page Size for Rust: Shrink Your `.so` Files (Oct 16, 2026)](https://www.davthecoder.com/blog/rust-binary-size-android-16kb-page-size)
- [Ali Alacan — Rust in Android, Part 2: One-Click Builds with `cargo-ndk` and Gradle (Nov 9, 2026)](https://medium.com/@ali.alacan/rust-in-android-part-2-one-click-builds-with-cargo-ndk-and-gradle-83a27042cf79)
- [CoolbarEmu — Android Libretro Core 16 KB Alignment Reference](https://github.com/AloysHF/CoolbarEmu/blob/master/docs/Android-Libretro-Core.md)
- [Gradium AI `xn-ptts` — Android `CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS` Reference](https://github.com/gradium-ai/xn-ptts/blob/main/android/build.sh)
- [Hacker News — Adding 16 KB Page Size to Android (Allocator & `jemalloc` Discussion)](https://news.ycombinator.com/item?id=41330852)
