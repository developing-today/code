# Kira (`tesselode/kira`, 2025–2026): Pure-Rust Expressive Game Audio, Musical Clocks, Tweens & Wasm Streaming Limits

- **Slug**: `kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md`](./kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md), [`sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md`](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md), [`ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md`](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

Kira (`tesselode/kira`, dual-licensed **MIT / Apache-2.0**, ~1.1K GitHub stars, actively maintained through late 2026) is a pure-Rust, backend-agnostic audio library built specifically for **expressive game audio and adaptive music** rather than bare sound-effect playback ([GitHub — tesselode/kira](https://github.com/tesselode/kira)). Its core primitives—zero-copy `Clone` static sound buffers, smooth parameter **`Tween`s** (volume, playback rate, filter cutoff), hierarchical **mixer sub-tracks** with real-time DSP effects, sample-accurate **musical `Clock`s** (`ClockSpeed::TicksPerMinute`), and **spatial audio tracks**—give Rust games FMOD/Wwise-like musical control without proprietary binaries or licensing fees. However, Kira is desktop-first: upstream explicitly documents that **WebAssembly cannot load static sounds from files and does not support streaming sounds** due to heavy OS-thread usage, and there is no official C API yet ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

## Architecture & Audio Graph

1. **Command-Queue Split & Lock-Free Audio Thread**:
   - Game logic interacts with `AudioManager<DefaultBackend>` on the main thread, submitting resource handles and parameter changes over a real-time-safe command channel to the backend audio thread.
   - `StaticSoundData` stores decoded audio behind shared ownership so `.clone()` plays overlapping voices (e.g., rapid arcade lasers or footsteps) with **zero extra memory allocation** ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).
2. **Hierarchical Mixer & Real-Time Effects**:
   - Sounds route to the main track or custom sub-tracks (`manager.add_sub_track(TrackBuilder::new().add_effect(FilterBuilder::new().cutoff(1000.0)))`), enabling group ducking, pause-menu low-pass muffling, reverb sends, and spatial panning.
3. **Tweens & Sample-Accurate Musical Clocks**:
   - Any controllable parameter (playback rate, volume, filter cutoff) accepts a `Tween` (`duration`, easing curve, start time) interpolated smoothly on the audio thread—avoiding zipper noise.
   - `Clock` (`ClockSpeed::TicksPerMinute(tempo)`) schedules sound starts (`sound.start_time(clock.time() + 2)`) directly on audio-sample boundaries, enabling rhythm games, seamless adaptive arcade soundtrack transitions, and beat-locked SFX ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

## Design Trade-Offs & Failure Modes

| Dimension                | Kira (`tesselode/kira`)                                                   | `sokol_audio.h` / Raw `cpal`                               | Trade-Off                                                                                      |
| :----------------------- | :------------------------------------------------------------------------ | :--------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| Musicality & DSP         | Clocks, tweens, sub-tracks, filters, spatial audio out of the box         | Raw `f32` PCM sample callback only                         | Kira eliminates months of custom mixer/DSP engineering for adaptive game audio                 |
| Wasm support             | Static in-memory buffers only; **no streaming sounds** (thread-dependent) | First-class WebAudio streaming (`sokol_audio.h`)           | Browser arcade games with long BGM tracks hit memory bloat or need WebAudio streaming fallback |
| Determinism / Rollback   | Wall-clock / audio-thread driven; not natively snapshot-rewindable        | Deterministic frame-stepped synthesis possible in callback | Rollback netplay (`GGRS`) requires explicit audio-event deduplication/resync on top of Kira    |
| Non-Rust FFI (`Roc`/Zig) | No official C API yet (listed on roadmap)                                 | Native C99 ABI (`sokol_audio.h`)                           | Using Kira from a `Roc` platform requires a Rust host wrapper                                  |

### Key Failure Modes

- **Wasm Audio Silence & Threading Limits**: Browser autoplay policies plus Wasm's lack of OS threads cause streaming sounds to be unsupported in Wasm and have historically triggered Wasm audio playback bugs (`#124`), requiring user-gesture resume hooks and in-memory `StaticSoundData::from_cursor` decoding ([GitHub — tesselode/kira](https://github.com/tesselode/kira), [Issue #124](https://github.com/tesselode/kira/issues/124)).
- **Amplitude vs. Decibel Tween Curves**: Perceived loudness is logarithmic; linear amplitude fades sound abrupt compared to decibel-domain fades (tracked upstream in `#114`) ([Issue #114](https://github.com/tesselode/kira/issues/114)).
- **Android C++ Runtime Linkage**: Building audio backends on Android can require shared `libc++` linkage (upstream exposed a dedicated Android shared `stdcxx` feature, `#51`) ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - Dual-licensed MIT/Apache-2.0, actively maintained with commits and version bumps in late 2026 (`1.1k` stars, `1,216+` commits) ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).
  - Upstream explicitly states Kira is desktop-first (Windows most tested, Linux/macOS supported), Wasm disallows file-loaded static sounds and streaming sounds, and C API + spatial Doppler remain roadmap items ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).
- **Gaps**:
  - Measure CPU cost and latency of 64 simultaneous voices + 4 filtered sub-tracks on Linux, Android ARM64, and `wasm32` before standardizing Kira for high-polyphony arcade titles.

## Cross-Platform, Wasm & Android Implications

- **Desktop (Linux/macOS/Windows)**: Production-ready via `cpal` backend; ideal for Rust native arcade hosts (`Bevy`, `Fyrox`, custom `wgpu`/`SDL3` hosts).
- **Wasm (`id-web`, `Roc` Web Arcade)**: Viable for compact SFX and short looping chiptune/OGG stems decoded from embedded byte slices, but long streaming soundtracks need either procedural synth (`StaticSoundData`/custom `Sound` trait) or a thin WebAudio bridge.
- **Android**: Requires verifying Oboe/AAudio backend latency and 16 KB ELF alignment in NDK builds.

## Relevance to `developing-today/code` (`Roc` Arcade Catalog `#28437`)

- **Adaptive Arcade Soundtracks & Rhythm Games**: Kira's beat-locked `Clock` + `Tween` + sub-track filter architecture is a standout fit for a Rust-hosted `Roc` Arcade runtime—giving `Roc` games declarative `PlayOnBeat` / `TweenTrackFilter` host effects without touching FMOD/Wwise.
- **Next Action**: See comparative audio starter [`kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md`](./kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md).

## Primary Sources

- [GitHub — tesselode/kira](https://github.com/tesselode/kira)
- [Kira Issue #124 — No audio in WASM build](https://github.com/tesselode/kira/issues/124)
- [Kira Issue #114 — Tweening `set_volume` by amplitude vs. decibels](https://github.com/tesselode/kira/issues/114)
- [Kira Issue #90 — Phase vocoder (pitch without speed)](https://github.com/tesselode/kira/issues/90)
