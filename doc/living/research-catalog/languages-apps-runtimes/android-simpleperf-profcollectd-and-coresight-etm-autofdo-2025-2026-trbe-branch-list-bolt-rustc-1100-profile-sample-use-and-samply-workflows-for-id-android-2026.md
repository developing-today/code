# Android `simpleperf`, `profcollectd` & ARM CoreSight ETM AutoFDO (2025–2026): TRBE, Branch-List Injection, `llvm-bolt`, `rustc 1.100` `profile-sample-use`, and `samply` Workflows for `id` Android & NDK Rust

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 3 — Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **License Verification**: AOSP `simpleperf` & `profcollectd` (`Apache-2.0`), `google/autofdo` (`Apache-2.0`), `rustc` (`MIT OR Apache-2.0`)

---

## 1. Executive Summary

While **Baseline Profiles** and **R8 DEX Layout Optimization** optimize Kotlin/ART bytecode startup on Android (see [Android R8 Full Mode & Baseline Profiles](./android-r8-full-mode-baseline-and-startup-profiles-dex-layout-optimization-agp-9-macrobenchmark-and-jni-rust-app-startup-2026.md)), native Rust/C++ `.so` libraries loaded via JNI/UniFFI (`aarch64-linux-android`) receive **zero** code-layout or branch-prediction benefit from ART profiles. Bridging that gap requires **hardware-assisted native profiling** via Android's **`simpleperf`** (NDK & AOSP), background **ARM CoreSight ETM** collection via **`profcollectd`**, and **Sample-Based Profile-Guided Optimization (AutoFDO)** + **post-link layout optimization (`llvm-bolt`)** ([AOSP `collect_etm_data_for_autofdo.md`](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main/doc/collect_etm_data_for_autofdo.md), [Android NDK Simpleperf Guide](https://developer.android.com/ndk/guides/simpleperf)).

Two 2025–2026 milestones make this pipeline directly actionable for **`developing-today/code`** (`id` Android + Rust `jniLibs`):

