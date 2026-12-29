# Arm MTE, HWASan, GWP-ASan, and Cross-Language FFI Sanitizers (2025–2026): Rust, Zig, and Android 16–17 for `id`, `fleet`, and `roc`

- **Status:** Active research synthesis (`research-library-lane3-b146-v1`)
- **Lane:** Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Last Researched:** 2026-12-28
- **Next Refresh:** 2027-03-28
- **Tracking:** `Refs #20785`
- **Relevance:** High — `id` (Android 16–17 JNI/UniFFI/NDK native libraries), `fleet` (Linux AArch64 services & C/Rust FFI boundaries), `launchpad`, and `roc` (Zig compiler + Rust host C-ABI boundary)

## 1. Executive Summary

Memory safety enforcement across native C/C++, Rust `unsafe`, and Zig FFI boundaries has bifurcated into a three-tier runtime stack in 2025–2026: **HWASan** (Hardware-Assisted AddressSanitizer) for CI/debug builds on AArch64, **Arm MTE** (Memory Tagging Extension) in `SYNC` (QA) and `ASYNC` (production/Advanced Protection Mode) on Armv9 devices and AmpereOne Linux servers, and **GWP-ASan / Recoverable GWP-ASan** for fleet-wide production sampling on Android and Linux.

Key 2025–2026 developments verified from primary documentation and upstream releases:

