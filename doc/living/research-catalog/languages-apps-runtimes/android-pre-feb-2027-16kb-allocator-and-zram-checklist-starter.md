# Pre-Feb-2027 Android 16 KB Allocator & ZRAM Verification Checklist for `id` & ROC Arcade

- **Slug**: `android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r2` (promoted operational verification guide; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-02-15`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive & Related Articles**:
  - [Android 16 KB Page-Size Enforcement (Feb 1, 2027 Deadline) & Custom Allocator / ZRAM Rules for Rust & Zig Native Apps (Late-2026 Refresh)](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
  - [Android 16 KB Page Size Enforcement (2025–2027): NDK r28, ELF PT_LOAD & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Android NDK r28–r29 & `cargo-ndk 4.12` (Feb 2027 16 KB Enforcement & ZRAM Rules)](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [`mimalloc v3.6.1` to `v3.7.2` (Oct–Nov 2026 Refresh)](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)

## 1. Executive Summary & Hard Deadline

Starting **February 1, 2027** (five weeks from late December 2026), **Google Play will block app updates** targeting 64-bit 16 KB-capable Android devices unless every native `.so` library and APK/AAB zip boundary complies with **16 KB memory page sizes** ([Support 16 KB Page Sizes — Android Developers, Dec 9, 2026](https://developer.android.com/guide/practices/page-sizes)).

Passing ELF `PT_LOAD` and zip-alignment checks is only half the battle: Google's December 9, 2026 guidance explicitly calls out **five custom-allocator and ZRAM memory-hygiene rules** that prevent 16 KB Android devices from suffering severe RSS bloat and Low Memory Killer Daemon (LMKD) kills when running native Rust (`mimalloc`, `jemalloc`, arena pools), Zig, or game-engine allocators. This document codifies the concrete CI gate and allocator audit checklist for **`id` Android** and **ROC Arcade Android** hosts.

## 2. Automated 16 KB Binary & Packaging CI Gate

Run these three deterministic static checks on every built `arm64-v8a` and `x86_64` APK/AAB in CI before Play Console upload:

| Gate                                    | Target / Tooling                                                           | Exact Pass Criterion                                                                                         | Common Failure Cause                                                                                               |
| :-------------------------------------- | :------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- |
| **1. ELF `PT_LOAD` Alignment**          | `llvm-readelf -l <lib>.so` (or `readelf -lW`) on every `.so` in `jniLibs/` | Every `LOAD` segment has `Align >= 0x4000` (`16384` bytes)                                                   | Stale prebuilt `.so` compiled with NDK `<= r27` without `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` |
| **2. Uncompressed `.so` Zip Alignment** | `zipalign -c -P 16 -v 4 app-release.apk` (Android Build Tools `35.0.0+`)   | All uncompressed `.so` entries start at exact `16384`-byte offsets inside the APK/AAB                        | Old AGP (`< 8.5.1`) or custom zip repackaging scripts omitting `-P 16`                                             |
| **3. Toolchain Floor Pin**              | Nix / Gradle / `cargo-ndk` CI manifest                                     | **NDK `>= r28`** (recommended: **`NDK r30`**, `clang-r574158c`, API 37) where 16 KB ELF alignment is default | Mixed NDK versions across Rust (`cargo-ndk`), Zig (`zig cc`), and CMake/Gradle subprojects                         |

## 3. Five-Rule Custom Allocator & ZRAM Audit Checklist

Audit every custom allocator, slab pool, and native buffer cache in `id` (Iroh/QUIC buffers, SQLite/Turso page caches, `mimalloc`/system allocator) and ROC Arcade (framebuffers, audio ring buffers, asset staging arenas) against Google's five Dec 9, 2026 rules ([Support 16 KB Page Sizes — Android Developers](https://developer.android.com/guide/practices/page-sizes)):

| Rule                                          | What to Audit in Rust / Zig / C Code                                                           | Concrete Pass Requirement                                                                                                                                                       | Failure Mode on 16 KB Kernels                                                                                                                              |
| :-------------------------------------------- | :--------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Dynamic Page-Size Discovery**            | Search for hardcoded `4096`, `0x1000`, `PAGE_SIZE`, `std.mem.page_size`                        | Query `sysconf(_SC_PAGESIZE)` (or `getpagesize()`) at runtime; compute slab reclaim thresholds dynamically                                                                      | A threshold like "reclaim if live bytes `< 8 KB`" **never** triggers `madvise(MADV_DONTNEED)` because one live 16-byte object pins a 16 KB page (`> 8 KB`) |
| **2. Dense-First Slab Selection**             | Inspect free-list / slab-selection policy in custom arenas and `mimalloc` config               | Allocate from the **densest (most full)** non-full slab/page first rather than FIFO or round-robin                                                                              | FIFO/round-robin scatters live objects across many 16 KB pages, permanently pinning 4x more physical RAM                                                   |
| **3. 16 KB Pool Alignment & Moderate Spans**  | Check `mmap` chunk alignment and small-object span counts                                      | Align pool/arena bases to exact multiples of `sysconf(_SC_PAGESIZE)` and shrink oversized multi-page spans tuned for 4 KB                                                       | Non-dividing size classes and 4 KB-era multi-page spans trap excessive internal fragmentation                                                              |
| **4. Immediate Physical Reclaim (`> 64 KB`)** | Inspect large-buffer caches (game framebuffers, texture/asset staging, QUIC/blob read buffers) | Keep virtual address ranges mapped if needed for fast reuse, but call `madvise(ptr, len, MADV_DONTNEED)` (or `MADV_FREE`) immediately upon returning `> 64 KB` buffers to cache | Idle cached buffers hold megabytes of physical RAM until eviction timers fire, triggering LMKD kills when backgrounded                                     |
| **5. Zero-on-Free for ZRAM Compressibility**  | Check deallocation paths for pooled arenas and custom allocators                               | Zero freed slots on **`free()`** (while hot in L1/L2 cache) rather than on `malloc()`                                                                                           | Partially filled 16 KB pages swapped to Android **ZRAM** retain stale pointers/strings and compress poorly, inflating ZRAM footprint                       |

## 4. Architecture & Operational Trade-Offs

- **System Scudo Allocator vs. Bundled `mimalloc`**: Android's native Bionic/Scudo allocator is already tuned by Google for 16 KB pages and ZRAM. Bundling `mimalloc` (`v3.7.2+`) or a custom Rust global allocator inside a JNI `.so` adds binary size and forces the app team to maintain 16 KB span/reclaim parity—only override Android's system allocator when benchmarked throughput gains clearly outweigh RSS/ZRAM risk, and always test RSS on a real 16 KB emulator/device image (`android-35`/`36`/`37` 16 KB AVD).
- **Zero-on-Free CPU vs. ZRAM RAM**: Zeroing freed slots on `free()` costs negligible CPU cycles (the cache line was just touched by the destructor/caller) while substantially improving ZRAM compression ratios for pinned 16 KB pages under memory pressure.

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: February 1, 2027 Google Play enforcement deadline, 16 KB uncompressed `.so` zip alignment requirement, NDK `<= r27` linker flags (`-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384`) vs. NDK `r28+` default, and all five custom-allocator/ZRAM rules (`sysconf(_SC_PAGESIZE)`, dense-first allocation, 16 KB pool alignment, immediate `MADV_DONTNEED`/`MADV_FREE` on `> 64 KB` buffers, and zero-on-free for ZRAM) ([Support 16 KB Page Sizes — Android Developers, Dec 9, 2026](https://developer.android.com/guide/practices/page-sizes)).
- **Vendor Claims**: Google frames 16 KB page-size adoption as delivering faster app launch, lower power draw during launches, faster camera start, and improved system boot times across modern ARM64 Android hardware ([Android Developers Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
- **Speculation / Pending Repo Verification**: Whether every transitive native dependency in our current `id` Android and ROC Arcade Android builds (e.g., SQLite/Turso/raylib/Iroh crates) is already free of hardcoded `4096` assumptions and passes `zipalign -c -P 16` + 16 KB AVD RSS profiling must be confirmed by running the CI gate above directly on the compiled APKs/AABs.

## 6. Cross-Platform, Wasm & Android Implications

- **Android (`arm64-v8a`, `x86_64`)**: Hard Play Store blocker on **Feb 1, 2027**; all native Rust, Zig, and C/C++ shared libraries must pass both static alignment and runtime 16 KB allocator checks.
- **Linux ARM64 / Apple Silicon (`16 KB` native) & Wasm**: Fixing hardcoded `4096` assumptions and adopting `sysconf(_SC_PAGESIZE)` simultaneously prevents bugs on Apple Silicon macOS/iOS (`16 KB` pages) and 16 KB/64 KB Linux ARM64 kernels; Wasm uses fixed `64 KiB` linear memory pages (`memory.grow`) and is unaffected by Android kernel page size.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`id` Android**: Add the `llvm-readelf -l` (`0x4000`) and `zipalign -c -P 16` checks to Android CI immediately; audit blob/sync staging buffers (`> 64 KB`) to issue `madvise(MADV_DONTNEED)` when backgrounded so `id` survives Android LMKD.
- **Roc & ROC Arcade Android Host**: Ensure the C99/Rust/Zig Android arcade host queries `sysconf(_SC_PAGESIZE)` for arena/framebuffer allocations and releases scene/asset staging buffers (`> 64 KB`) with `MADV_DONTNEED` on scene transitions or `onTrimMemory`.
- **`Fleet`, `Launchpad` & `Super`**: `Fleet` CI runners should host the 16 KB AVD smoke test and static ELF/zip gate for all Android artifacts published through `Launchpad` or `Super` release pipelines.

## 8. Primary Citations

1. [Support 16 KB Page Sizes — Android Developers (updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes)
