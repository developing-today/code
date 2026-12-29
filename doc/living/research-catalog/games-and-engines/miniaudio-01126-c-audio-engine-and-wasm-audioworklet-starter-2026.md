# `miniaudio` `v0.11.26` (C89 Audio Engine, AAudio & Wasm AudioWorklet) — Architecture & Adoption Guide

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Research & Platform Adoption Guide)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-06-28`
- **Deep Dive**: [miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- **Related Program**: ROC Arcade Catalog (`#28437`), Research Library (`#20785`)

## 1. Executive Summary & Adoption Verdict

**`miniaudio` `v0.11.26`** (released October 31, 2026; dual-licensed Public Domain / MIT-0) is a zero-dependency C89 audio playback, capture, node-graph, resource-manager, and 3D spatialization library bundling `dr_wav`, `dr_flac`, `dr_mp3`, and `c89atomic`. Across `v0.11.22` (Feb 2025) through `v0.11.26` (Oct 2026), upstream hardened the exact surfaces that break cross-platform arcade hosts: **Android AAudio rerouting**, **Emscripten Web Audio `AudioWorklet` + `ALLOW_MEMORY_GROWTH`**, **async resource-manager teardown use-after-free (UAF) races**, **Linux PulseAudio/PipeWire `s24_32` stalls**, and **ring-buffer (`ma_pcm_rb`) underrun semantics**, while preparing the **`v0.12` split `miniaudio.c`/`miniaudio.h` build layout**.

**Verdict for `developing-today/code`**:

- Adopt **`miniaudio` `v0.11.26`** (compiled as a separate static C translation unit behind a narrow opaque-handle C ABI) for **minimal C, Zig, or Roc native arcade hosts** that require direct OS audio backend coverage (WASAPI, CoreAudio, ALSA/PulseAudio/PipeWire, AAudio, Web Audio) with MIT-0 licensing and minimal binary bloat.
- Adopt **[Kira](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)** instead when building a **pure-Rust game engine** that needs beat-synced musical clocks, parameter tweens, and dynamic music transitions without hand-writing C FFI wrappers.

## 2. History & `v0.11.22` → `v0.11.26` Hardening Timeline

| Release                   | Date                | Critical Engineering Changes                                                                                                                                                                                                                                                                                                                                                                                                      | Host Migration Impact                                                                    |
| :------------------------ | :------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- |
| **`v0.11.22`**            | Feb 2025            | Announced `v0.12` split `.c`/`.h` transition; deprecated `isLooping` for `MA_SOUND_FLAG_LOOPING`; `ma_pcm_rb` pads underruns with silence (never returns `MA_AT_END`); raised AAudio default min SDK to `27` and stopped hinting period size by default (`aaudio.allowSetBufferCapacity`).                                                                                                                                        | Update loop flags, remove `MA_AT_END` underrun checks, and verify Android minSdk >= 27.  |
| **`v0.11.23`–`v0.11.25`** | Sep 2025 – Mar 2026 | Fixed ring-buffer alignment bugs; eliminated C undefined behavior in `s16`→`s32` conversion, MurmurHash3, and LCG RNG; added `MA_NO_PTHREAD_REALTIME_PRIORITY_FALLBACK`; improved Android `pthread`, MSVC AArch64, and Emscripten macro hygiene.                                                                                                                                                                                  | Eliminates UBSan/ASan noise in CI and stabilizes ARM64 Windows & Android builds.         |
| **`v0.11.26`**            | Oct 31, 2026        | Fixed `ma_sound` premature end-of-playback cutoff; fixed SSE2/multichannel volume smoothing & sound/group volume races; fixed scheduled node start times & duplex resampling ring-buffer overflow; fixed async resource-manager teardown UAF; fixed PulseAudio `s24_32`/startup stalls; fixed AAudio rerouting crash; fixed Emscripten `AudioWorklet` init, unsafe stack cleanup, `ALLOW_MEMORY_GROWTH`, and 64-bit pointer bugs. | **Mandatory baseline floor** for any ROC Arcade native, Android, or Emscripten Web host. |

## 3. Architecture, Audio Threading & State Model

`miniaudio` cleanly separates two layers that hosts can adopt incrementally:

