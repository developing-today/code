# Android 16 KB Page-Size Enforcement (Feb 1, 2027 Deadline) & Custom Allocator / ZRAM Rules for Rust & Zig Native Apps (Late-2026 Refresh)

- **Slug**: `android-17-art-16kb-page-size-and-rust-jni-abi-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b053`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Android 16 KB Page Size Enforcement (2025-2027): NDK r28, ELF PT_LOAD & Rust/Zig .so Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Android NDK r28 to r29 & cargo-ndk 4.12 (2025-2026): Feb 2027 16 KB Enforcement & ZRAM Rules](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [mimalloc v3.6.1 to v3.7.2 (Oct–Nov 2026 Refresh): MTE/PAC, Tiered Secure & WASI Footprint](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
  - [Starter: Pre-Feb-2027 Android 16 KB Allocator & ZRAM Verification Checklist for id & ROC Arcade](./android-pre-feb-2027-16kb-allocator-and-zram-checklist-starter.md)

## Executive Summary

With the **February 1, 2027 Google Play enforcement deadline** roughly five weeks away, Google's **December 9, 2026** update to the Android 16 KB page-size compatibility guide shifts attention beyond linker alignment (`PT_LOAD` / 16 KB zip alignment) to **five concrete custom-allocator and ZRAM engineering rules** that directly affect Rust (`mimalloc`, `jemalloc`, arena pools), Zig allocators, and game engines shipping native `.so` libraries on Android ([Support 16 KB Page Sizes — Android Developers, Dec 9, 2026](https://developer.android.com/guide/practices/page-sizes)).

## Hard Enforcement & Packaging Requirements (Verified Dec 9, 2026)

1. **Google Play Hard Gate**: Starting **February 1, 2027**, app updates targeting 16 KB-capable devices cannot be released on Google Play unless they support 16 KB memory page sizes ([Android Developers Page Sizes](https://developer.android.com/guide/practices/page-sizes)).
2. **APK Zip Alignment & Linker Flags**: Uncompressed `.so` libraries must be aligned on a **16 KB zip-aligned boundary**. Projects still on **NDK `r27` or lower** must pass `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` (NDK `r28+` defaults to 16 KB alignment).

## Five Custom-Allocator & ZRAM Rules for 16 KB Devices (Verified)

| Rule                                               | Failure Mode on 16 KB Kernels                                                                                                                          | Required Mitigation                                                                                                                           |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. No Hard-Coded Release Thresholds**            | An allocator checking "free if live bytes `< 8 KB`" never calls `madvise(MADV_DONTNEED)` because a single 16-byte object pins a 16 KB page (`> 8 KB`). | Compute thresholds dynamically at runtime via `sysconf(_SC_PAGESIZE)`.                                                                        |
| **2. Dense-First Allocation**                      | FIFO or round-robin slab allocation scatters live objects across many partially filled 16 KB pages, preventing whole-page reclamation.                 | Allocate from the **most full (densest)** slab/page first so lightly used pages drain to 0 and return to the kernel.                          |
| **3. 16 KB Pool Alignment & Moderate Spans**       | Multi-page spans tuned for 4 KB kernels trap excessive slack; non-dividing size classes waste tail bytes.                                              | Align pools/slabs to exact multiples of `sysconf(_SC_PAGESIZE)` and shrink oversized small-object spans.                                      |
| **4. Immediate Physical Reclaim on Large Buffers** | Caching `> 64 KB` buffers in userspace pools wastes megabytes of physical RAM while awaiting eviction timers.                                          | Keep the virtual range mapped for fast reuse, but call `madvise(..., MADV_DONTNEED)` or `MADV_FREE` immediately on return to cache.           |
| **5. Zero-on-Free for ZRAM Compression**           | Partially filled pinned 16 KB pages swapped to Android's **ZRAM** compress poorly if freed slots still hold stale pointers/strings.                    | Zero freed slots on `free()` (while memory is hot in CPU cache) rather than on `malloc()`, making idle regions compress to near-zero in ZRAM. |

## Relevance to `developing-today/code` (`id` Android, ROC Arcade Android Host)

- **Audit Every Native Crate & Allocator Before Feb 1, 2027**: Verify `id` Android and ROC Arcade Android `.so` artifacts (Rust `cargo-ndk`, `mimalloc`, Zig `std.heap`, SQLite/Turso/LadybugDB native pools) pass both **16 KB ELF/APK alignment** and **runtime `sysconf(_SC_PAGESIZE)`** checks — never assuming `4096` anywhere in Rust `const PAGE_SIZE` or Zig `std.mem.page_size`!
- **Zero-on-Free + Immediate `MADV_DONTNEED` for Frame/Asset Buffers**: Game framebuffers and asset staging pools (`> 64 KB`) in ROC Arcade should call `madvise(MADV_DONTNEED)` on scene unload so backgrounded Android apps survive LMKD (Low Memory Killer Daemon).

## Primary Citations

1. [Support 16 KB Page Sizes · Android Developers (updated Dec 9, 2026)](https://developer.android.com/guide/practices/page-sizes) — Feb 1, 2027 Play Store enforcement date, 16 KB zip alignment, NDK `<= r27` linker flags, and the 5 custom-allocator + ZRAM rules.
