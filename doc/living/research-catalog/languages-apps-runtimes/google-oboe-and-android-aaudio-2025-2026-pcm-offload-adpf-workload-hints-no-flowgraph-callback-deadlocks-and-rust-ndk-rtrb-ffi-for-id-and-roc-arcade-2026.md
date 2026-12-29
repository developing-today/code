# Google `Oboe` (`1.10.0`–`1.11.2`, 2025–2026) & Android `AAudio`: PCM Offload, ADPF Workload Hints, Flowgraph-Free Builds, Callback Deadlocks & Rust `ndk`/`rtrb` FFI for `id` and `roc-arcade`

- **Status**: Living Research Entry (Producer-complete, statically audited)
- **Category**: Languages, Apps & Runtimes (`doc/living/research-catalog/languages-apps-runtimes/`)
- **Last Verified**: 2026-12-27
- **Related Issues**: `Refs #20785`, `Refs #28437`
- **Companion Entries**:
  - [Android 16 KB Page-Size Enforcement (2025–2027), NDK r28 ELF Alignment & Rust/Zig `.so` Packaging](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [Android NDK r28–r29 & `cargo-ndk 4.12`: Feb 2027 16 KB Enforcement, Allocator/ZRAM Rules & Rust `jniLibs`](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [Android NDK r29–r31 Beta 1 (API 37), Clang & LLDB APK Fixes](./android-ndk-r29-to-r31-beta1-api37-clang-r574158c-ndk-stack-and-lldb-apk-fixes-2026.md)
  - [Android 17 ART, 16 KB Page Size & Rust JNI ABI](./android-17-art-16kb-page-size-and-rust-jni-abi-2026.md)
  - [`jni-rs` `0.22.0`–`0.22.5`: `AttachGuard`, Pending-Exception UB & Android MUTF-8 vs. UniFFI/Diplomat](./jni-rs-0220-to-0225-2026-attachguard-pending-exception-ub-bind-java-type-android-mutf8-and-vs-uniffi-diplomat-for-id-android-2026.md)
  - [`rndk 0.25` & `cargo-rapk` vs. `cargo-ndk 4.12` + Gradle Pure-Rust Android APK Packaging](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)
  - [UniFFI `0.32` & Diplomat `0.17` Rust FFI Refresh](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)

## Executive Summary

On Android, deterministic low-latency audio—whether for `roc-arcade` synthesizers, `Super` / `Launchpad` interactive media, or real-time voice/streaming apps—sits at a strict native ABI and real-time scheduling boundary. Across 2025–2026, **Google `Oboe`** (Apache-2.0, `1.10.0` → `1.11.2`, latest release November 23, 2026; [`google/oboe`](https://github.com/google/oboe), [`google/oboe` Releases](https://github.com/google/oboe/releases/), [SourceForge Mirror `1.11.2`](https://sourceforge.net/projects/oboe.mirror/)) evolved significantly alongside **Android 15–17 `AAudio`** and **Android XR**:

1. **Critical Lifecycle & Lock-Free Hotfixes (`1.11.1`–`1.11.2`, Nov 23, 2026)**: Fixed a use-after-free (`#2444`) while restoring lock-free AAudio data callbacks, and changed stream destruction so releasing the last `shared_ptr` reference to an open AAudio stream now closes it and blocks waiting for running callbacks (`#2446`)—creating an immediate **deadlock hazard** if callers drop the last stream handle while holding a mutex shared with the audio callback.
2. **Power, Size & Performance Primitives (`1.10.0`–`1.11.0`, Sep 2026)**: Added **PCM offload** (Google-reported ~30% battery savings, `#2165`), compressed `MP3`/`AAC_LC` offload (`#2188`), `flushFromFrame` (`#2271`), offload speed/pitch parameters (`#2279`), partial data callbacks for large offload buffers (`#2304`), **ADPF workload hints** (`notifyWorkloadIncrease`/`Spike`/`Reset`, `#2214`), MMAP policy queries (`#2167`), `AAudioStream_getDeviceIds` (`#2184`), **16 KB page-size compilation** (`#2126`), and a **no-Flowgraph CMake compile flag** (`#2302`) that cuts Oboe binary size by ~50% (author-reported).
3. **Android 17 & Android XR Readiness**: `SpatializationBehavior::Auto` became the default in `1.11.2` (`#2421`) so **Android XR** can spatialize 2D panel app audio (with `SpatializationBehavior::Never` still selectable on API 32+ AAudio), Android 17 unit test failures were fixed (`#2422`), and **Ambisonic (ACN) channel masks** landed for API 38 (`#2454`).
4. **Rust Native Boundary (`ndk::audio` vs. `oboe` C++ Wrapper)**: On `minSdk >= 26`, a Rust `cdylib` can call `libaaudio.so` directly via the `ndk` crate with **zero C++ runtime (`libc++_shared.so`) dependency**, reserving Oboe for `< minSdk 26` compatibility or Oboe's OEM-specific Android device workarounds ([Low Latency Rust Audio on Android, Sep 25, 2026](https://www.davthecoder.com/blog/low-latency-audio-dsp-rust-android-aaudio-oboe)).

## Architecture & Trade-Off Matrix: Direct `libaaudio.so` vs. Google `Oboe` (`1.11.2`)

| Dimension                      | Direct `libaaudio.so` (Rust `ndk::audio`)                               | Google `Oboe` `1.11.2` (C++ Prefab/AAR or Rust `oboe` crate)                                                                                                    |
| :----------------------------- | :---------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **License**                    | Android NDK system library (`libaaudio.so`)                             | **Apache-2.0** (`google/oboe`)                                                                                                                                  |
| **Minimum SDK**                | API 26 (`Android 8.0+`; API 27+ recommended for AAudio stability)       | API 16+ (OpenSL ES fallback on API 16–26; AAudio on API 27+; samples bumped to `minSdk 24` in `#2458`)                                                          |
| **Runtime / Binary Footprint** | **Zero C++ STL** (`libc++_shared.so` not needed)                        | Requires C++ runtime; `-DOBOE_ENABLE_FLOWGRAPH=OFF` (`#2302`) trims ~50% binary size (author-reported) when custom resampling isn't needed                      |
| **16 KB Page Alignment**       | Controlled directly by Rust/LLD linker flags                            | Built with 16 KB page sizes upstream (`#2126`, `#2084`, `#2086`)                                                                                                |
| **OEM Workarounds & Tooling**  | Manual (app must handle device quirks, MMAP fallback, disconnect races) | Built-in OEM quirk workarounds, automatic latency tuning, `AudioClock` (`#2080`), and `OboeTester v2.8.20` verification app                                     |
| **ADPF & Offload APIs**        | Raw C NDK bindings (`AAudioStream_*`)                                   | High-level wrappers for `notifyWorkloadIncrease/Spike/Reset` (`#2214`), PCM/compressed offload (`#2165`, `#2188`), and `SpatializationBehavior::Auto` (`#2421`) |

## Key 2025–2026 Technical Changes & Failure Modes

Auditing [`google/oboe` Releases](https://github.com/google/oboe/releases/) and the repository commit history highlights concrete failure modes that directly govern native Android audio engineering:

1. **Stream-Drop Deadlock on AAudio (`#2446`, Nov 2026)**: Releasing the last `std::shared_ptr<AudioStream>` to an open AAudio stream now closes the stream and **synchronously waits for any in-flight audio callback to finish**. If application code holds a lock that the callback also attempts to acquire (or drops the stream from a locked state manager), the thread deadlocks. **Hard rule**: always call `stop()` and `close()` explicitly outside locks before dropping the final handle.
2. **Callback Use-After-Free vs. Lock-Free Discipline (`#2444`, `#1626`, `#2034`)**: Raw-pointer callbacks (`setCallback` / raw `FullDuplexStream` pointers) were deprecated in favor of `shared_ptr` (`setDataCallback`, `setErrorCallback`) specifically to prevent callbacks from being freed while error/disconnect handlers are still active. In `1.11.1`, Oboe fixed `#2444` (UAF) while preserving **lock-free AAudio data callbacks**—meaning the audio thread never takes a blocking mutex on the fast path.
3. **Device Disconnect & Rapid-Cycle Crashes (`#2037`, `#2042`, `#2061`)**: Audio route changes (Bluetooth/USB-C unplug, headphone disconnect) historically triggered disconnect crashes and OpenSL ES stop deadlocks (`#2061`). Oboe now ships a **Rapid Cycle** stress test in `OboeTester` (`#2042`, `#2060`) and fixes positive-integer AAudio error codes by normalizing them to `ErrorInternal` (`#1711`).
4. **Resampler Out-of-Bounds & Muffled Audio (`#2009`, `#1813`)**: Earlier Oboe versions suffered an out-of-bounds read in the Flowgraph sample-rate converter (`#2009`) and muffled resampling (`#1813`). If `roc-arcade` or `id` already performs deterministic fixed-point/float DSP resampling in Rust, disabling Flowgraph at compile time (`#2302`) simultaneously shrinks the binary (~50%) and eliminates unused C++ DSP attack surface.
5. **Android XR Spatialization Surprise (`#2421`, Nov 2026)**: Because `1.11.2` defaults to `SpatializationBehavior::Auto` for Android XR 2D panels, apps emitting pre-binauralized, retro mono/stereo chiptune, or calibrated test tones on API 32+ should explicitly set `SpatializationBehavior::Never` if deterministic uncolored stereo output is required.

## Rust Real-Time Audio Callback Contract on Android

As documented in [Low-Latency Audio DSP with Rust: AAudio and Oboe (Sep 25, 2026)](https://www.davthecoder.com/blog/low-latency-audio-dsp-rust-android-aaudio-oboe) and Google's Oboe guidelines, the audio callback executes on a high-priority real-time (`SCHED_FIFO` / ADPF-managed) thread where **any unbounded blocking causes audible xruns/glitches**:

- **Forbidden inside the audio callback**: Heap allocation (`Vec::push`, `Box::new`, `String`), blocking locks (`std::sync::Mutex`, `RwLock`), file/network I/O, and **any JNI calls** (attaching a thread to ART or invoking Java/Kotlin methods can trigger GC safepoints and priority inversion).
- **Scalar parameter updates (UI/game thread → audio thread)**: Encode `f32` parameters as raw bits inside `AtomicU32` with `Ordering::Relaxed` (`f32::to_bits` / `f32::from_bits`). `Relaxed` guarantees atomic 32-bit reads with zero torn floats, zero locks, and zero priority inversion.
- **Discrete events (note-on/off, SFX triggers, cartridge audio commands)**: Route through a pre-allocated, lock-free single-producer/single-consumer (SPSC) ring buffer such as Rust's **`rtrb`** crate, which never allocates after construction.
- **ADPF workload hints**: When a game frame or DSP scene switch spikes CPU demand, invoke AAudio/Oboe's `notifyWorkloadIncrease` / `Spike` / `Reset` (`#2214`) from the control path so Android's scheduler boosts clocks before the next audio burst misses its deadline.

## Verified Facts vs. Author/Vendor Claims

- **Verified Facts**: `google/oboe` is Apache-2.0; `1.11.2` shipped November 23, 2026 (`oboe-1.11.2.aar`); `1.11.1`/`1.11.2` fixed `#2444` UAF, added `#2446` close-and-wait on last reference, switched default to `SpatializationBehavior::Auto` (`#2421`), fixed Android 17 tests (`#2422`), and added API 38 ACN ambisonics (`#2454`); `1.10.0`+ added PCM offload (`#2165`), ADPF workload hints (`#2214`), no-Flowgraph compile flag (`#2302`), and 16 KB page-size builds (`#2126`).
- **Author/Vendor-Reported Metrics**: Google's release notes report **~30% battery savings** for PCM offload (`#2165`) and **~50% Oboe binary-size reduction** when excluding Flowgraph (`#2302`). Neither figure was independently benchmarked on `developing-today/code` hardware yet.
- **Unverified / Open**: Empirical round-trip audio latency (ms) and glitch rate comparing direct Rust `ndk::audio` (`libaaudio.so`) vs. Oboe `1.11.2` (no-Flowgraph) on Android 16/17 devices under `roc-arcade` 60 Hz frame loads.

## Concrete Relevance to `developing-today/code`

1. **`id` Android, `Launchpad` & `Super`**:
   - Since `id` Android targets modern SDK levels (`>= API 26`), **direct Rust `ndk::audio` (`libaaudio.so`) + `rtrb`** is the cleanest default for pure-Rust audio (zero `libc++_shared.so` bloat, clean 16 KB ELF alignment, and zero JNI on the audio thread).
   - Where OEM device workarounds, PCM offload (long-running background media in `Super`), or ADPF workload hints are needed, link **Oboe `1.11.2` with Flowgraph disabled (`#2302`)** and enforce explicit `stop()`/`close()` outside locks (`#2446`).
2. **`roc-arcade` (`#28437`) on Android & Android XR**:
   - Explicitly set `SpatializationBehavior::Never` on API 32+ for retro chiptune/FM arcade cartridges so Android XR's new `Auto` default (`#2421`) does not alter deterministic stereo mixes unless the cartridge opts into spatial audio.
   - Keep the Roc host audio bridge strictly lock-free (`AtomicU32` + `rtrb`) so `roc-arcade` simulation ticks and Android AAudio callbacks never contend on a mutex.

## Primary Sources & References

- [GitHub `google/oboe` (Apache-2.0, `1.11.2`, `OboeTester v2.8.20`)](https://github.com/google/oboe)
- [GitHub `google/oboe` Releases (`1.10.0`–`1.11.2`, through Nov 23, 2026)](https://github.com/google/oboe/releases/)
- [SourceForge Mirror: `google/oboe` `1.11.2` AAR & Source Artifacts (Nov 23, 2026)](https://sourceforge.net/projects/oboe.mirror/)
- [GitHub `google/oboe` Issue `#2154` (PCM Offload Support / Release `1.10.0`)](https://github.com/google/oboe/issues/2154)
- [Low Latency Rust Audio on Android: AAudio and Oboe (`davthecoder.com`, Sep 25, 2026)](https://www.davthecoder.com/blog/low-latency-audio-dsp-rust-android-aaudio-oboe)
