# Android 17 ART Runtime Performance Architecture (2025–2026): Generational `userfaultfd` CMC GC, Time-Based GC Triggering, `DeliQueue` Lock-Free `MessageQueue`, `MemoryLimiter:AnonSwap`, and Rust `jni-rs`/`UniFFI` Guardrails for `id` Android

- **Catalog Lane**: Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Status**: Active Reference Deep-Dive (Verified December 29, 2026)
- **Tracking**: `Refs #20785`
- **Baseline Milestones**: **Android 16 QPR2** (Dec 2, 2025, Generational CMC GC), **Android 17** (Jun 16, 2026, `DeliQueue` lock-free `MessageQueue` for `targetSdk >= 37` & per-app `MemoryLimiter:AnonSwap`), **Dec 17, 2026** ART **Time-Based Garbage Collection Triggering** deep-dive, and **Google Play System Updates** backporting ART GC/compiler improvements to **Android 12 (API 31)+**.

## Executive Summary

In 2025–2026, Android Runtime (ART) and Android 17 overhauled four foundational runtime mechanisms that directly govern 120 Hz (`8.3 ms`) frame pacing, background memory survival, and native Rust/JNI interop for `id` Android:

1. **Generational Concurrent Mark-Compact (`CMC`) on Linux `userfaultfd` (Android 16 QPR2 -> Android 17 -> Android 12+ Mainline)**: Builds young-generation collection on top of ART's `userfaultfd`-based CMC compactor (eliminating Concurrent Copying's read-barrier overhead), reducing GC CPU usage, application-thread interference, and peak RSS across over a billion API 31+ devices via Google Play System Updates ([Android 16 QPR2, Dec 2, 2025](https://android-developers.googleblog.com/2025/12/android-16-qpr2-is-released.html); [Android 17 is here, Jun 16, 2026](https://android-developers.googleblog.com/2026/06/Android-17.html); [Blackburn — ISMM 2026](https://www.steveblackburn.org/pubs/papers/ovc-ismm-2026.pdf)).
2. **Time-Based Garbage Collection Triggering (Android 17 optional OEM feature, documented Dec 17, 2026)**: Replaces static utilization heuristics with a dynamic CPU-vs-memory equilibrium (`cpu_cost_of_gc / time_since_gc = bytes_allocated_since_gc / total_device_memory`), expanding heap headroom during allocation bursts and shrinking automatically when idle—while strongly penalizing apps that call `System.gc()` or inspect `Runtime.freeMemory()` ([How it works: time-based GC triggering, Dec 17, 2026](https://developer.android.com/blog/posts/time-based-garbage-collection-triggering)).
3. **`DeliQueue` Lock-Free `MessageQueue` (`targetSdk >= 37`)**: Replaces Android's legacy single-lock `MessageQueue` with an **O(1) lock-free Treiber stack** for producer insertions paired with a **Looper-exclusive Min-Heap** for dispatch, eliminating priority-inversion UI stalls caused by preempted `THREAD_PRIORITY_BACKGROUND` threads—at the cost of breaking private-field reflection on `MessageQueue` ([Under the hood: Android 17's lock-free MessageQueue, Feb 17, 2026](https://developer.android.com/blog/posts/under-the-hood-android-17-lock-free-message-queue)).
4. **Per-App Dynamic Memory Enforcement (`MemoryLimiter:AnonSwap`) & Play 25% R8 Floor**: Exceeding dynamic memory budgets (`anonymous RSS + swap`) progressively forces pages into **zRAM** (CPU decompression jank) and then terminates the process with `ApplicationExitInfo` `REASON_OTHER` (`"MemoryLimiter:AnonSwap"`), while Google Play enforces a **>= 25% R8/DEX optimization coverage** floor ([Preparing for broader memory limits, Aug 19, 2026](https://developer.android.com/blog/posts/preparing-your-app-for-broader-memory-limits); [Reducing memory usage, Aug 26, 2026](https://developer.android.com/blog/posts/elevating-app-quality-reducing-memory-usage-and-improving-device-migration)).

## 1. Generational `userfaultfd` CMC & Time-Based GC Triggering

### From Concurrent Copying (CC) to Generational `userfaultfd` CMC

ART's older Concurrent Copying (CC) collector imposed read-barrier instructions on every heap reference load. ART's **Concurrent Mark-Compact (CMC)** collector instead uses Linux **`userfaultfd`** (rather than `SIGSEGV`) to trap accesses to pages undergoing concurrent compaction, removing the read barrier and lowering memory overhead ([Blackburn — ISMM 2026](https://www.steveblackburn.org/pubs/papers/ovc-ismm-2026.pdf)). In **Android 16 QPR2** and **Android 17**, ART added **generational collection** to CMC so short-lived objects (Compose recomposition allocations, transient strings, iterators) are reclaimed in cheap young-generation passes while `.art` and framework image pages remain charged to Zygote's cgroup as an immune space ([Android 16 QPR2](https://android-developers.googleblog.com/2025/12/android-16-qpr2-is-released.html); [System memory budgets, Dec 19, 2026](https://source.android.com/docs/core/perf/system-memory-budgets)).

### Time-Based GC Triggering (Dec 17, 2026)

Traditional utilization triggers force a painful trade-off on `heapstartsize`: too small causes startup GC jank; too large strands unreachable objects in idle apps. Android 17's optional **time-based triggering** balances GC CPU fraction against unreachable-object device memory fraction automatically ([Time-based GC triggering, Dec 17, 2026](https://developer.android.com/blog/posts/time-based-garbage-collection-triggering)):

- **Equilibrium equation**: `cpu_cost_of_gc / time_since_gc = bytes_allocated_since_gc / total_device_memory`, yielding `threshold = 0.5 × cpu_cost_of_gc × total_device_memory`.
- **Idle shrinking**: After startup, the target footprint steps down to 25% of growth limit for 8 seconds, then down to `heapstartsize`, triggering a cleanup collection 8–28 seconds later even if the app stops allocating.
- **Collection selection**: After a full collection, ART defaults to a young collection and stays on young collections as long as their throughput outpaces full collections—with **no tuning knobs** beyond `heapsize` and `heapgrowthlimit`.
- **Anti-patterns that break it**: Calling `System.gc()` or `Runtime.gc()` forces an expensive **full compacting collection** that bypasses time-based efficiency; inspecting `Runtime.totalMemory()` or `Runtime.freeMemory()` to predict GC timing is now explicitly discouraged.

## 2. `DeliQueue`: Lock-Free `MessageQueue` (`targetSdk >= 37`)

| Dimension | Legacy `MessageQueue` (API <= 36) | Android 17 `DeliQueue` (`targetSdk >= 37`) |
| --- | --- | --- |
| **Synchronization** | Single monitor lock protecting the sorted linked list | **Lock-free Treiber stack** for producer pushes (`O(1)` for calling thread) + **Looper-exclusive Min-Heap** (zero locks on Looper) ([Android Developers Blog, Feb 17, 2026](https://developer.android.com/blog/posts/under-the-hood-android-17-lock-free-message-queue)) |
| **Priority-inversion risk** | High: a preempted `THREAD_PRIORITY_BACKGROUND` thread holding the lock can stall the UI thread > 18 ms | Eliminated on insertion path; producers never block the Looper or each other |
| **Microarchitectural tuning** | Standard Java comparator branches | Branchless ARM64 `cset`/`cneg` comparison verified via `LLVM-MCA` (single `b.le` short-circuit on `when` before `insertSeq`) |
| **Compatibility hazard** | Third-party SDKs/test frameworks often reflect on private `mMessages` | **Private-field/method reflection on `MessageQueue` breaks** on `targetSdk >= 37` |

## 3. Android 17 Memory Limits (`MemoryLimiter:AnonSwap`) & Play Quality Floors

Android 17 enforces per-app dynamic memory limits tracked in Android Vitals as **anonymous RSS + swap** (private heap, native Rust/C++ `malloc`/allocator pages, and compressed zRAM swap—excluding file-backed code/assets) ([Preparing for broader memory limits, Aug 19, 2026](https://developer.android.com/blog/posts/preparing-your-app-for-broader-memory-limits); [Notes from Google Play 2026, Dec 16, 2026](https://developer.android.com/blog/posts/notes-from-google-play-2026)):

1. **Stage 1 — zRAM Swapping**: Reaching the app budget forces anonymous pages into zRAM, adding CPU compression/decompression latency and UI jank.
2. **Stage 2 — OS Termination**: Exceeding the zRAM threshold kills the process; field telemetry surfaces `ApplicationExitInfo.getReason() == REASON_OTHER` with `getDescription()` containing **`"MemoryLimiter:AnonSwap"`**.
3. **Automated Diagnostics**: Apps can register trigger-based heap-dump profiling via `TRIGGER_TYPE_ANOMALY` and `TRIGGER_TYPE_OOM`, and test locally using Android 17 Memory Limiter `adb` commands.
4. **Play 2026 Optimization Floor**: Apps published on Google Play must meet a **minimum 25% coverage** across DEX optimization, shrinking, and obfuscation (e.g., R8) and avoid retaining bitmaps in background/cached states ([Reducing memory usage, Aug 26, 2026](https://developer.android.com/blog/posts/elevating-app-quality-reducing-memory-usage-and-improving-device-migration)).

## 4. Rust `jni-rs` / `UniFFI` & Native-Memory Implications for `id` Android

1. **Native Rust allocations count 1:1 against `MemoryLimiter:AnonSwap`**: ART's Generational CMC GC cannot reclaim native Rust heap buffers (Iroh/QUIC buffers, SQLite/Turso page caches, image decoders, allocator arenas). Bound native caches explicitly and flush/shrink them on `ComponentCallbacks2.onTrimMemory` so backgrounded `id` processes avoid zRAM thrash and `MemoryLimiter:AnonSwap` kills.
2. **Never hold `GetPrimitiveArrayCritical` across blocking Rust/FFI work**: In AOSP ART (`runtime/gc/heap.cc`), active `GetPrimitiveArrayCritical` regions disable GC, stalling CMC compaction and causing allocation pauses across other threads ([AOSP `heap.cc`](https://android.googlesource.com/platform/art/+/master/runtime/gc/heap.cc)). Copy small buffers or use direct `ByteBuffer` (`GetDirectBufferAddress`) for long-lived Rust/UniFFI zero-copy I/O instead of critical array pins.
3. **Audit `MessageQueue` reflection before bumping `targetSdk` to 37**: Scan Gradle dependencies (test harnesses, APM/crash SDKs, legacy UI libraries) for reflective access to `android.os.MessageQueue` private fields/methods before targeting Android 17 (`DeliQueue`), and verify `id` main-thread lock contention with Perfetto `MessageQueue` tracing.
4. **Eliminate explicit `System.gc()` & enforce R8 >= 25%**: Remove any `System.gc()` / `Runtime.gc()` calls from Kotlin/Java wrappers (they defeat Android 17 time-based triggering), verify `ApplicationExitInfo` logging captures `"MemoryLimiter:AnonSwap"`, and keep R8 full-mode shrinking active to clear Play's 25% DEX floor.

## 5. Fact vs. Claim vs. Open Gaps

- **Verified primary facts**: Generational CMC GC in Android 16 QPR2 (Dec 2, 2025) and Android 17 (Jun 16, 2026) backported to Android 12+ via Play System Updates; `userfaultfd` CMC architecture (ISMM 2026; AOSP `runtime.h`/`heap.cc`); Dec 17, 2026 time-based GC triggering equilibrium formula and `System.gc()` caveat; Feb 17, 2026 `DeliQueue` Treiber stack + Min-Heap for `targetSdk >= 37` and private-field reflection break; Aug 19 & Aug 26, 2026 `MemoryLimiter:AnonSwap`, `TRIGGER_TYPE_ANOMALY`, and Play 25% DEX optimization floor (`developer.android.com/blog`, `android-developers.googleblog.com`, `source.android.com`).
- **Open gap / next refresh**: Measure `id` Android anonymous RSS + zRAM footprint under `MemoryLimiter` `adb` stress testing with Rust `mimalloc` vs. system Bionic `scudo` allocator, and track Android's Dec 29, 2026 quantum-era network stack (`P-384` / `ML-DSA` private trust anchors / Merkle Tree Certificates) for `id` TLS/QUIC pinning.

## Related Catalog Articles

- [Android 17 ART, 16KB Page Size & Rust JNI ABI](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
- [Android R8 Full Mode, `repackageclasses` & ART DEX Layout Optimization](./android-r8-full-mode-repackageclasses-and-art-dex-layout-optimization-for-id-android-2026.md)
- [Android Jetpack Benchmark 1.4–1.6, Baseline/Startup Profiles & `ArtMetric`](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
- [Android NDK r28–r29, `cargo-ndk` 4.1.2 & 16KB Allocator/zRAM Rules](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [`jni-rs` 0.22.0–0.22.5 (`AttachGuard`, Pending Exception UB & MUTF-8) vs. UniFFI/Diplomat](./jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
- [Perfetto v59 Agent Mode, Callstack Flamecharts & Reboot Traces](./perfetto-v59-agent-mode-callstack-flamecharts-reboot-traces-and-otel-profiling-2026.md)
- [`llvm-mca`, `cargo-show-asm`, `uiCA` & `OSACA` Microarchitectural Throughput Analysis](./llvm-mca-cargo-show-asm-uica-and-osaca-2025-2026-static-microarchitectural-throughput-port-pressure-and-simd-analysis-for-rust-zig-and-openblas-2026.md)
- [Rust Allocators 2026 (`jemalloc`, `mimalloc` v3, `dhat` & RSS Trade-Offs)](./rust-allocators-2026-meta-unarchives-jemalloc-mimalloc-v3-pprof-dhat-and-musl-glibc-rss-tradeoffs-2026.md)