1. **Low-Level Device Layer (`ma_device`)**: Opens a platform-native real-time audio callback (WASAPI, CoreAudio, ALSA, PulseAudio/PipeWire, AAudio/OpenSL ES, Web Audio) and pulls interleaved PCM frames at a fixed hardware period. Zero heap allocation, zero mutex blocking, and zero syscalls are permitted inside the data callback; communication with the game thread flows through lock-free SPSC ring buffers (`ma_pcm_rb`) built on `c89atomic`.
2. **High-Level Engine & Node Graph (`ma_engine`, `ma_node_graph`, `ma_resource_manager`)**: Sits atop `ma_device` to provide polyphonic sound playback (`ma_sound`), mixing groups (`ma_sound_group`), sample-accurate scheduled starts (`ma_sound_set_start_time_in_pcm_frames`), built-in decoders (WAV/FLAC/MP3), optional streaming/async decoding, and 3D spatialization.

### Designing a Clean C ABI Boundary for Roc & Zig Hosts

- **Prepare for `v0.12` Split Units**: Do **not** embed `#define MINIAUDIO_IMPLEMENTATION` in shared headers. Compile `miniaudio.c` once into a static library (`libminiaudio.a`) and expose a tiny handle-table C ABI (`roc_audio_init`, `roc_audio_load_sfx`, `roc_audio_play_sfx`, `roc_audio_set_bus_gain`, `roc_audio_shutdown`) using opaque `uint32_t` generational handles.
- **Deterministic Teardown Protocol**: Because `v0.11.26` specifically patched async resource-manager UAF teardown races and sound/group volume races, enforce a strict shutdown sequence on scene unload or hot-reload: (1) stop/uninit `ma_device` (joining the audio thread), (2) uninit all active `ma_sound` and `ma_sound_group` nodes, (3) uninit `ma_engine` / `ma_resource_manager`, and (4) free decoded PCM memory.

## 4. Platform Backends, Failure Modes & Real-Time Pitfalls

1. **Android AAudio Rerouting & Minimum SDK Floor**:
   - Historically, hinting period size to AAudio (`allowSetBufferCapacity`) caused silent-output regressions when users plugged/unplugged headphones or switched to Bluetooth SCO/A2DP. `v0.11.22` raised the default AAudio floor to **Android API 27** and stopped hinting period size by default, while `v0.11.26` patched an AAudio device-rerouting crash.
   - **Action**: Pin `miniaudio >= v0.11.26` on Android, keep default AAudio buffer-capacity behavior unless profiling proves otherwise, and test live Bluetooth disconnect/reconnect during active SFX playback.
2. **WebAssembly / Emscripten `AudioWorklet` Constraints**:
   - Browser Web Audio runs `AudioWorkletProcessor.process()` in fixed **128-frame render quanta** (~2.67 ms at 48 kHz). Running `AudioWorklet` with SharedArrayBuffer requires cross-origin isolation (`COOP: same-origin`, `COEP: require-corp`), which impacts embedded iframes and CDN assets.
   - `v0.11.26` fixed critical Emscripten `AudioWorklet` initialization, unsafe stack cleanup, `ALLOW_MEMORY_GROWTH` reallocation bugs, and 64-bit pointer handling—making pre-`0.11.26` builds unsafe for dynamic-heap Wasm arcade hosts.
   - Browser autoplay policies suspend `AudioContext` until a user gesture (pointer/key/gamepad event); ROC Arcade web shells must explicitly resume audio on first input and display a clean mute/unmute indicator.
3. **Linux PipeWire / PulseAudio Negotiation**:
   - Modern Linux desktops and arcade cabinets (Batocera/Bazzite/NixOS) route PulseAudio clients through PipeWire. `v0.11.26` fixed `s24_32` format negotiation and startup stalls—eliminating a major source of "no sound on Linux cabinet" bug reports.
4. **Ring-Buffer Underrun Misinterpretation**:
   - Post-`v0.11.22`, `ma_pcm_rb` fills underruns with zeroed silence rather than returning `MA_AT_END`. Any custom synth or Roc procedural-audio generator feeding `ma_pcm_rb` must track explicit frame cursors/atomic completion flags rather than polling for `MA_AT_END`.

## 5. Benchmarks, Latency Budget & Engine Comparison

| Criterion                   | `miniaudio` `v0.11.26` (C89)                      | `Kira` (Rust)                                   | `raylib` `raudio` (`5.5`→`6.0`)                    |
| :-------------------------- | :------------------------------------------------ | :---------------------------------------------- | :------------------------------------------------- |
| **Language & License**      | C89, Public Domain / MIT-0                        | Pure Rust, MIT / Apache-2.0                     | C99 wrapper over `miniaudio`, zlib                 |
| **External Dependencies**   | Zero (bundled WAV/FLAC/MP3 + `c89atomic`)         | `cpal` + Rust audio/decoder crates              | Ships bundled `miniaudio` (often lagging upstream) |
| **Binary Footprint**        | Very small (~200–450 KB compiled C object)        | Larger Rust monomorphization + `cpal`           | Tied to raylib core                                |
| **Musical Clocks / Tweens** | Manual (scheduled PCM frame starts only)          | First-class beat clocks, tweens, modulators     | Manual                                             |
| **Wasm / Web Audio**        | Emscripten `AudioWorklet` (hardened in `0.11.26`) | `cpal` Web Audio (main-thread / worklet limits) | Inherits bundled `miniaudio` version               |
| **Android AAudio**          | Native AAudio API 27+ with `0.11.26` reroute fix  | Via `cpal` / Oboe                               | Inherits bundled `miniaudio` version               |

