# Android NDK, JNI Performance Discipline, Oboe Audio & Native `.so` Packaging

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`cargo-ndk-xbuild-android-rust-toolchains.md`](../software-tools/cargo-ndk-xbuild-android-rust-toolchains.md), [`oboe-aaudio-android-low-latency-audio.md`](../software-tools/oboe-aaudio-android-low-latency-audio.md), [`windows-dll-macos-dylib-pe-macho-abi-linking.md`](windows-dll-macos-dylib-pe-macho-abi-linking.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Embedding Rust, Zig, or C++ engines inside Android apps requires mastering two distinct boundaries: the **JNI (Java Native Interface) runtime bridge** between ART (Kotlin/Java) and native code, and the **Android NDK / Bionic / Play App Bundle (`.aab`) packaging layer**. Most real-world Android native performance regressions and crashes stem not from slow native compute, but from chatty JNI marshalling, leaked local/global references, `JNIEnv` thread-affinity violations, or audio/UI callbacks blocking real-time threads.

## 2. Architecture, Mechanics & Best Practices

### 2.1 JNI Boundary Discipline & Zero-Copy Buffers

Android's official NDK JNI guidelines emphasize minimizing both the _frequency_ and _footprint_ of JNI crossings ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips), [android/ndk JNI Wiki](https://github.com/android/ndk/wiki/JNI)):

- **Thread-local `JNIEnv`**: A `JNIEnv*` is strictly thread-local and valid only for the duration of a native call. Native worker threads must attach to `JavaVM` (`AttachCurrentThread`) to obtain their own `JNIEnv*` and detach before exiting; never cache or share a `JNIEnv*` across threads ([android/ndk JNI Wiki](https://github.com/android/ndk/wiki/JNI)).
- **Coarse-grained calls + `@CriticalNative`**: Batch data across the boundary rather than issuing per-item JNI calls. For ultra-hot primitive-only fast paths (e.g., writing a scalar handle/state), Android supports splitting a native method into a `@CriticalNative` fast path with a standard fallback ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips)).
- **Direct `ByteBuffer` (`GetDirectBufferAddress`) vs. `GetByteArrayElements`**: Passing a `ByteBuffer.allocateDirect(...)` gives native code a raw memory pointer via `GetDirectBufferAddress` with zero copying or GC pinning. When using `Get*ArrayElements`, you **must** always call `Release*ArrayElements` — even when `*isCopy == JNI_FALSE` — using mode `0` (copy back + free/unpin), `JNI_COMMIT`, or `JNI_ABORT` ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips)).
- **Modified UTF-8 trap**: `NewStringUTF()` requires **Modified UTF-8 (MUTF-8)**, not standard UTF-8 (4-byte supplementary emoji/characters or embedded NULs are invalid in MUTF-8 and cause `CheckJNI` on emulators to abort the VM). Pass UTF-8 bytes via `ByteBuffer`/byte arrays or convert explicitly ([android/ndk JNI Wiki](https://github.com/android/ndk/wiki/JNI)).
- **Symbol hiding + `RegisterNatives` in `JNI_OnLoad`**: Compile native `.so` libraries with `-fvisibility=hidden` or a linker version script so only `JNI_OnLoad` (and `ANativeActivity_OnCreate` if applicable) is exported; register native methods explicitly inside `JNI_OnLoad` to catch signature mismatches immediately at load time and shrink dynamic symbol tables ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips)).

### 2.2 Low-Latency Native Audio via Google Oboe / AAudio