- **Android 16+ Advanced Protection Mode (APM) activates Arm MTE** automatically for supported apps on MTE-capable hardware (Pixel 8+ Tensor G3+ series; reboot required on re-enable), making `android:memtagMode` testing mandatory for native Android apps rather than an optional hardening flag ([Google Android Support](https://support.google.com/android/answer/16339980?hl=en); [ZDNET, Mar 2026](https://www.zdnet.com/article/how-to-turn-on-advanced-protection-android-16-phone/)).
- **HWASan has fully replaced classic ASan on Android `arm64`** (classic ASan is deprecated on Android `arm64` after Android 11): HWASan keeps ~2× CPU and 40–50% code-size overhead while cutting RAM overhead to **10–35% (typical ~15%)**, detects stack use-after-return, supports static binaries, and permits partial DSO sanitization without requiring the host executable to be sanitized ([AOSP HWASan](https://source.android.com/docs/security/test/hwasan); [AOSP Sanitizers, Sep 2026](https://source.android.com/docs/security/test/sanitizers)).
- **Rust sanitizer ergonomics closed two major gaps in 2025–2026:** `-Z sanitizer=hwaddress` now automatically enables `-C target-feature=+tagged-globals` (`rust-lang/rust#148185` / PR `#154677`), eliminating silent global-tagging misconfigurations, and `-Z sanitizer=kernel-hwaddress` (Software Tag-Based KASAN for `arm64`) landed as unstable in Rust `1.96+` ([rust-lang/rust#148185](https://github.com/rust-lang/rust/issues/148185); [LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf)).
- **Cross-language FFI sanitization is moving toward boundary-aware instrumentation:** `SafeFFI` (Oct 2025) demonstrates whole-program LLVM IR sanitization across Rust + C/C++ mixed-language applications, cutting redundant sanitizer checks by up to **98%** at safe/unsafe boundaries while preserving spatial and temporal bug detection ([SafeFFI, arXiv:2510.20688](https://arxiv.org/html/2510.20688)).

---

## 2. Architecture & Runtime Mechanics

### 2.1 Arm MTE (Hardware Memory Tagging Extension)

Armv9's MTE assigns a 4-bit allocation tag to every 16-byte aligned memory granule (`STG` for one granule, `ST2G` for two granules, `DC GVA` for a cacheline) and stores a matching 4-bit address tag in the pointer's top byte via AArch64 Top-Byte-Ignore (TBI). Every load/store checks pointer tag against memory tag in hardware ([Android NDK MTE Guide, Jul 2026](https://developer.android.com/ndk/guides/arm-mte)).

In AOSP, MTE spans five coordinated subsystems ([AOSP Bionic MTE Implementation](https://android.googlesource.com/platform/bionic/+/main/docs/mte.md)):

1. **LLD & ELF metadata:** `lld` emits ELF dynamic sections (or an Android-specific ELF note fallback for static/older binaries), inspectable via `llvm-readelf --memtag`. `-fsanitize-memtag-mode` selects `SYNC` or `ASYNC`, while `-fsanitize-heap` controls Scudo tagging and tag checking.
2. **Bionic & Zygote initialization:** `__libc_init_mte` reads the requested MTE level, invokes `prctl` to configure the Linux kernel, and writes `__libc_shared_globals` so Scudo activates tagging.
3. **Scudo heap tagging:** On `malloc`/`free`, Scudo re-tags 16-byte granules (`memtag.h`) to catch heap buffer overflows and use-after-free.
4. **LLVM stack tagging (`AArch64StackTagging`):** Available since Android 14 QPR3; remaps thread stacks as `PROT_MTE` and allocates a ring-buffer stack history recording PC and frame pointer so `debuggerd` can serialize surrounding granule tags into tombstone protos.
5. **Bootloader & policy control:** Devices expose `mtectrl` (`arm64.memtag.bootctl_supported`, `bootctl_settings_toggle`, `bootctl_device_policy_manager`) and system-service-only Permissive MTE (disables MTE on the faulting thread after reporting and optionally re-arms on a timer).

**Operating Modes:**

- **`SYNC`:** Precise synchronous `SIGSEGV` at the faulting instruction with full tag diagnostics; intended for QA, debug builds, and CI.
- **`ASYNC`:** Asynchronous tag-check fault reporting (checked on kernel entry/exit) with low runtime overhead suitable for production apps and Android 16+ Advanced Protection Mode.

### 2.2 HWASan (Hardware-Assisted AddressSanitizer)

HWASan implements software-assisted pointer tagging on AArch64 using TBI without requiring Armv9 MTE silicon ([LLVM Clang HWASan Design](https://clang.llvm.org/docs/HardwareAssistedAddressSanitizerDesign.html)):

- **Tagging granularity (`TG = 16` bytes) & shadow memory:** Uses an 8-bit tag (`256` possible tag values → `0.4%` flat probability of missing a single invalid access per run) stored in a `1/TG` shadow region (`1/16`th of address space). Short granules store the in-bounds byte count in shadow memory and the tag in the granule's final byte.
- **Stack & global tagging:** Stack frames generate a single `BaseTag` in the prologue and derive per-alloca tags via `ReTag(BaseTag, M)` (e.g., XOR with constant `M`) to avoid register pressure. Tagged globals emit `hwasan_globals` ELF sections concatenated by the linker and enumerated via an ELF note at load time; direct non-GOT addressing requires `-C target-feature=+tagged-globals` so tags do not break AArch64's 4 GB small code model.
- **Fault signaling & IR attribute:** Mismatches trap via `HLT` handled by the HWASan runtime signal handler. LLVM uses a distinct `sanitize_hwaddress` IR attribute (separate from `sanitize_address`) so teams can selectively suppress ASan vs. HWASan per function.
- **ABI & DSO advantage over ASan:** Unlike classic ASan—where loading a sanitized `.so` into an unsanitized host executable fails with unresolved `_asan`/`_sanitizer` symbols—HWASan allows selective per-library sanitization as long as `libc.so` (or Android 14+ `wrap.sh` with `LD_HWASAN=1`) provides the tagged-pointer runtime ([AOSP HWASan](https://source.android.com/docs/security/test/hwasan); [AOSP ASan](https://source.android.com/docs/security/test/asan)).

### 2.3 GWP-ASan & Recoverable GWP-ASan

GWP-ASan samples a small random subset of heap allocations into isolated guard-page-flanked slots, catching heap OOB and UAF in production with negligible CPU cost and a fixed **~70 KiB RAM overhead per process** on Android ([Android NDK GWP-ASan](https://developer.android.com/ndk/guides/gwp-asan)):

- **`android:gwpAsanMode="always"`:** Enables GWP-ASan on every launch (configurable per subprocess via `<process>`). Terminates on fault with allocation/deallocation traces.
- **Recoverable GWP-ASan (default when unspecified):** Activates on ~1% of app launches, emits **at most one** crash report per launch, then disables itself—and intentionally bypasses custom app `SIGSEGV` handlers so crash reporters do not swallow telemetry.
- **Frame-pointer requirement:** 64-bit native code **must** omit `-fomit-frame-pointer` (i.e., compile with `-fno-omit-frame-pointer`) so GWP-ASan can capture allocation and deallocation stack traces.

---

## 3. Comparative Trade-Off Matrix (2025–2026)

| Mechanism                                            | Silicon / Kernel Floor                                                      | Typical CPU Overhead                     | Typical RAM Overhead                     | Bug Classes Caught                                                          | Partial DSO / FFI Compatibility                                    | Primary Role                                        |
| ---------------------------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------- | ---------------------------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------ | --------------------------------------------------- |
| **Classic ASan**                                     | x86_64 / arm64 (deprecated on Android arm64)                                | ~2×                                      | ~2×–3× (redzones + quarantine)           | Heap/stack/global OOB, UAF, double free                                     | Poor: sanitized `.so` requires sanitized host executable           | Desktop/Linux x86_64 CI & fuzzing                   |
| **HWASan**                                           | AArch64 TBI; Linux 4.14+ tagged-address ABI; Android 11+ (`wrap.sh` on 14+) | ~2×                                      | 10%–35% (typical ~15%; 40–50% code size) | Same as ASan + **stack use-after-return** (0.4% miss rate)                  | Strong: per-DSO sanitization & static binaries supported           | Android `arm64` & Linux `arm64` CI/QA               |
| **Arm MTE (`SYNC`)**                                 | Armv9 MTE (Pixel 8+, AmpereOne, `CONFIG_ARM64_MTE=y`)                       | Low–moderate (synchronous traps)         | ~3–6% (granule alignment + tag RAM)      | Heap/stack OOB, UAF (16-byte granule; 1/16 tag collision)                   | Strong: hardware-enforced across all native code in process        | On-device QA & deterministic MTE CI                 |
| **Arm MTE (`ASYNC`)**                                | Armv9 MTE (Android 16+ APM auto-enables for opted-in apps)                  | Minimal (async check on kernel boundary) | ~3–6%                                    | Same as `SYNC`, imprecise PC on fault                                       | Strong: production-safe across mixed native `.so`                  | Production hardening (`android:memtagMode="async"`) |
| **GWP-ASan / Recoverable**                           | Android 11+ (API 30+), Linux/Scudo/snmalloc                                 | Negligible (probabilistic sampling)      | ~70 KiB fixed per process                | Sampled heap OOB, UAF, double free                                          | Seamless: allocator-level, zero recompilation                      | Always-on fleet production telemetry                |
| **Zig `Debug`/`ReleaseSafe` + `ubsan_rt`/`libtsan`** | Cross-platform (LLVM + self-hosted backends)                                | Moderate (bounds/overflow checks)        | Minimal (TSan higher when enabled)       | Int overflow, slice bounds, null/error unwrap, alignment, data races (TSan) | Good for C via `zig cc` (`ubsan_rt.zig` ~22 KB, bundled `libtsan`) | Zig/Roc compiler & C-ABI host testing               |

_Note on evidence quality:_ Overhead ranges for HWASan (~2× CPU, 10–35% RAM, 40–50% code size) and GWP-ASan (~70 KiB fixed RAM) are verified directly from AOSP and Android NDK documentation. MTE production performance varies by microarchitecture and workload; Google explicitly warns in Android Advanced Protection documentation that enabling MTE may cause noticeable device slowdown on some workloads ([Google Android Support](https://support.google.com/android/answer/16339980?hl=en)).

---

## 4. Language & Toolchain Status (Rust, Zig, Android NDK, C-ABI)

### 4.1 Rust (`1.95`–`1.101`, Nightly `-Z sanitizer=*`)

- **Supported flags:** The Rust Unstable Book documents `-Z sanitizer=address`, `hwaddress`, `memtag`, `thread`, `memory`, `leak`, `cfi`, `kcfi`, `dataflow`, `safestack`, and `shadow-call-stack` ([Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)).
- **Automatic `+tagged-globals` fix (2026):** Prior to PR `#154677` (fixing `rust-lang/rust#148185`), Rust users enabling `-Z sanitizer=hwaddress` had to remember `-C target-feature=+tagged-globals` manually; missing it silently broke global variable tagging even in `rustc`'s own test suite. That flag is now automatically implied ([rust-lang/rust#148185](https://github.com/rust-lang/rust/issues/148185)).
- **Kernel HWASan (`Rust 1.96+`):** `-Z sanitizer=kernel-hwaddress` landed as unstable in Rust `1.96` to support Software Tag-Based KASAN on `arm64` Linux kernels alongside `kCFI` (`-Z merge-functions=disabled`) ([LPC 2026 Rust for Linux](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf); [LPC 2026 Security Status](https://lpc.events/event/20/contributions/2393/attachments/2115/4687/LPC26%20-%20Security%20features%20status%20update.pdf)).
- **Custom global allocator hazard:** Rust crates overriding `#[global_allocator]` with `mimalloc` or `jemalloc` bypass Android's `Scudo` MTE/GWP-ASan heap tagging unless the custom allocator itself implements MTE tagging (see [mimalloc v3.7.2 MTE/PAC audit](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md) and [snmalloc 0.7.6 GWP-ASan audit](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)). For Android `.so` builds targeting MTE/GWP-ASan, default to the system `Scudo` allocator (`std::alloc::System`) or gate custom allocators behind a Cargo feature disabled in sanitizer/MTE builds.

### 4.2 Zig (`0.16`–`0.17`) & Roc Host Boundaries

- **Intrinsic vs. LLVM sanitizers:** Zig splits safety checks across two layers ([Zig Sanitizers & Safety](https://factory.com/open-source-wikis/zig?page=features%2Fsanitizers.md)):
  1. **Language-level safety (`Debug` / `ReleaseSafe`):** `Sema` lowers checked arithmetic, slice bounds, optional/error unwraps, alignment checks, and `unreachable` directly into AIR for both LLVM and self-hosted backends, routing failures through `std.builtin.default_panic`.
  2. **Bundled sanitizer runtimes:** Zig ships a compact ~22 KB `lib/ubsan_rt.zig` implementing `__ubsan_handle_*` (used by both `zig cc` C code and Zig backend checks) and bundles upstream LLVM `compiler-rt/lib/tsan/` (`lib/libtsan/`) for `-fsanitize=thread`.
- **FFI gap:** Zig's self-hosted backend does not emit LLVM HWASan/MTE stack-tagging passes; cross-language HWASan/MTE testing across a Zig-compiled Roc binary and a Rust host requires using Zig's LLVM backend (`-fllvm`) or isolating tagging to the C-ABI heap allocator (`Scudo` / `mimalloc` MTE).

### 4.3 Cross-Language FFI Sanitization (`SafeFFI`)

In mixed-language applications (Rust + C/C++ or Rust + Zig), full-program ASan/HWASan unnecessarily instruments memory-safe Rust functions. `SafeFFI` (Oct 2025) operates at the shared LLVM IR level across Rust and C/C++ translation units, pruning redundant checks inside safe Rust while preserving full spatial/temporal sanitization across `unsafe` blocks and C-ABI FFI boundaries—reporting up to **98% fewer sanitizer checks** in evaluation benchmarks ([SafeFFI, arXiv:2510.20688](https://arxiv.org/html/2510.20688)). While still a research prototype (not upstream in `rustc`/LLVM), it validates a key architectural principle: compiling both sides of a C-ABI boundary to compatible LLVM IR enables cross-language ASan/HWASan coverage without ABI mismatches.

---

## 5. Failure Modes & Operational Gotchas

1. **Untagged pointer arithmetic & custom allocators under MTE/HWASan:** Code that stores metadata bits in the top byte of a 64-bit pointer (NaN-boxing, custom tagged pointers, or pointer compression that masks bits `56..63`) collides with AArch64 TBI tags and triggers immediate false-positive `SIGSEGV` crashes under MTE/HWASan.
2. **Missing frame pointers break GWP-ASan and HWASan traces:** Compiling Android `arm64` Rust/C libraries with `-fomit-frame-pointer` (or default Rust `force-frame-pointers=no`) truncates GWP-ASan and HWASan allocation/deallocation backtraces to 1–2 frames. Set `-C force-frame-pointers=yes` for Android release/sanitizer builds (or `HWASAN_OPTIONS=fast_unwind_on_malloc=0` in debug-only runs, accepting high CPU cost).
3. **Shipping `android:memtagMode="async"` without `SYNC` QA:** Android NDK explicitly warns that shipping MTE-enabled apps without testing on MTE hardware can trigger production crashes exclusively on Pixel 8+ / Android 16+ APM users ([Android NDK MTE Guide](https://developer.android.com/ndk/guides/arm-mte)).
4. **Instrumented MTE binaries are non-portable:** Compiling native code with `-fsanitize=memtag -march=armv8-a+memtag` produces binaries that **only** run on MTE-capable silicon; production APKs must rely on manifest-driven `android:memtagMode="async"` (Scudo heap tagging) rather than shipping `-fsanitize=memtag` stack-instrumented `.so` libraries to general Play Store tracks.
5. **Custom `SIGSEGV` crash handlers vs. Recoverable GWP-ASan:** Custom native signal handlers are intentionally skipped for Recoverable GWP-ASan faults; teams relying solely on in-process minidump handlers without Play Console / Android tombstones will miss Recoverable GWP-ASan reports.

---

## 6. Concrete Relevance & Actionable Plan for `developing-today/code`

1. **`id` (Android 16–17 Rust/UniFFI/JNI app):**
   - Add a `debug` manifest overlay (`app/src/debug/AndroidManifest.xml`) setting `android:memtagMode="sync"` (via `tools:replace="android:memtagMode"`) and a `hwasan` build type bundling `wrap.sh` (`LD_HWASAN=1`) for non-MTE Android 14+ test devices.
   - Ensure `RUSTFLAGS="-C force-frame-pointers=yes"` is enabled on `aarch64-linux-android` release builds so Android's default Recoverable GWP-ASan captures actionable Rust/JNI allocation traces.
   - Keep `std::alloc::System` (Scudo) as the allocator on Android builds so MTE heap tagging and GWP-ASan work automatically across JNI/UniFFI `.so` libraries; gate `mimalloc` behind desktop/server targets only.
   - Once `id` passes `SYNC` MTE QA on Pixel 8+/Tensor hardware, opt into `android:memtagMode="async"` in production manifests to align with Android 16+ Advanced Protection Mode.
2. **`fleet` (Linux AArch64 servers & Rust/C FFI services):**
   - Add a nightly CI job running `-Z sanitizer=hwaddress` (taking advantage of automatic `+tagged-globals` in 2026 nightlies) on `aarch64-unknown-linux-gnu` for crates containing `unsafe` FFI bindings (complementing [Miri/BorrowSanitizer](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md) and [LibAFL/Bolero fuzzing](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)).
   - On AmpereOne / Armv9 Linux nodes (`CONFIG_ARM64_MTE=y`), evaluate `ASYNC` MTE or `snmalloc` GWP-ASan for internet-facing `fleet` daemons handling untrusted binary payloads.
3. **`roc` (Zig compiler + Rust host C-ABI boundary):**
   - Audit Roc's erased-callable host ABI and pointer-tagging assumptions (refcount/tag bits) against AArch64 TBI (`bits 56..63`) so Roc+Rust host binaries remain MTE/HWASan-clean on Android and `arm64` Linux.
   - Pair Zig `ReleaseSafe` (`ubsan_rt`) on the Zig side with Rust `-Z sanitizer=address` (x86_64) / `-Z sanitizer=hwaddress` (arm64) in host integration tests.

---

## 7. Related Catalog Entries

- [Android NDK r29 to r31-beta1 & LLDB/APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
- [Android NDK r31-beta1 PAC/BTI, FORTIFY=3 & 16KB Audit](./android-ndk-r31-beta1-linux-arm64-host-clang-r614150-pac-bti-fortify3-jemalloc-16kb-and-riscv64-alignment-audit-2026.md)
- [mimalloc v3.6.1–v3.7.2 MTE/PAC Tagging & Tiered Secure Modes](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)
- [snmalloc 0.7.0–0.7.6 PAC Hardening & GWP-ASan](./snmalloc-070-to-076-and-snmalloc-rs-2025-2026-message-passing-allocator-pac-hardening-gwp-asan-and-vs-mimalloc-jemalloc-2026.md)
- [Miri Tree Borrows & BorrowSanitizer Cross-Language FFI UB Detection](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- [Rust Fuzzing (LibAFL 0.16.1, Bolero 0.13.7, cargo-fuzz) & ABI Parser Fuzzing](./rust-fuzzing-2025-2026-libafl-0161-bolero-0137-and-cargo-fuzz-sand-decoupled-sanitizers-llmp-scaling-kani-unified-harnesses-and-abi-parser-fuzzing-for-id-fleet-and-roc-2026.md)
- [Zig 0.17.0–0.17.1 Migration & ABI Soundness Audit](./zig-0170-and-0171-breaking-migration-abi-soundness-build-server-protocol-and-uring-regression-audit-2026.md)
- [Roc New Zig Compiler ReleaseSafe & Erased-Callable Host ABI](./roc-new-zig-compiler-releasesafe-and-erased-callable-host-abi-2026.md)

## 8. Primary Sources

1. [Arm Memory Tagging Extension (MTE) — Android NDK Guide](https://developer.android.com/ndk/guides/arm-mte) (Jul 8, 2026)
2. [Arm Memory Tagging Extension (MTE) Implementation — AOSP Bionic Docs](https://android.googlesource.com/platform/bionic/+/main/docs/mte.md)
3. [Improve Device Security with Advanced Protection for Android — Google Support](https://support.google.com/android/answer/16339980?hl=en)
4. [How to Enable Advanced Protection on Android 16 — ZDNET](https://www.zdnet.com/article/how-to-turn-on-advanced-protection-android-16-phone/) (Mar 13, 2026)
5. [Hardware-assisted AddressSanitizer (HWASan) — AOSP Security](https://source.android.com/docs/security/test/hwasan)
6. [Sanitizers Overview — AOSP Security](https://source.android.com/docs/security/test/sanitizers) (Sep 30, 2026)
7. [AddressSanitizer (ASan) — AOSP Security](https://source.android.com/docs/security/test/asan)
8. [Hardware-assisted AddressSanitizer Design Documentation — LLVM Clang](https://clang.llvm.org/docs/HardwareAssistedAddressSanitizerDesign.html)
9. [GWP-ASan & Recoverable GWP-ASan — Android NDK Guide](https://developer.android.com/ndk/guides/gwp-asan)
10. [Sanitizer Compiler Flags — The Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html)
11. [Automatically add `-C target-feature=+tagged-globals` when `-Z sanitizer=hwaddress` is used — rust-lang/rust#148185](https://github.com/rust-lang/rust/issues/148185) (Oct 2025 / PR #154677 Apr 2026)
12. [LPC 2026 — Rust for Linux (`-Z sanitizer=kernel-hwaddress` in Rust 1.96+)](https://lpc.events/event/20/contributions/2371/attachments/2229/4895/2026-10-06%20-%20LPC%202026%20-%20Rust%20for%20Linux.pdf) (Oct 6, 2026)
13. [LPC 2026 — Security Features Status Update](https://lpc.events/event/20/contributions/2393/attachments/2115/4687/LPC26%20-%20Security%20features%20status%20update.pdf)
14. [Sanitizers and Safety — Zig Wiki](https://factory.com/open-source-wikis/zig?page=features%2Fsanitizers.md)
15. [SafeFFI: Efficient Sanitization at the Boundary Between Safe and Unsafe Code — arXiv:2510.20688](https://arxiv.org/html/2510.20688) (Oct 23, 2025)
16. [Introduction to Arm Memory Tagging Extensions — Thore Göbel](https://thore.io/posts/2025/09/introduction-to-arm-memory-tagging-extensions/) (Sep 16, 2025)
17. [Memory Tagging Extension in 2025 — Hardware & AmpereOne Checklist](https://medium.com/@e.blumbergs/memory-tagging-extension-in-2025-what-actually-works-what-kinda-works-and-whats-still-meh-b79a37c4be94) (Oct 15, 2025)
