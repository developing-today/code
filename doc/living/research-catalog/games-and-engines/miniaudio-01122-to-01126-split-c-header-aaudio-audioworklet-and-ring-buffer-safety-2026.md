# `miniaudio` `v0.11.22`–`v0.11.26`: `v0.12` Split `.c`/`.h` Transition, AAudio & Web AudioWorklet Hardening, and Real-Time Ring-Buffer Safety (2026)

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [miniaudio-01126-c-audio-engine-and-wasm-audioworklet-starter-2026.md](./miniaudio-01126-c-audio-engine-and-wasm-audioworklet-starter-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)
- **Last Verified**: 2026-12-23

## 1. Executive Summary

`miniaudio` is a public-domain / MIT-0 C89 audio playback, capture, node-graph, resource-manager, and spatialization library that amalgamates `dr_wav`, `dr_flac`, `dr_mp3`, and `c89atomic` with zero external runtime dependencies ([miniaudio CHANGES.md](https://github.com/mackron/miniaudio/blob/master/CHANGES.md)). Because it powers lightweight C/C++/Zig/Roc hosts (including raylib's audio backend) and competes directly with Rust-native mixers like Kira, its `v0.11.22` (February 2025) through `v0.11.26` (October 31, 2026) releases carry major build-system, concurrency, Android, and WebAssembly implications for ROC Arcade host platforms.

## 2. Release Progression (`v0.11.22` → `v0.11.26`)

All changes below are verified directly from the upstream changelog ([miniaudio CHANGES.md](https://github.com/mackron/miniaudio/blob/master/CHANGES.md)):

| Version                     | Release Window      | Key Changes & Breaking/Behavioral Shifts                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| :-------------------------- | :------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.11.22`**              | Feb 2025            | Announced the **`v0.12` split `.c`/`.h` transition** away from single-header `MINIAUDIO_IMPLEMENTATION` (`#include "miniaudio.c"` remains supported for single-TU builds). Deprecated `isLooping` in favor of `MA_SOUND_FLAG_LOOPING`. `ma_pcm_rb` ring buffer now pads underruns with silence and never returns `MA_AT_END`. Raised AAudio default minimum Android SDK from `26` to `27` (overridable via `MA_AAUDIO_MIN_ANDROID_SDK_VERSION`) and stopped hinting period size by default to avoid rerouting silence (`aaudio.allowSetBufferCapacity`). Flagged Emscripten `AudioWorklet` callback constraints and 128-frame Web buffer limits. |
| **`v0.11.23` – `v0.11.25`** | Sep 2025 – Mar 2026 | Fixed ring-buffer alignment errors; eliminated undefined behavior (UB) in `s16`→`s32` conversion, MurmurHash3, and the LCG RNG; added POSIX real-time thread priority fallback control (`MA_NO_PTHREAD_REALTIME_PRIORITY_FALLBACK`); improved Android `pthread` compatibility, MSVC AArch64 compilation, and Emscripten macro naming.                                                                                                                                                                                                                                                                                                            |
| **`v0.11.26`**              | Oct 31, 2026        | Fixed `ma_sound` premature cutoff at end of playback; resolved SSE2 and multichannel volume-smoothing glitches and a sound/group volume race; fixed scheduled node start times and duplex resampling ring-buffer overflow; fixed async resource-manager teardown use-after-free (UAF) races; resolved PulseAudio `s24_32` format negotiation and startup stalls; fixed an AAudio rerouting crash; fixed Web Audio `AudioWorklet` initialization and unsafe stack cleanup plus Emscripten `ALLOW_MEMORY_GROWTH` and 64-bit pointer bugs.                                                                                                          |

## 3. Architectural Implications for ROC Arcade & Native/Wasm Hosts

### 3.1 Preparing for `v0.12` Split `miniaudio.c` / `miniaudio.h`

Moving from single-header `MINIAUDIO_IMPLEMENTATION` to separate `miniaudio.c` and `miniaudio.h` translation units reduces incremental rebuild overhead in C/Zig/Rust-FFI host shells while keeping single-TU inclusion (`#include "miniaudio.c"`) available for minimal single-file prototypes. Any C ABI wrapper for a Roc arcade host should compile `miniaudio.c` as its own static object target and expose a narrow, handle-based C ABI rather than re-exporting `miniaudio` structs across language boundaries.

### 3.2 Real-Time Safety, Concurrency & Teardown Hygiene

The `v0.11.22`–`v0.11.26` bug history highlights three recurring real-time audio failure classes that ROC Arcade audio hosts must explicitly test:

1. **Underrun & Duplex Ring-Buffer Semantics**: Relying on `ma_pcm_rb` returning `MA_AT_END` is no longer valid post-`v0.11.22`; underruns emit silence instead, and `v0.11.26` patched duplex resampling ring-buffer overflows.
2. **Async Resource-Manager Teardown Races**: `v0.11.26` closed UAF races during asynchronous resource-manager teardown and volume races between individual sounds and sound groups. Hosts should drain/stop the device or node graph deterministically on scene transitions before freeing decoded buffers.
3. **Deterministic End-of-Sound & Scheduled Starts**: Fixing `ma_sound` tail cutoffs and scheduled node start times in `v0.11.26` directly benefits rhythm-sensitive SFX and short arcade stingers.

### 3.3 Platform Backends: Android AAudio, Linux PulseAudio & WebAssembly

- **Android (AAudio)**: Raising the default AAudio floor to API 27 and disabling default period-size hints avoids silent-output regressions on Bluetooth/headphone rerouting; `v0.11.26` additionally fixed an AAudio rerouting crash.
- **Linux (PulseAudio)**: `v0.11.26` resolved `s24_32` sample-format negotiation issues and startup stalls—important for Linux desktop and cabinet builds running PipeWire's PulseAudio compatibility layer.
- **WebAssembly / Emscripten (`AudioWorklet`)**: `v0.11.26` addressed `AudioWorklet` initialization, unsafe stack cleanup, `ALLOW_MEMORY_GROWTH`, and 64-bit pointer handling, while Web builds still operate within the browser's 128-frame render quantum.

## 4. Positioning Against `raylib` and `kira`

- Compared with **[Kira (Rust)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)**, `miniaudio` offers a smaller C89 footprint, MIT-0/public-domain licensing, built-in OS audio backend coverage (WASAPI, CoreAudio, ALSA/PulseAudio, AAudio, Web Audio), and direct C ABI embedding for Zig/Roc hosts, whereas Kira provides higher-level musical clocks, tweens, and beat-synced transitions out of the box.
- Compared with **[raylib `5.5`→`6.0`](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md)**, `miniaudio` is the underlying low-level audio engine that raylib wraps; consuming `miniaudio v0.11.26` directly gives ROC Arcade hosts access to the node graph, spatializer, and latest Web/AAudio fixes without waiting for downstream wrapper bumps.

## 5. Cross-References

- Starter overview: [miniaudio-01126-c-audio-engine-and-wasm-audioworklet-starter-2026.md](./miniaudio-01126-c-audio-engine-and-wasm-audioworklet-starter-2026.md)
- Related deep dives:
  - [Kira Rust Expressive Game Audio & Wasm Limits](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [raylib `5.5`→`6.0` CPU Software Renderer & Platform Memory](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md)