- **Latency Target**: Within the ROC Arcade [input-to-photon and audio latency budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md), target `< 20 ms` end-to-end audio trigger latency on native desktop/Android (128–256 frame periods at 48 kHz) and `< 40 ms` in browser `AudioWorklet` mode. Using `miniaudio v0.11.26` directly rather than waiting for downstream `raylib` bumps ensures immediate access to the `ma_sound` tail-cutoff fix and scheduled-node timing fixes for rhythm and arcade stingers.

## 6. Epistemic Classification: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `miniaudio` `v0.11.26` shipped October 31, 2026 under Public Domain / MIT-0 with documented fixes in `CHANGES.md` for `ma_sound` end-of-playback cutoffs, SSE2/multichannel volume smoothing, sound/group volume races, scheduled node start times, duplex resampling ring-buffer overflow, async resource-manager UAF teardown, PulseAudio `s24_32`/stalls, AAudio rerouting crashes, and Emscripten `AudioWorklet` / `ALLOW_MEMORY_GROWTH` / 64-bit pointer bugs.
  - `v0.11.22` announced the `v0.12` split `.c`/`.h` layout, deprecated `isLooping` for `MA_SOUND_FLAG_LOOPING`, changed `ma_pcm_rb` underruns to silence padding, and raised the AAudio default minimum SDK to 27 while disabling default period-size hints.
- **Vendor / Ecosystem Claims**:
  - Community Rust bindings (e.g., `lib.rs` `miniaudio` crates) track `v0.11.26` with custom tweaks, though upstream `miniaudio` itself is maintained strictly as a C89 library without official Rust bindings.
- **Speculation / Open Questions**:
  - Exact release date and final C ABI stability of `miniaudio v0.12` remain unannounced; isolating `miniaudio.c` behind a narrow ROC host C shim insulates game code from any `v0.12` struct-layout changes.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Roc` & ROC Arcade (`#28437`)**: Standardize on **`miniaudio v0.11.26`** (compiled as a standalone `miniaudio.c` static object) for the C/Zig/Roc native arcade host audio shim—capturing fixed short-SFX tail playback, scheduled node starts for rhythm games, Linux PipeWire stability, and Android AAudio rerouting safety across the 298-game catalog. For browser Wasm exports without COOP/COEP headers, fall back gracefully from Emscripten `AudioWorklet` to a minimal JS Web Audio SFX bridge.
- **`id` (Android & Desktop)**: If `id` adds lightweight notification chimes or voice-memo playback on Android/desktop without pulling a full media framework, `miniaudio v0.11.26` (MIT-0, API 27+ AAudio) fits cleanly inside `libid_jni.so` (observing 16 KB ELF page alignment).
- **`Launchpad`, `Super` & `Fleet`**: No server-side audio engine is needed in `fleet` or `super`; `Launchpad` web portals hosting ROC Arcade games must coordinate `COOP`/`COEP` response headers if enabling SharedArrayBuffer-backed `AudioWorklet` builds.

## 8. Cross-References & Primary Citations

### Related Catalog Articles

- Deep dive: [`miniaudio` `v0.11.22`–`v0.11.26` Split C Header, AAudio, AudioWorklet & Ring-Buffer Safety](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- Rust alternative: [Kira Rust Expressive Game Audio, Clocks, Tweens & Wasm Limits](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- Downstream wrapper: [raylib `5.5`→`6.0` CPU Software Renderer, Platform Memory & CLI Config](./raylib-55-to-60-cpu-software-renderer-platform-memory-and-cli-config-2026.md)
- Latency envelope: [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

### Primary External Citations

1. [`mackron/miniaudio` — Official `CHANGES.md` (`v0.11.22`–`v0.11.26`)](https://github.com/mackron/miniaudio/blob/master/CHANGES.md)
2. [`mackron/miniaudio` — GitHub Releases (`v0.11.26`, Oct 31, 2026)](https://github.com/mackron/miniaudio/releases)
3. [Lib.rs — Rust Audio Crates & `miniaudio v0.11.26` Ecosystem Bindings](https://lib.rs/multimedia/audio)
