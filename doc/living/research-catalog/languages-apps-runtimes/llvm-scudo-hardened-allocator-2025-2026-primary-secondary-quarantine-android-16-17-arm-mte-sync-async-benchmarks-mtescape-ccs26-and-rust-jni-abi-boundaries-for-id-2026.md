# LLVM Scudo Hardened Allocator & Android 16–17 ARM MTE (2025–2026): Primary/Secondary/TSD Internals, Quarantine, Real-Hardware SYNC/ASYNC Benchmarks, `MTEscape` (CCS '26), and Rust/JNI Allocator ABI Boundaries for `id`

- **Status**: Researched (`2026-12-30`)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes
- **Primary Targets**: `id` (Android Rust/JNI native runtime), `fleet`, `roc` (FFI/dynamic library ABI boundaries)
- **Tracking**: `Refs #20785`
- **Next Refresh**: `2027-06-30` (track Android 17+ MTE/Advanced Protection rollout, Enhanced MTE `FEAT_MTE_CANONICAL_TAGS` adoption, and Scudo vs. mimalloc v3 Android JNI RSS benchmarks)

## Executive Summary

**LLVM Scudo** is Android's default native heap allocator (replacing `jemalloc` on standard-memory devices since Android 11; low-memory devices retained `jemalloc`) designed to mitigate heap exploitation—buffer overflows, use-after-free (UAF), double-frees, and misaligned frees—while staying fast enough for production mobile apps ([AOSP Android 11 Release Notes](https://source.android.com/docs/whatsnew/android-11-release), [AOSP Scudo Docs](https://source.android.com/docs/security/test/scudo)). On modern AArch64 Android 15–17 devices, Scudo is also the **userspace heap engine behind ARM Memory Tagging Extension (MTE)**, assigning 4-bit allocation tags per 16-byte granule on every `malloc`/`free` and recording allocation/deallocation stack traces for `SEGV_MTESERR` tombstones ([AOSP ARM MTE](https://source.android.com/docs/security/test/memory-safety/arm-mte), [AOSP MTE Reports](https://source.android.com/docs/security/test/memory-safety/mte-reports)).

Three 2025–2026 developments reshape how native Rust, Zig, and C/C++ Android teams (including **`id`**) should treat Scudo and MTE:

1. **Android 16 Advanced Protection & Wider MTE Rollout**: Android 16's **Advanced Protection** toggle enables MTE for supported apps on MTE-capable handsets, while GCC 16 caught up with Clang by adding AArch64 `-fsanitize=memtag` stack tagging ([EngineersGarage Dec 2026](https://www.engineersgarage.com/where-and-how-does-arms-memory-tagging-extension-operate/)).
2. **Real-Hardware MTE Overhead Is Highly Core-Dependent (`arXiv:2601.11786`, Jan 2026)**: Independent measurements on **Pixel 8/9** (Little, Big, Performance cores) and **AmpereOne** servers show typical single-digit to 1.43× slowdowns, but **up to 6.64× slowdown** on Pixel Performance cores in `MTE SYNC` (`456.hmmer`) and **>1.82×** even in `MTE ASYNC` on Big cores, plus ~3% physical RAM reserved upfront for tag storage ([ARM MTE Performance in Practice, Jan 2026](https://arxiv.org/pdf/2601.11786)).
3. **Asynchronous Kernel MTE Bypassed (`MTEscape`, ACM CCS '26, Nov 2026)**: KAIST researchers demonstrated **94.4% OOB-write and 100% UAF bypass** across 10 real-world Linux kernel CVEs under asynchronous MTE (acknowledged with an Android Security Team bounty), sharpening the contrast between asynchronous detection and synchronous mitigation ([MTEscape, CCS '26](https://hacking.kaist.ac.kr/pubs/2026/kim:mtescape.pdf), [Apple MIE vs. Android MTE, Oct 2026](https://h4c.team/en/posts/90)).

For `developing-today/code`, the architectural takeaway for **`id` Android** is direct: **do not override Rust's `#[global_allocator]` with `mimalloc` or `jemalloc` inside Android JNI `.so` libraries unless benchmarked against Scudo + MTE + 16 KB page budgets**, because replacing Bionic's Scudo bypasses process-wide MTE heap tagging, disables Android `M_PURGE`/RSS decay integration, and risks cross-allocator free crashes across C/C++/JNI/Rust FFI boundaries.

## Scudo Architecture & Hardening Internals

Scudo (`compiler-rt/lib/scudo/standalone/`) splits allocation into four cooperating subsystems ([AOSP Scudo](https://source.android.com/docs/security/test/scudo), [Synacktiv Scudo Analysis](https://synacktiv.com/publications/behind-the-shield-unmasking-scudos-defenses), [Scudo Internals May 2026](https://mohandacherir.github.io/Qdiv7/posts/scudo-allocator/)):

### 1. Primary Allocator (Small & Medium Allocations, `< 0x10010` bytes on Android arm64)

- **Size-Class Regions + Guard Pages**: On 64-bit Android (`AndroidConfig`, `RegionSizeLog = 28`, 33 classes: class `0` for metadata + 32 size classes), Scudo reserves a contiguous virtual address space (`~8.86 GB` virtual, demand-paged) partitioned into equal-sized `256 MB` regions. Each region is bracketed by **`---p` guard pages** (`PROT_NONE`) to stop linear heap overflows across size classes, with randomized offsets (`EnableRandomOffset = true`) and `0x40000`-byte (`256 KB`) expansion increments ([Synacktiv](https://synacktiv.com/publications/behind-the-shield-unmasking-scudos-defenses)).
- **64-bit Checksummed Chunk Headers**: Every chunk is preceded by an 8-byte header storing `ClassId`, `State` (`Available` / `Allocated` / `Quarantined`), `OriginOrWasZeroed` (`malloc` vs. `new`), `SizeOrUnusedBytes`, `Offset`, and a **checksum** verified on every `free`/`delete`/`realloc`. Corrupting a header, double-freeing (`invalid chunk state`), racing on a header (`race on chunk header`), or passing a misaligned pointer (`< 16`-byte aligned on 64-bit) triggers immediate `Scudo ERROR:` termination ([AOSP Scudo](https://source.android.com/docs/security/test/scudo)).
- **Small-object overhead trade-off**: Because every chunk carries an 8-byte header and 16-byte alignment (matching MTE granule size), small 32-byte objects incur notable metadata overhead and virtual fragmentation compared to raw slab allocators.

### 2. Secondary Allocator (Large Allocations)

- Handles requests exceeding the Primary cutoff (`>= 0x10010` bytes on Android arm64) via direct OS page mappings (`mmap`), surrounding each allocation with **leading and trailing guard pages**.
- Uses a bounded cache (`MapAllocatorCache`) to amortize `mmap`/`munmap` syscalls while keeping huge allocations out of Primary free lists ([Scudo Internals May 2026](https://mohandacherir.github.io/Qdiv7/posts/scudo-allocator/)).

### 3. Thread-Specific Data (TSD): Shared vs. Exclusive Models

- **Exclusive TSD (default desktop/standalone)**: One local cache per thread for maximum multi-threaded throughput.
- **Shared TSD (Android default)**: Threads share a fixed pool of TSD caches to tightly bound per-thread RSS overhead on memory-constrained mobile devices with dozens of ART/Binder/JNI threads ([Scudo Internals May 2026](https://mohandacherir.github.io/Qdiv7/posts/scudo-allocator/)).

### 4. Quarantine & OS Memory Release

- **Quarantine**: Delays reuse of freed chunks (up to `QuarantineChunksUpToSize`, default 2,048 bytes / 512 bytes depending on profile, with global and per-thread caches) to harden against immediate UAF exploitation. Because quarantine adds non-trivial RSS and CPU overhead, Android disables it by default in standard builds and controls it via `SCUDO_OPTIONS` or `__scudo_default_options()` ([AOSP Scudo](https://source.android.com/docs/security/test/scudo), [Scudo Internals May 2026](https://mohandacherir.github.io/Qdiv7/posts/scudo-allocator/)).
- **OS Page Release**: `allocator_release_to_os_interval_ms` (default `5000 ms` on 64-bit) periodically `madvise(MADV_DONTNEED)`s unused Primary pages back to the kernel, plus optional `soft_rss_limit_mb` / `hard_rss_limit_mb` caps ([AOSP Scudo](https://source.android.com/docs/security/test/scudo)).

## ARM MTE Integration, Modes & 2026 Performance/Security Reality

### 1. How Scudo Drives MTE & Top-Byte Ignore (TBI)

- **TBI pointer tagging (Android 11+, `targetSdkLevel >= 30`)**: Even on non-MTE devices, Android inserts a tag into bits `[56:63]` of every native heap pointer and terminates the process on `free()` if app/library code stripped or repurposed the top byte (e.g., pointer-tagging tricks, `double` round-trips, or custom NaN-boxing) ([AOSP Tagged Pointers](https://source.android.com/docs/security/test/tagged-pointers)). The legacy `android:allowNativeHeapPointerTagging="false"` escape hatch is explicitly temporary and incompatible with MTE.
- **MTE 4-bit granule tagging (ARMv8.5-A+)**: Each 16-byte granule holds a 4-bit allocation tag (~3% upfront physical RAM overhead), matched against pointer bits `[56:59]` on every load/store. Scudo assigns a random non-zero tag on `malloc()`, retags on `free()`, and keeps allocator metadata in tag `0` so user pointers cannot accidentally collide with bookkeeping ([EngineersGarage Dec 2026](https://www.engineersgarage.com/where-and-how-does-arms-memory-tagging-extension-operate/), [TeamH4C Oct 2026](https://h4c.team/en/posts/90)).

### 2. MTE Modes & Real-Hardware Benchmarks (`2026`)

| Mode                     | Check Semantics                                                     | Signal / Diagnostics                                                                | Measured Hardware Overhead (`arXiv:2601.11786`, Jan 2026)                                                                        | Security Trade-Off (`2026`)                                                                                                                       |
| ------------------------ | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`SYNC`**               | Precise exception on every mismatched load/store                    | `SIGSEGV` (`SEGV_MTESERR`) + exact faulting address + Scudo alloc/free stack traces | Typical single-digit to `1.43×`; **up to `6.64×`** on Pixel 8/9 Performance core (`456.hmmer`); `≤ 20%` on in-order Little cores | Strongest probabilistic mitigation (`15/16` = 93.75% per attempt); recommended for CI/testing and high-risk processes                             |
| **`ASYNC`**              | Deferred check; terminates at next kernel entry (syscall/interrupt) | `SIGSEGV` (`SEGV_MTEAERR`), no exact faulting address                               | Much lower average overhead, but **still `> 1.82×`** on Pixel Big cores in memory-intensive workloads                            | **Bypassed in kernel** by `MTEscape` (CCS '26: 94.4% OOB-write, 100% UAF on 10 Linux CVEs) — diagnostic signal, not standalone exploit prevention |
| **`ASYMM`** (ARMv8.7-A+) | Synchronous on reads, asynchronous on writes                        | Precise on reads, deferred on writes                                                | Near-`ASYNC` cost; Android recommends over `ASYNC` wherever hardware supports it                                                 | Better info-leak / read-UAF protection than `ASYNC`, while avoiding full `SYNC` write stall                                                       |

Sources: [AOSP ARM MTE](https://source.android.com/docs/security/test/memory-safety/arm-mte), [ARM MTE Performance in Practice (arXiv:2601.11786, Jan 2026)](https://arxiv.org/pdf/2601.11786), [MTEscape (ACM CCS '26)](https://hacking.kaist.ac.kr/pubs/2026/kim:mtescape.pdf).

### 3. Android Scudo + MTE vs. Apple MIE (`2025–2026`)

Apple's **Memory Integrity Enforcement (MIE)** (shipped in 2025 iPhone 17 / M5 hardware across the kernel and >70 userspace processes) builds on **Enhanced MTE** (`FEAT_MTE_CANONICAL_TAGS`, closing the untagged-globals gap) combined with **synchronous MTE** and **type-aware allocation** (rewriting `malloc`/`new` to typed buckets) ([TeamH4C Oct 2026](https://h4c.team/en/posts/90), [EngineersGarage Dec 2026](https://www.engineersgarage.com/where-and-how-does-arms-memory-tagging-extension-operate/)). Android's Scudo relies on size-class segregation rather than compiler-driven type segregation, making **Rust's compile-time memory safety** an ideal complement on Android: Rust eliminates most spatial/temporal bugs statically while Scudo+MTE guards C/C++/JNI/NDK dependencies at runtime.

## Cross-Platform, Rust, Zig, Wasm & Android JNI Implications

1. **Keep `std::alloc::System` (Bionic Scudo) in Android Rust/JNI `.so` Libraries**:
   - In Android apps (unlike Linux server binaries where [mimalloc v3.7](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md) or [jemalloc](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md) shine), overriding Rust's `#[global_allocator]` inside a JNI `cdylib` bypasses Scudo's process-wide MTE heap tagging, duplicates arena/TSD RSS alongside ART + Bionic, and creates silent crash risks if any FFI boundary frees memory allocated by the other allocator.
   - See also [Android 17 ART, 16 KB Page Size & Rust JNI ABI](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md) and [ARM MTE, HWASan & Cross-Language FFI Sanitizers](./arm-mte-hwasan-gwp-asan-and-cross-language-ffi-sanitizers-2025-2026-rust-zig-and-android-16-17-for-id-fleet-and-roc-2026.md).
2. **Pointer-Tagging Hygiene for Rust, Zig & Roc FFI**:
   - Never pack metadata into the top 8 bits (`[56:63]`) of heap pointers on AArch64 Android—TBI/MTE uses bits `[56:59]` for hardware tags, and Scudo will abort on `free()` if the top byte was modified ([AOSP Tagged Pointers](https://source.android.com/docs/security/test/tagged-pointers)).
   - Never rely on `android:allowNativeHeapPointerTagging="false"` in `id`'s Android manifest.
3. **Wasm & Non-Android Linux**: Scudo is irrelevant to WebAssembly (linear memory has no guard pages or MTE); on Linux servers (`fleet`), `mimalloc v3.7` (with its own MTE/PAC support) or `jemalloc` remains preferable for throughput and profiling (`pprof`/`dhat`).

## Actionable Ideas for `id` Android, `fleet`, and `roc`

1. **Enforce `System` Allocator on Android Targets in `id`**: Gate any `mimalloc`/`jemalloc` `#[global_allocator]` behind `#[cfg(not(target_os = "android"))]` so Android builds inherit Bionic Scudo, MTE tagging, and `allocator_release_to_os_interval_ms` memory reclamation automatically.
2. **Add an MTE `SYNC` Instrumentation Pass in Android CI**: Run `id`'s native JNI/Rust/C++ integration tests under MTE `SYNC` (or HWASan on non-MTE emulators) to catch FFI/JNI lifetime or pointer-tagging bugs with full `SEGV_MTESERR` stack traces, while benchmarking frame-time/startup regressions on Performance cores before opting into production `SYNC` vs. `ASYMM`.
3. **Audit All Native Dependencies for Top-Byte Pointer Packing**: Flag any C/C++/Zig/Roc FFI library that stores flags in pointer MSBs or assumes 48-bit canonical addresses without masking/preserving bits `[56:63]`.

## Facts vs. Vendor Claims vs. Open Questions

- **Verified Facts**: Scudo is Android's default native heap allocator since Android 11 (except low-memory `jemalloc` devices); Primary/Secondary/Shared-TSD/Quarantine/checksummed-header architecture; TBI pointer tagging mandatory for `targetSdkLevel >= 30`; MTE 4-bit tags per 16-byte granule (~3% RAM); `SYNC`/`ASYNC`/`ASYMM` modes; `arXiv:2601.11786` (Jan 2026) Pixel 8/9 & AmpereOne overhead measurements (up to 6.64× `SYNC` on Performance core); `MTEscape` (ACM CCS '26) async kernel MTE bypass; Android 16 Advanced Protection MTE enablement; GCC 16 `-fsanitize=memtag`.
- **Open Questions / Gaps for Next Refresh**: Exact Android 17 Scudo `AndroidConfig` size-class and 16 KB page-size decay defaults; production latency impact of `ASYMM` vs. `SYNC` on Pixel 10/Tensor G5+ and Cortex-A320 Armv9.2-A cores.

## Primary Citations

- [AOSP Security — Scudo Hardened Allocator](https://source.android.com/docs/security/test/scudo)
- [AOSP Security — Arm Memory Tagging Extension (MTE)](https://source.android.com/docs/security/test/memory-safety/arm-mte)
- [AOSP Security — Understand MTE Reports (`SEGV_MTESERR`)](https://source.android.com/docs/security/test/memory-safety/mte-reports)
- [AOSP Security — Tagged Pointers & TBI](https://source.android.com/docs/security/test/tagged-pointers)
- [AOSP — Android 11 Release Notes (Scudo Default)](https://source.android.com/docs/whatsnew/android-11-release)
- [ARM MTE Performance in Practice (arXiv:2601.11786, Jan 2026)](https://arxiv.org/pdf/2601.11786)
- [MTEscape: Bypassing Asynchronous Kernel MTE (ACM CCS '26, Nov 2026)](https://hacking.kaist.ac.kr/pubs/2026/kim:mtescape.pdf)
- [EngineersGarage — Where and How Does Arm's MTE Operate (Dec 29, 2026)](https://www.engineersgarage.com/where-and-how-does-arms-memory-tagging-extension-operate/)
- [TeamH4C — How Apple MIE Makes UAF Exploitation Harder vs. Android Scudo/MTE (Oct 2026)](https://h4c.team/en/posts/90)
- [Synacktiv — Behind the Shield: Unmasking Scudo's Defenses](https://synacktiv.com/publications/behind-the-shield-unmasking-scudos-defenses)
- [Scudo Allocator Internals (May 2026)](https://mohandacherir.github.io/Qdiv7/posts/scudo-allocator/)
