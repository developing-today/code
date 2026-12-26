# SDL3_mixer 3.2.0 to 3.2.6: Audio Graph, Tracks, `MIX_Generate()` Memory-Buffer Mixing, and Untrusted-Asset Boundaries (Late 2026)

- **Lane**: Research Library Lane 1 — Games & Engines
- **Last Verified**: 2026-12-24
- **Tracking Issues**: `Refs #20785`, `Refs #28437`
- **Primary Upstream**: [`libsdl-org/SDL_mixer`](https://github.com/libsdl-org/SDL_mixer) (Zlib license; latest stable **`3.2.6`**, commit `53390b7`, early December 2026)

## Executive Summary

`SDL3_mixer` (`3.2.0` GA in March 2026 through `3.2.6` in December 2026) is a ground-up architectural rewrite of `SDL2_mixer` that replaces the legacy fixed-channel/music split with a composable **`MIX_Mixer` -> `MIX_Group` -> `MIX_Track` -> `MIX_Audio` / `MIX_AudioDecoder`** graph. Crucially for the ROC Arcade Program (`#28437`), two design properties stand out:

1. **Device-less deterministic mixing via `MIX_Generate()`**: A mixer created with `MIX_CreateMixer()` (rather than bound to an OS audio device) renders arbitrary frame counts into caller-owned PCM buffers synchronously, independent of wall-clock audio callbacks—making it directly usable for headless golden-hash audio regression tests, offline capture, and fixed-step host integration.
2. **Explicit trusted-content-only security posture**: Upstream's late-2026 `README.md` and `3.2.6` release notes explicitly state that `SDL3_mixer` is a convenience library for loading audio from **trusted sources** and that crashes or issues on malformed files are not treated as security vulnerabilities. For sandboxed ROC Arcade cartridges, raw container decoding (MP3, Vorbis, Opus, FLAC, MOD/OXM, MIDI) must never cross the untrusted cartridge boundary directly into host `SDL3_mixer` decoders.

`SDL3_mixer` `3.2.x` also has a hard runtime/build floor of **SDL `3.4.0` or later** (per [`INSTALL.md`](https://github.com/libsdl-org/SDL_mixer/blob/main/INSTALL.md); SDL `3.2.x` lacks required core APIs), aligning its upgrade path directly with the SDL 3.4 host baseline.

## Release Progression (`3.2.0` -> `3.2.6` + Post-`3.2.6` `main`)

| Release                   | Date                       | Key Changes & Fixes                                                                                                                                                                                                                                                                                                     | Relevance to ROC Arcade Hosts                                                                                                  |
| ------------------------- | -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **`3.2.0`**               | 2026-03-09                 | Official GA of the `MIX_Mixer` / `MIX_Group` / `MIX_Track` / `MIX_Audio` / `MIX_AudioDecoder` API (signed by Ryan C. Gordon).                                                                                                                                                                                           | Replaces `Mix_Chunk`/`Mix_Music` and fixed channel numbers with dynamic tracks and sub-mix groups.                             |
| **`3.2.2`**               | 2026-05-11                 | Made `MIX_DestroyTrack()` safe to call inside mixer callbacks; fixed big-endian WAV decoding.                                                                                                                                                                                                                           | Eliminates re-entrant callback teardown crashes for transient SFX tracks.                                                      |
| **`3.2.4`**               | 2026-06-02                 | Added `MIX_PROP_AUDIO_LOAD_IGNORE_LOOPS_BOOLEAN`; fixed crashes in `MIX_SetTrackGroup()`, self-destroying `MIX_StopTrack(t, 0)` callbacks, and `MIX_PROP_PLAY_MAX_* < start`; fixed `MIX_AudioDecoder` failures and `.OXM` (MOD + embedded Vorbis) misdetection; FluidSynth string settings support.                    | Hardens track lifecycle transitions, loop-point overrides, and standalone PCM decoding.                                        |
| **`3.2.6`**               | Early Dec 2026 (`53390b7`) | Locks tracks while mixing to close multi-threaded races; fixes array index bug in `MIX_SetTrack3DPosition()`; fixes 32-bit TiMidity output; adds explicit trusted-content-only security notice. Ships prebuilt Android (`2.18 MB`), Win32 ARM64 (`1.23 MB`), Win32 x64 (`1020 KB`), and macOS DMG (`7.99 MB`) archives. | Minimum recommended stable release for multi-threaded game loops and 3D panning; confirms Android AAR/ZIP packaging readiness. |
| **`main` (post-`3.2.6`)** | Mid Dec 2026               | Locks mixer before tag-list traversal in `MIX_PlayTag()`; upgrades vendored `mpg123` to `1.33.8` (NEON/ARM64/Windows fixes); updates `minimp3` (Dec 16, 2026) and `opusfile`; `Android.mk` includes Opus.                                                                                                               | Track for `3.2.8` if using tag-triggered playback (`MIX_PlayTag`) or vendored MP3/Opus on Android ARM64.                       |

Sources: [`SDL_mixer` Releases](https://github.com/libsdl-org/SDL_mixer/releases), [`SDL_mixer` Repository](https://github.com/libsdl-org/SDL_mixer), [`INSTALL.md`](https://github.com/libsdl-org/SDL_mixer/blob/main/INSTALL.md).

## Core Audio Graph Primitives

### 1. `MIX_Mixer` and Device-less `MIX_Generate()`

`SDL3_mixer` separates audio-graph state from OS audio device output:

- **Device-backed mixer**: Pulls mixed frames on the SDL3 audio stream callback thread.
- **Memory-buffer mixer (`MIX_CreateMixer()`)**: Driven explicitly by the caller via [`MIX_Generate(MIX_Mixer *mixer, void *buffer, int buflen)`](https://wiki.libsdl.org/SDL3_mixer/MIX_Generate).
  - Operates strictly in **sample frames**, not wall-clock time; `buflen` must be an exact multiple of the configured frame size (e.g., 4 bytes for stereo `Sint16`, 8 bytes for stereo `Float32`).
  - Returns the number of bytes of real mixed audio (discounting trailing silence appended to fill `buflen`), or `-1` on error.
  - Thread-safe per upstream documentation, allowing deterministic offline renders or lock-step host ticks (e.g., rendering exactly 800 frames per 60 Hz simulation step at 48 kHz).

### 2. `MIX_Group` Sub-Mix Buses

[`MIX_CreateGroup(MIX_Mixer *mixer)`](https://wiki.libsdl.org/SDL3_mixer/MIX_CreateGroup) creates logical mixing buses (such as `music`, `sfx`, `ui`, and `voice`). Tracks attach via `MIX_SetTrackGroup()`, and hosts can inspect or apply DSP to the summed bus via `MIX_SetGroupPostMixCallback()` without duplicating per-track callbacks.

### 3. `MIX_Track`, Playback Options, and Frame-Accurate Seeking

Playback behavior is configured through `SDL_PropertiesID` option bags (demonstrated in [`examples/basics/02-play-with-options/play-with-options.c`](https://github.com/libsdl-org/SDL_mixer/blob/main/examples/basics/02-play-with-options/play-with-options.c)), covering loop counts, start/max-duration bounds, fade-in/out, and tag routing.

- **Seeking**: [`MIX_SetTrackPlaybackPosition(MIX_Track *track, Sint64 frames)`](https://manpages.debian.org/testing/libsdl3-mixer-doc/MIX_SetTrackPlaybackPosition.3.en.html) seeks in sample frames (with `MIX_TrackMSToFrames()` for millisecond conversion).
- **Important caveats**: Seeking is **not supported** on tracks fed by raw `MIX_SetTrackAudioStream()` inputs, and may be approximate on certain compressed decoders. For frame-exact rewind or rollback audio in ROC Arcade titles, prefer pre-decoded PCM buffers or deterministic host-side synth streams rather than seeking compressed streams.

### 4. Built-In 3D Positioning (`MIX_SetTrack3DPosition`)

[`MIX_SetTrack3DPosition(MIX_Track *track, const MIX_Point3D *position)`](https://wiki.libsdl.org/SDL3_mixer/MIX_SetTrack3DPosition) applies lightweight spatialization:

- Uses a right-handed OpenGL/OpenAL coordinate frame with a **fixed listener at `(0, 0, 0)`** (caller transforms world-space emitters into listener space).
- Downmixes input to mono and applies simple distance attenuation and stereo/surround panning.
- **Does not implement** Doppler shift, configurable distance rolloff curves, occlusion, or HRTF—sufficient for 2D/top-down arcade panning, while full 3D engines should layer custom DSP or a dedicated spatializer.

### 5. Standalone `MIX_AudioDecoder`

[`MIX_AudioDecoder`](https://wiki.libsdl.org/SDL3_mixer/MIX_AudioDecoder) (`MIX_CreateAudioDecoder()` / `MIX_CreateAudioDecoder_IO()` + `MIX_DecodeAudio()`) exposes SDL3_mixer's codec pipeline without instantiating a mixer or opening an audio device. This is useful for build-time asset pipelines or trusted-asset pre-decoding into raw PCM slabs.

## Platform & Build Notes (Android, WebAssembly, Desktop)

- **Hard SDL version requirement**: Build and link against **SDL `3.4.0+`** ([`INSTALL.md`](https://github.com/libsdl-org/SDL_mixer/blob/main/INSTALL.md)).
- **Android**: Official `SDL3_mixer-devel-3.2.6-android.zip` (`2.18 MB`) is published alongside desktop releases, and `main` includes Opus support in `Android.mk`. Community build walkthroughs for SDL3 + Android/Wasm integration are tracked on SDL Discourse ([Android & WebAssembly guide](https://discourse.libsdl.org/t/my-step-by-step-guides-for-sdl3-to-build-for-android-and-webassembly/50766?page=5)).
- **WebAssembly / Emscripten**: `SDL3_mixer` compiles via Emscripten CMake toolchains ([Emscripten SDL3 guide](https://discourse.libsdl.org/t/how-to-compile-sdl3-hello-world-with-emscripten/66858?page=2)); however, browser autoplay policies and AudioWorklet/ScriptProcessor latency remain governed by the underlying SDL3 Emscripten audio backend.

## Architectural Recommendations for ROC Arcade (`#28437`)

1. **Adopt `MIX_Generate()` for Headless Audio CI**: Drive a `MIX_CreateMixer()` instance at fixed sample frames per simulation tick (e.g., 48 kHz / 60 Hz = 800 frames/tick) to verify SFX triggers, bus gain curves, and fade envelopes in headless CI without an OS audio device.
2. **Enforce an Untrusted-Cartridge Audio Boundary**: Because `SDL3_mixer` explicitly disclaims security hardening on untrusted inputs, **do not pass untrusted cartridge-supplied MP3/OGG/Opus/MOD/MIDI bytes to `SDL3_mixer`**. Restrict sandboxed cartridges to:
   - Validated raw PCM / fixed-format wavetables (bounded sample rate, channel count, and byte length), or
   - Pure-Roc / host-sandboxed chiptune/synth command streams fed into `MIX_SetTrackAudioStream()` (or an isolated out-of-process pre-decoder).
3. **Keep `SDL3_mixer` vs. `miniaudio` / `Kira` Roles Clear**:
   - Use **`SDL3_mixer` `3.2.6+`** when the host already ships SDL `3.4+` and wants zero-extra-backend C ABI simplicity, `MIX_Group` buses, and `MIX_Generate()` offline rendering.
   - Use **`miniaudio`** when a minimal non-SDL C host needs direct AAudio / AudioWorklet / ring-buffer control.
   - Use **`Kira`** in Rust-native hosts that require musical clocks, beat-synced tweens, and Rust-safe DSP graphs.

## Related Research Catalog Entries

- [SDL3 3.4 (2026): SDL_GPU API, App Callbacks, Vulkan/D3D12/Metal, and Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [SDL3 3.4, Mixer 3, Image 3.4, and Raylib 6.2 ROS Audit (Late 2026 Refresh)](./sdl3-34-mixer-3-image-34-and-raylib-62-ros-audit-late-2026-refresh.md)
- [Kira (Rust) Expressive Game Audio: Clocks, Tweens, Mixer, and Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [miniaudio 0.11.22 to 0.11.26: Split C Header, AAudio, AudioWorklet, and Ring-Buffer Safety (2026)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [ROC Arcade Fixed-Point Determinism and Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