1. **Rust `1.100` stabilized `profile-sample-use` (`-C profile-sample-use`) for AutoFDO** ([LPC 2026 — Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf), [The rustc book — Codegen Options](https://doc.rust-lang.org/rustc/codegen-options/index.html?highlight=lto)), letting Rust NDK libraries consume hardware-sampled AutoFDO profiles without maintaining slow, bloated instrumented PGO builds on mobile devices.
2. **AOSP `simpleperf inject` natively outputs both AutoFDO branch lists and `llvm-bolt` profiles** (with `-z` compression and `--decode-etm` ~98% size reduction), while Android 15/16 (`android15-6.6` / `android16-6.12`) standardized ARMv8.4 Self-Hosted Trace and ARMv9 **TRBE** support across kernels ([AOSP `simpleperf` ETM Doc](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/mirror-goog-main-prebuilts/doc/collect_etm_data_for_autofdo.md)).

---

## 2. Architecture: `simpleperf`, ARM CoreSight ETM, TRBE & `profcollectd`

### 2.1 PMU Sampling vs. CoreSight ETM Hardware Instruction Tracing

- **PMU Sampling (`simpleperf record` / `app_profiler.py`)**: Uses ARM PMU hardware counters (`cpu-cycles`, `cache-misses`, `cpu-clock`) to sample call stacks on **any Android device** (including non-rooted retail devices for `profileable` release builds on Android >= Q) ([Android NDK Simpleperf](https://developer.android.com/ndk/guides/simpleperf), [Mozilla Firefox Simpleperf Guide](https://firefox-source-docs.mozilla.org/performance/profiling_with_simpleperf.html)).
- **ARM CoreSight ETM (Embedded Trace Macrocell)**: ARM64's hardware instruction-stream tracer—the architectural counterpart to x86 **LBR (Last Branch Record)**—capturing exact branch sequences per CPU for **AutoFDO** and **`llvm-bolt`** ([AOSP ETM Doc](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main/doc/collect_etm_data_for_autofdo.md)).
- **Hardware & Firmware Gating**:
  - On pre-ARMv8.4 CPUs, ETM is treated as an **external debug interface** (like JTAG), often disabled by fuse on retail `user` builds and requiring explicit bootloader enablement (e.g., Pixel EVT/DVT dev units starting with Pixel 4).
  - On **ARMv8.4+ (Self-Hosted Trace)** and **ARMv9 (TRBE — Trace Buffer Extension)**, Trusted Firmware-A enables non-secure kernel access via `ENABLE_SYS_REG_TRACE_FOR_NS` and `ENABLE_TRBE_FOR_NS`, while Android 6.x+ kernels (`android15-6.6`, `android16-6.12`) ship the CoreSight drivers (`drivers/hwtracing/coresight`) ([AOSP ETM Doc](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main/doc/collect_etm_data_for_autofdo.md)).
- **`profcollectd` Background Daemon**: AOSP's periodic ETM collector (`platform/system/extras/profcollectd`, `userdebug`/`eng` builds only) captures short ETM bursts in the background (~16–40 ms overhead to disable ETM and copy a 4 MB buffer) for fleet-wide system/app AutoFDO aggregation ([AOSP `profcollectd` diff](https://android.googlesource.com/platform/system/extras/+/68fdbfda4a106c74984eafd1beb263efeacbca75%5E2..68fdbfda4a106c74984eafd1beb263efeacbca75/), [awesome-pgo](https://github.com/zamazan4ik/awesome-pgo/blob/main/article/article.md)).

### 2.2 ETM Bandwidth, Storage Compression & `simpleperf inject` Pipeline

Raw ETM instruction streams generate ~**40 MB/s** by default into a **4 MB** kernel aux buffer (`--aux-buffer-size`), flushed every **100 ms** (`--etm-flush-interval` / `--aux-flush-interval`) ([AOSP ETM Doc](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/mirror-goog-main-prebuilts/doc/collect_etm_data_for_autofdo.md)):

| Stage                           | Command / Option                                                                        | Compression / Purpose                                                                                                                                                                                        |
| ------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **1. Record / Compress**        | `-z` or `--decode-etm`                                                                  | `-z` cuts storage by **~75%**; `--decode-etm` decodes before writing, cutting storage by **~98%**                                                                                                            |
| **2. Intermediate Branch List** | `simpleperf inject --output branch-list -o branch_list.data`                            | Compact, mergeable intermediate representation (`-i b1.data,b2.data,...`); supports `-z`                                                                                                                     |
| **3a. AutoFDO Profile**         | `simpleperf inject --symdir <syms> -i branch_list.data` → `create_llvm_prof`            | Splits per-binary branch counts and produces LLVM sample profile for Clang / **`rustc -C profile-sample-use`**                                                                                               |
| **3b. `llvm-bolt` Profile**     | `simpleperf inject -i perf.data --output bolt -o perf_inject_bolt.data --symdir <syms>` | Generates BOLT branch profile; target `.so` must retain unstripped symbols + `--emit-relocs` (`-q`) (compare [BOLT & ARM64 BTI Audit](./bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter.md)) |

---

## 3. Practical Rust & Android NDK Profiling Workflows (`app_profiler.py` + `samply`)

For day-to-day performance engineering on **`id` Android** (even on stock non-rooted retail devices without ETM access), pairing **NDK `simpleperf`** with **`samply`** provides the highest-leverage workflow ([Mozilla Firefox Simpleperf Guide](https://firefox-source-docs.mozilla.org/performance/profiling_with_simpleperf.html), [Meta Horizon OS Simpleperf Docs](https://developers.meta.com/vr/documentation/native/android/ts-simpleperf/)):

1. **Build `profileable`, Not `debuggable`**: Mark release builds `<profileable android:shell="true" />` (Android >= Q) with optimizations enabled and unstripped host `.so` symbols preserved (compare [NDK r29–r31 Symbolication](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md) and [BlazeSym Split DWARF & GSYM](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)). Debuggable builds inject ART startup overhead that distorts profiles.
2. **Capture On-CPU & Off-CPU Traces**:
   - Standard DWARF callgraph (works across ARM64 Rust + ART/Java frames): `python <ndk>/simpleperf/app_profiler.py --disable_adb_root --app <pkg> -r "-g --duration 15 -e cpu-cycles,cache-misses"`.
   - Off-CPU / blocking analysis (locks, JNI/Iroh async stalls, rooted or shell-permitted): `--trace-offcpu -e cpu-clock`.
3. **Inspect via `samply` or `simpleperf report`**:
   - Quick triage: `simpleperf report --sort dso` → `simpleperf report --dsos libid_core.so --sort symbol` → `simpleperf report --sort tid,comm` ([Android NDK Simpleperf](https://developer.android.com/ndk/guides/simpleperf)).
   - Interactive flamegraphs: import `perf.data` into **`samply`** with `--symbol-dir <target/aarch64-linux-android/release>` to open in the Firefox Profiler UI ([Mozilla Simpleperf Guide](https://firefox-source-docs.mozilla.org/performance/profiling_with_simpleperf.html)).

---

## 4. Failure Modes, Gotchas & Platform Constraints

1. **Silent Empty `simpleperf inject` on `trace_id` Mismatch**: CoreSight expects `trace_id = 0x10 + cpu * 2` (per Linux `coresight-pmu.h`). Vendor kernels with custom `trace_id` formulas cause `simpleperf inject` to silently emit empty output ([AOSP ETM Doc](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main/doc/collect_etm_data_for_autofdo.md)).
2. **4 MB Contiguous RAM OOM Without `arm,scatter-gather`**: Without an IOMMU, ETR requests 4 MB of physically contiguous RAM; missing the `arm,scatter-gather` device-tree flag triggers OOM failures during ETM capture.
3. **Subprocess Blind Spot in App Mode**: `app_profiler.py -p <pkg>` attaches only to processes already running when profiling starts and **does not follow newly spawned subprocesses** (unlike system-wide `-a` on rooted devices) ([Mozilla Simpleperf Guide](https://firefox-source-docs.mozilla.org/performance/profiling_with_simpleperf.html)).
4. **DWARF (`-g`) vs. Frame-Pointer (`--call-graph fp`) Unwind Trade-Off**: `--call-graph fp` gives deeper stacks and JIT unwinding at lower overhead, but **cannot unwind Java/ART frames**; `-g` unwinds mixed Kotlin/JNI/Rust stacks at higher sample-buffer cost.
5. **Android First-Loadable-Segment AutoFDO Check & BOLT Binary Size**: Historically, `google/autofdo` assumed the first `PT_LOAD` ELF segment was executable (which Android binaries often violate; `simpleperf inject` works around this) ([AOSP `simpleperf` commit diff](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main%5E%21/)). Likewise, applying `llvm-bolt` to mobile `.so` libraries requires measuring APK size and 16 KB ELF page-alignment impact (see [Android NDK & 16 KB Enforcement](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)).

---

## 5. Concrete Relevance to `id` Android, Fleet & Nix Toolchains

1. **Two-Tier Optimization Strategy for `id` Android**:
   - **Tier 1 (Every Developer & CI Macrobenchmark)**: Pair [Jetpack Macrobenchmark](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md) (for Kotlin/ART Baseline Profiles) with **`simpleperf` + `samply`** on `profileable` release builds to catch Rust JNI/UniFFI hot loops, cache misses (`-e cache-misses`), and off-CPU lock contention.
   - **Tier 2 (Release AutoFDO on ETM/TRBE Lab Hardware)**: Capture ETM branch lists (`--decode-etm` → `simpleperf inject --output branch-list`) on ARMv8.4+/ARMv9 dev hardware and feed them into **`rustc -C profile-sample-use`** (stabilized in Rust `1.100`) to optimize hot Rust crypto/networking/UI paths in `libid_core.so` without instrumented-PGO build complexity.
2. **Preserve Unstripped `.so` & Optional `--emit-relocs` in Release Artifact Pipelines**: Keep unstripped `aarch64-linux-android` symbols (and test `-C link-arg=-Wl,--emit-relocs` on `llvm-bolt` experiments) alongside stripped Play Store APKs so both `simpleperf inject` and `blazesym` crash symbolication work deterministically.
3. **Avoid `debuggable` Profiling Distortion**: Enforce a dedicated `benchmark`/`profileable` Gradle build type (`<profileable android:shell="true"/>`) in `id` Android so `simpleperf` traces reflect real [Android 17 ART](./android-17-art-runtime-performance-2026-generational-cmc-time-based-gc-deliqueue-lock-free-messagequeue-and-memory-limiter-anonswap-for-id-2026.md) + Rust release performance.

---

## 6. Related Entries in This Catalog

- [Android NDK r28–r29 & `cargo-ndk` 16 KB Alignment & Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
- [Android NDK r29–r31 Beta 1, `ndk-stack` & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [Android Jetpack Benchmark 1.4–1.6, Baseline Profiles & R8](./android-jetpack-benchmark-14-to-16-alpha04-baseline-startup-profiles-artmetric-and-r8-optimization-2026.md)
- [Android R8 Full Mode, Baseline/Startup Profiles & JNI Rust Startup](./android-r8-full-mode-baseline-and-startup-profiles-dex-layout-optimization-agp-9-macrobenchmark-and-jni-rust-app-startup-2026.md)
- [Android 17 ART Runtime Performance & Memory Limiter](./android-17-art-runtime-performance-2026-generational-cmc-time-based-gc-deliqueue-lock-free-messagequeue-and-memory-limiter-anonswap-for-id-2026.md)
- [BlazeSym 0.2.7 Split DWARF, GSYM & Nix `debuginfod` Symbolication](./blazesym-027-split-dwarf-dwp-limits-gsym-and-nix-debuginfod-symbolication-for-rust-android-and-fleet-2026.md)
- [BOLT, BRAY Tracing & ARM64 BTI Release Audit (Starter)](./bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter.md)

## 7. Primary Sources

- AOSP & Android Official Docs — [Collect ETM data for AutoFDO (`simpleperf/doc/collect_etm_data_for_autofdo.md`)](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/main/doc/collect_etm_data_for_autofdo.md), [AOSP ETM & Android 15/16 Kernel DDK Guide](https://android.googlesource.com/platform/prebuilts/simpleperf/+/refs/heads/mirror-goog-main-prebuilts/doc/collect_etm_data_for_autofdo.md), [Android NDK Simpleperf Guide (Mar 2026)](https://developer.android.com/ndk/guides/simpleperf), [AOSP `simpleperf` Demo & `app_profiler.py` README](https://android.googlesource.com/platform/system/extras/+/main/simpleperf/demo/README.md), and [AOSP `profcollectd` Overhead Diff](https://android.googlesource.com/platform/system/extras/+/68fdbfda4a106c74984eafd1beb263efeacbca75%5E2..68fdbfda4a106c74984eafd1beb263efeacbca75/).
- Rust AutoFDO & Profiling Workflows — [LPC 2026 — Rust for Linux (`profile-sample-use` stabilized in Rust 1.100, Oct 2026)](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf), [The rustc book — Codegen Options (`profile-sample-use`)](https://doc.rust-lang.org/rustc/codegen-options/index.html?highlight=lto), [Mozilla Firefox Source Docs — Profiling on Android with `simpleperf` & `samply`](https://firefox-source-docs.mozilla.org/performance/profiling_with_simpleperf.html), [Meta Horizon OS — Simpleperf CPU Profiling](https://developers.meta.com/vr/documentation/native/android/ts-simpleperf/), and [`awesome-pgo` Android/AutoFDO Survey (Nov 2026)](https://github.com/zamazan4ik/awesome-pgo/blob/main/article/article.md).