For games, chiptune synths, and real-time voice/media on Android, Java `AudioTrack` adds jitter and GC pressure; **Google Oboe** wraps **AAudio** (Android 8.1+ / API 27+) with automatic fallback to OpenSL ES (API 16+) and a device-specific `QuirksManager` ([Google Oboe GitHub](https://github.com/google/oboe), [Android Low-Latency Audio Guide](https://developer.android.com/games/sdk/oboe/low-latency-audio)):

- Request `PerformanceMode::LowLatency`, `SharingMode::Exclusive` (for direct DSP MMAP buffer access where supported), and `Usage::Game` (critical for Bluetooth headset latency routing).
- Leave the sample rate unspecified to adopt the hardware's native rate (typically `48000 Hz`) and avoid the high-latency framework resampler; set buffer size to `2 * framesPerBurst` (double buffering) and monitor `getXRunCount()`.
- **Strict real-time callback contract**: Never allocate/free memory, perform file/network I/O, sleep, or wait on a mutex inside the Oboe/AAudio data callback — feed it via lock-free SPSC ring buffers ([Android Low-Latency Audio Guide](https://developer.android.com/games/sdk/oboe/low-latency-audio)).

### 2.3 Native `.so` Packaging (`cargo-ndk` & `jniLibs`)

- **`cargo-ndk`** automates NDK linker selection and populates Android's standard `jniLibs/<abi>/lib*.so` layout (`arm64-v8a`, `armeabi-v7a`, `x86_64`) for Gradle `.aab` / `.apk` packaging ([`cargo-ndk` on crates.io](https://crates.io/crates/cargo-ndk/2.4.0)).
- Keep asynchronous UI updates inside Kotlin/Coroutines (one Kotlin background coroutine makes a blocking native call and posts results to the UI thread) rather than bouncing native callbacks back into the JVM ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips)).

## 3. Failure Modes & Operational Gotchas

1. **Pending JNI exception UB**: Calling almost any JNI function while a Java exception is pending produces undefined behavior / immediate `CheckJNI` abort; always check `ExceptionCheck()` and return or clear immediately ([android/ndk JNI Wiki](https://github.com/android/ndk/wiki/JNI)).
2. **Comparing JNI refs with `==`**: Consecutive `NewGlobalRef` calls for the same Java object can return distinct pointer values; always use `IsSameObject()` ([Android NDK JNI Tips](https://developer.android.com/ndk/guides/jni-tips)).
3. **Audio glitching from Rust/C++ heap allocations in Oboe callbacks**: Even a single `Vec::push` reallocation or `Mutex::lock` inside the Oboe callback causes audible XRuns when burst sizes are 2–4 ms.

## 4. Cross-Platform, Wasm & Android Implications

- **Shared Rust core (`Wasm` + `Android` + `Desktop`)**: Structure core game/protocol/audio crates as pure `no_std`/heap-minimal Rust libraries communicating through flat byte buffers and lock-free ring buffers. On the web, the host is a Wasm `AudioWorklet` + JS/WIT; on Android, the exact same crate sits behind a thin `JNI_OnLoad` / UniFFI + Oboe shell.

## 5. Evidence Quality & Source Separation

- **Verified facts**: `JNIEnv` thread-locality, `IsSameObject`, `Release*ArrayElements` mandatory calls, Modified UTF-8 `NewStringUTF` aborts, `-fvisibility=hidden` + `JNI_OnLoad`, `@CriticalNative`, Oboe `LowLatency`/`Exclusive`/`Usage::Game`/double-burst tuning, and `cargo-ndk` `jniLibs` workflow are directly verified from Android NDK docs, Google Oboe docs, and crates.io.
- **Architectural synthesis**: Combining pure Rust ring-buffer cores with both Wasm `AudioWorklet` and Android Oboe is design guidance for `developing-today/code`.

## 6. Related Entities for Recursive Discovery

- [`cargo-ndk-xbuild-android-rust-toolchains.md`](../software-tools/cargo-ndk-xbuild-android-rust-toolchains.md) — Automated Rust-to-Android NDK build tooling.
- [`oboe-aaudio-android-low-latency-audio.md`](../software-tools/oboe-aaudio-android-low-latency-audio.md) — Deep dive into Oboe C++/Rust bindings and `QuirksManager`.
- **Android 16 KB ELF Page Alignment (`-Wl,-z,max-page-size=16384`)** — Mandatory Play Store requirement for `arm64-v8a` `.so` libraries on Android 15+.

## Supplemental: Relevance to `developing-today/code`

- **Android `id` & ROC Arcade clients**: Keeping the JNI layer ultra-thin (direct `ByteBuffer` snapshots + Kotlin-owned async orchestration + Oboe lock-free audio callback) minimizes FFI bugs and delivers sub-10ms audio/input responsiveness for ROC Arcade mobile play.

## 7. Primary Citations & Links

- [JNI Tips — Android NDK Documentation](https://developer.android.com/ndk/guides/jni-tips)
- [JNI — `android/ndk` Wiki (GitHub)](https://github.com/android/ndk/wiki/JNI)
- [Low Latency Audio (Oboe & AAudio) — Android Game Development](https://developer.android.com/games/sdk/oboe/low-latency-audio)
- [Google Oboe — GitHub](https://github.com/google/oboe)
- [`cargo-ndk` — crates.io](https://crates.io/crates/cargo-ndk/2.4.0)
