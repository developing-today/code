# Firewheel (`0.15.0`) & `bevy_seedling` (`0.9.0`, 2025–2026): Real-Time-Safe Rust Audio Graph (`cpal`, `rtaudio`, WebAudio Wasm, Silence Skipping & ECS Diffing) vs. Kira, `miniaudio` & `SDL3_mixer` for ROC Arcade

- **Catalog lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Verified primary-source dossier (`2026-12-27`)
- **Upstream projects**: [`BillyDM/firewheel`](https://github.com/BillyDM/firewheel) (`0.15.0`, Nov 2026; `firewheel-macros 0.15.1`; `MIT OR Apache-2.0`; Rust 2024), [`CorvusPrudens/bevy_seedling`](https://github.com/corvusprudens/bevy_seedling) (`0.9.0` for Bevy `0.20.0`; `MIT OR Apache-2.0`)
- **Primary relevance**: Evaluating Firewheel as the pure-Rust, real-time-safe audio graph runtime for the **ROC Arcade Catalog (`#28437`)** host (desktop, Android, and WebAssembly) — comparing its lock-free graph, silence optimizations, and Wasm multi-threaded `web_audio` path against [Kira](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md), [`miniaudio 0.11.26`](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md), [`SDL3_mixer 3.2.6`](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md), and [Furnace Tracker](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md).

## 1. Executive Summary

**Firewheel** (created by Billy Messenger, `BillyDM`) is a mid-level, strictly real-time-safe audio graph engine written in Rust (`MIT OR Apache-2.0`, Rust 2024) designed specifically for games rather than DAWs ([`github.com/BillyDM/firewheel`](https://github.com/BillyDM/firewheel)). By November 2026, Firewheel reached **`0.15.0`** (`86,633` total downloads, `firewheel-core` at ~7.5K SLoC) alongside **`bevy_seedling 0.9.0`** targeting [Bevy `0.20`](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md) ([Are we game yet?](https://arewegameyet.rs/ecosystem/audio/), [`lib.rs/crates/firewheel-core`](https://lib.rs/crates/firewheel-core), [`lib.rs/crates/bevy_seedling`](https://lib.rs/crates/bevy_seedling)).

Crucially for **ROC Arcade**, even though Firewheel's roadmap aligns closely with Bevy's future audio stack, **its core audio graph engine runs completely standalone outside Bevy** with zero Bevy runtime dependencies beyond the lightweight `bevy_platform` crate, and supports `no_std` for core DSP code ([`github.com/BillyDM/firewheel`](https://github.com/BillyDM/firewheel)). That means a custom Rust ROC Arcade host (whether Bevy-based, `wgpu`/SDL3-based, or embedded in a headless/Android launcher) can embed Firewheel directly for lock-free mixing, custom chiptune/FM synth nodes, silence-skipped voice pools, and graceful headphone-unplug recovery.

## 2. Architecture & Real-Time Guarantees

### 2.1 Lock-Free Directed Acyclic Graph (DAG) & `collector`

Firewheel models audio routing as an arbitrary **Directed Acyclic Graph** supporting both one-to-many sends and many-to-one buses ([`github.com/BillyDM/firewheel`](https://github.com/BillyDM/firewheel), [`docs.rs/firewheel`](https://docs.rs/firewheel)):

- **Zero mutexes on the audio thread**: All parameter changes, graph updates, and scheduled events cross the main-thread -> audio-thread boundary via lock-free ring buffers (`ringbuf 0.5` + `portable-atomic`) (`ContextQueue`).
- **Deferred real-time garbage collection (`firewheel::collector`)**: Resources dropped on the real-time audio thread are collected and safely deallocated on a non-real-time thread so `free()`/`drop()` never blocks an audio callback.
- **Silence optimizations**: Nodes skip DSP processing whenever input buffers are all zeros — a major win for arcade **sampler pools** where 32–64 SFX voice slots are pre-allocated but only 2–4 are actively playing at once.
- **Data-driven `diff` API**: Built-in `diff` traits and derive macros (`firewheel-macros 0.15.1`) compute minimal parameter patches from plain structs/ECS components without boilerplate message enums.
- **Stream fault tolerance**: Handles OS audio device hot-swaps (such as unplugging headphones or switching Bluetooth headsets on Android/desktop) without crashing or stalling the game loop.

### 2.2 Backends: `cpal`, `rtaudio`, and Wasm `web_audio`

Firewheel decouples the audio graph (`firewheel-core` / `firewheel-graph`) from OS audio stream backends:

| Backend Crate                                       | Platforms                                     | Key Strength                                                                                                        | Build / Operational Trade-Off                                                                                  |
| :-------------------------------------------------- | :-------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------- |
| **`firewheel-cpal`** (`cpal 0.18`, default)         | Windows, macOS, Linux, **Android, iOS, Wasm** | Broadest cross-platform reach, pure-Rust Cargo integration                                                          | Higher full-duplex input->output latency than RtAudio; waits for API selection before exposing device entities |
| **`firewheel-rtaudio`** (`0.14.0`, `rtaudio 0.8.0`) | Windows, macOS, Linux desktop only            | Low-latency **full-duplex** audio I/O; optional `jack_linux` and `asio` features                                    | Requires **CMake**, `pkg-config`, `libasound2-dev`/`libpulse-dev` on Linux; no mobile or Wasm support          |
| **`web_audio` (via `bevy_seedling 0.8`–`0.9`)**     | Browser **WebAssembly**                       | Simplified multi-threaded WebAudio (`AudioWorklet`) without manual `cfg` gating (`bevy run web -U multi-threading`) | Requires `SharedArrayBuffer` / COOP+COEP HTTP headers on hosting (e.g., Cloudflare Pages/Workers)              |

Sources: [`github.com/BillyDM/firewheel`](https://github.com/BillyDM/firewheel), [`lib.rs/crates/firewheel-rtaudio`](https://lib.rs/crates/firewheel-rtaudio), [`github.com/CorvusPrudens/bevy_seedling/releases`](https://github.com/CorvusPrudens/bevy_seedling/releases).

### 2.3 `bevy_seedling 0.9.0` Ergonomics & Diagnostics

For Bevy-based hosts or tools, `bevy_seedling 0.9.0` (`~7.5K` SLoC, `MIT OR Apache-2.0`) exposes Firewheel nodes as Bevy ECS entities ([`docs.rs/bevy_seedling`](https://docs.rs/bevy_seedling/latest/bevy_seedling/)):

- **Static & dynamic sampler pools** for zero-allocation arcade SFX polyphony.
- **Node bypassing (`AudioBypass` component)** to toggle effects (e.g., pause-menu low-pass filter, CRT cabinet speaker EQ) without tearing down graph edges.
- **Real-time audio diagnostics (on by default)**: Estimates audio-thread callback CPU usage and optional per-node CPU load — directly useful for ROC Arcade frame-budget regression tests.
- **Removable `symphonia` decoder**: `symphonia` can be customized via `AudioLoaderConfig` or **disabled completely** when a cartridge supplies raw PCM or procedural synth streams, cutting Wasm binary size.

## 3. Failure Modes, Caveats & Breaking Churn

1. **Pre-1.0 breaking cadence**: `firewheel-core` has shipped `32` releases with `14` breaking changes between Oct 2024 and Nov 2026 (`0.1` -> `0.15.0`) ([`lib.rs/crates/firewheel-core`](https://lib.rs/crates/firewheel-core)). Pin exact minor versions and wrap Firewheel behind a thin ROC Arcade audio host trait.
2. **Wasm multi-threading header dependency**: Multi-threaded WebAudio (`web_audio` + `AudioWorklet`) requires `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp` headers on the host page. Single-threaded Wasm audio remains constrained by main-thread jitter.
3. **`bevy_audio` symbol collisions**: When using `bevy_seedling`, `bevy_audio` must be excluded (`default-features = false`), and any third-party crate pulling `bevy` with default features will re-introduce ambiguous `Volume`/`PlaybackSettings` symbols ([`docs.rs/bevy_seedling`](https://docs.rs/bevy_seedling/latest/bevy_seedling/)).
4. **Immutable `SamplePlayer::volume` in `bevy_seedling`**: Dynamic per-voice fades or ducking require attaching a `VolumeNode` effect rather than mutating `SamplePlayer::volume` post-spawn.
5. **Determinism & rollback rewind**: Like all asynchronous OS-callback audio engines, Firewheel's audio thread runs on wall-clock sample counts rather than deterministic game ticks. For GGPO/GGRS rollback or [ROC Arcade audio rewind](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md), sound triggers must be reconciled from confirmed/predicted game-tick diffs (suppressing duplicate retriggers during rollback resimulation).

## 4. Comparative Matrix: Firewheel vs. Kira, `miniaudio` & `SDL3_mixer`

| Dimension                   | Firewheel `0.15` (+ `bevy_seedling 0.9`)                                     | Kira                                                              | `miniaudio 0.11.26`                                      | `SDL3_mixer 3.2.6`                              |
| :-------------------------- | :--------------------------------------------------------------------------- | :---------------------------------------------------------------- | :------------------------------------------------------- | :---------------------------------------------- |
| **Language & license**      | Pure Rust (`MIT OR Apache-2.0`, Rust 2024)                                   | Pure Rust (`MIT OR Apache-2.0`)                                   | C single/split header (`MIT-0` / public domain)          | C (`zlib`)                                      |
| **Audio graph model**       | Arbitrary DAG (1-to-N, N-to-1) + custom DSP nodes + silence skipping         | Tracks, sends, clocks, tweens (higher-level expressive music API) | Node graph + engine + raw device callbacks               | Track-based mixer & audio graph                 |
| **Real-time safety**        | Lock-free ring buffers + deferred `collector` GC (zero mutexes)              | Lock-free command queues                                          | Lock-free ring buffers (manual C safety)                 | C callback threads                              |
| **Wasm / Android story**    | `cpal` (Android/iOS/Wasm) + `web_audio` multi-threaded Wasm (`AudioWorklet`) | `cpal` / WebAudio (historically tighter Wasm constraints)         | Native AAudio (Android) + AudioWorklet (Emscripten/Wasm) | Native Android + Emscripten Wasm                |
| **Nix / hermetic build**    | **High** (`cpal` pure Rust); `rtaudio` needs CMake/ALSA                      | **High** (pure Rust)                                              | **High** (zero external deps, C compiler only)           | Medium (SDL3 CMake toolchain)                   |
| **Best fit for ROC Arcade** | **Primary Rust host mixer + custom chiptune/PCM DSP nodes**                  | Rhythm/musical-clock games needing rich tweened stems             | C/Zig/Roc FFI hosts wanting zero Rust runtime overhead   | Hosts already standardized on SDL3 + SDL3_image |

## 5. Concrete Recommendations for ROC Arcade (`#28437`)

1. **Evaluate standalone `firewheel 0.15` (with `firewheel-cpal`, without `rtaudio`) as the Rust ROC Arcade host audio engine**: Keeping `rtaudio` out of default features avoids CMake/ALSA/JACK build complexity in hermetic Nix builds while covering desktop, Android, and Wasm from one lock-free Rust graph.
2. **Implement a custom Firewheel generator node for cartridge PCM / chiptune streams**: Rather than decoding compressed files per frame, a ROC Arcade cartridge can push deterministic 48 kHz stereo PCM frames (or [Furnace command-stream](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md) synth ticks) into a lock-free ring buffer consumed by a custom `firewheel_core::node::AudioNodeProcessor`, disabling `symphonia` to keep Wasm builds tiny.
3. **Use `AudioBypass` and static voice pools for cabinet/launcher UX**: Pre-allocate a fixed pool of SFX voices (leveraging Firewheel's silence-skip optimization) and wire a bypassable master EQ/low-pass node for pause menus and attract-mode volume ducking.
4. **Enforce COOP/COEP headers on `launchpad` web arcade hosting**: Enable `SharedArrayBuffer` on Cloudflare Pages/Workers so Firewheel's `web_audio` multi-threaded `AudioWorklet` path runs without main-thread frame drops.

## 6. Related Catalog Entries

- [Kira: Rust Expressive Game Audio, Clocks, Tweens, Mixer, and Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- [`miniaudio 0.11.22` to `0.11.26`: Split C Header, AAudio, AudioWorklet, and Ring Buffer Safety (2026)](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
- [`SDL3_mixer 3.2.6`: Audio Graph, Tracks, and Memory Buffer Mixing (2026)](./sdl3-mixer-326-audio-graph-tracks-and-memory-buffer-mixing-2026.md)
- [Furnace Tracker `0.6.8` to `0.7` (2025–2026): Multi-System Arcade Sound Chips, VGM, and Command-Stream Audio Pipeline](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
- [ROC Arcade Fixed-Point Determinism and Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)
- [Bevy `0.16` to `0.20`: ECS Relationships, GPU-Driven Rendering, Solari, and Feature Collections (2026)](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
