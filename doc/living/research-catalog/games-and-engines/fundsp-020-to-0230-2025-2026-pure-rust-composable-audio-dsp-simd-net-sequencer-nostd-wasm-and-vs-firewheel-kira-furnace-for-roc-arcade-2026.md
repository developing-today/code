# FunDSP (`0.20` – `0.23.0`, 2025–2026): Pure-Rust Composable Audio DSP Graph, SIMD Block Processing, `Net`/`Sequencer` Real-Time Backends & Deterministic Procedural SFX vs. Firewheel, Kira, and Furnace for ROC Arcade

- **Slug**: `fundsp-020-to-0230-2025-2026-pure-rust-composable-audio-dsp-simd-net-sequencer-nostd-wasm-and-vs-firewheel-kira-furnace-for-roc-arcade-2026`
- **Lane**: Lane 1 — Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Completed (`r2` deep dive, `2026-12-30`)
- **Next Refresh**: `2027-06-30`
- **Related Epic / Issue**: `Refs #20785`, `Refs #28437`
- **Related Catalog Articles**:
  - [Firewheel 0.15 & Bevy Seedling Real-Time Rust Audio Graph](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
  - [Kira Rust Expressive Game Audio & Wasm Limits](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [Kira Beat Clocks vs. Sokol Audio for ROC Arcade](./kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md)
  - [FamiStudio 4.5.5 NES Sound Engine vs. Furnace & Kira](./famistudio-455-nes-sound-engine-vs-furnace-tracker-and-kira-for-roc-arcade-chiptune-2026.md)
  - [Furnace Command Stream & VGM Synth Driver vs. Kira](./furnace-command-stream-and-vgm-synth-driver-vs-kira-for-roc-arcade-chiptune-audio-2026.md)
  - [miniaudio 0.11.22–0.11.26 AAudio, AudioWorklet & Ring-Buffer Safety](./miniaudio-01122-to-01126-split-c-header-aaudio-audioworklet-and-ring-buffer-safety-2026.md)
  - [OpenAL Soft 1.24–1.25.2 vs. Firewheel, Kira & SDL3_mixer](./openal-soft-124-to-1252-2025-2026-cpp20-xml-abi-sdl3-backend-android-16kb-oboe-and-lgpl2-boundary-vs-firewheel-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
  - [Easel Incremental Rollback Netcode & Audio Slip](./easel-dec-2026-100pct-incremental-rollback-netcode-exponential-flattening-audio-slip-and-language-level-determinism-vs-ggrs-for-roc-arcade-2026.md)
  - [GGPO Rollback Netcode Determinism & Audio Costs](./ggpo-rollback-netcode-determinism-snapshot-and-audio-costs-2026.md)

## Executive Summary

**FunDSP** ([`SamiPerttu/fundsp`](https://github.com/SamiPerttu/fundsp), [`docs.rs/fundsp` `0.23.0`](https://docs.rs/fundsp)) is a dual-licensed **MIT / Apache-2.0**, pure-Rust audio synthesis and digital signal processing (DSP) library created by Sami Perttu. Following its `0.20.0` milestone (Oct 2024), FunDSP shipped a rapid January 2026 release wave (**`0.21.0` → `0.22.0` → `0.23.0` on Jan 7, 2026**), cementing a dual static/dynamic architecture (`AudioNode` + `AudioUnit`), 64-sample `wide::f32x8` SIMD block processing, `no_std` (with `alloc`) and WebAssembly portability, analytic linear-network frequency-response verification, and lock-free `Net`/`Sequencer` frontend–backend splits ([`docs.rs/fundsp`](https://docs.rs/fundsp)).

Crucially, FunDSP is **not** a hardware audio backend (it pairs with `cpal`, `firewheel`, `rodio`, `miniaudio`, or WebAudio `AudioWorklet` for device I/O). Its unique strength for **ROC Arcade (`#28437`)** is **zero-asset-bloat, deterministic procedural SFX and retro/arcade synthesis**: a laser zap, explosion, hit-stop impact, or FM/PolyBLEP chiptune voice can be authored as a single algebraic Rust expression with compile-time channel-arity checking, deterministic seeded phase, `reset()` rewindability, and `ReplayMode::All` sample-accurate sequencing.

## History, Releases & Ecosystem (2022–2026)

- **Release Cadence**: Launched `0.1.0` in January 2022; reached `0.20.0` in October 2024 and jumped to **`0.21.0` (Jan 3, 2026)**, **`0.22.0` (Jan 7, 2026)**, and **`0.23.0` (Jan 7, 2026)** ([`docs.rs/fundsp`](https://docs.rs/fundsp)).
- **Core Dependency Stack (`0.23.0`)**: `wide ^1.1.1` (portable `f32x8` SIMD), `thingbuf ^0.1.6` (lock-free SPSC ring buffer), `microfft ^0.6.0`, `resampler ^0.4.0` (FIR sinc resampling across 16 kHz–384 kHz), `numeric-array ^0.6.1`, `libm ^0.2.15`, optional `symphonia ^0.5.5` (`files` feature for `Wave::load`), and optional `fft-convolver ^0.3.0` (`fft` feature). Dev-dependencies explicitly include `assert_no_alloc ^1.1.2` and `criterion ^0.8.1` for real-time allocation and benchmark testing ([`docs.rs/fundsp`](https://docs.rs/fundsp)).
- **2026 Ecosystem Adoption**:
  - **Game Engines**: `bevy_fundsp` (older Bevy `^0.11`) has been superseded by the more active fork [`bevy_procedural_audio`](https://docs.rs/bevy_procedural_audio/latest/bevy_procedural_audio/prelude/fn.semitone_ratio.html) ([Bevy Assets](https://bevy.org/assets/)).
  - **Live MIDI & Plugins**: [`midi_fundsp` `0.8.0`](https://lib.rs/crates/midi_fundsp) (May 2026, Rust 2024, `fundsp 0.23+std+fft` + `midir` + `cpal`) builds live polyphonic MIDI synths; CLAP plugin suites like [`superduper-dsp`](https://github.com/fortunto2/superduper-dsp/blob/main/CLAUDE.md) build Valhalla-style cascaded reverbs on `fundsp 0.23`.
  - **WASM & DSLs**: Production Rust/WASM audio apps (e.g., [CodeToAudio / Walzer](https://codetoaudio.com/walzer/0.2/engine/THIRD_PARTY_NOTICES.txt)) ship `fundsp 0.23.0` compiled to WebAssembly; `lapis` interprets a subset of FunDSP's prelude syntax as a live DSL, and `quartz` provides a cross-platform visual DSP playground ([`SamiPerttu/fundsp`](https://github.com/SamiPerttu/fundsp)).

## Architecture & Design Trade-Offs

### 1. Dual Static (`AudioNode`) vs. Dynamic (`AudioUnit`) Component Systems

FunDSP bridges compile-time zero-cost DSP and runtime graph mutation through two interoperable traits ([`docs.rs/fundsp`](https://docs.rs/fundsp)):

| Property                | `AudioNode` (Static)                                                          | `AudioUnit` (Dynamic)                                        |
| :---------------------- | :---------------------------------------------------------------------------- | :----------------------------------------------------------- |
| **Dispatch & Inlining** | Static, monomorphized, fully inlined                                          | Dynamic (`Box<dyn AudioUnit>`), object-safe                  |
| **Allocation**          | Stack-allocated (except buffer-backed nodes)                                  | Heap-allocated                                               |
| **Channel Arity**       | Type-level constants (`typenum`: `U0`, `U1`, `U2`...) checked at compile time | Fixed at runtime construction                                |
| **Interoperability**    | Wrapped in `An<X>` (which implements `AudioUnit`)                             | Lifted back to `AudioNode` via `unit::<I, O>(Box::new(...))` |

- **Algebraic Graph Notation (No Macros)**: Native Rust operators compose graphs without proc-macros: `>>` (pipe/series), `&` (bus/parallel sum with identical connectivity), `^` (branch/split input to disjoint outputs), `|` (stack/disjoint parallel union), `!` (thru/pass extra parameter inputs), plus `*`, `+`, `-` with scalar `f32` broadcasting. Because combinators consume their arguments, static graphs are **acyclic by construction** (explicit feedback requires `feedback()` or `fdn()`).
- **Preludes (`prelude32` vs. `prelude64`)**: All audio samples at node boundaries are `f32`, while `fundsp::prelude32` uses 32-bit internal filter/oscillator state for maximum speed and `fundsp::prelude64` uses 64-bit internal state for higher numerical precision (e.g., high-Q Simper SVF and Moog ladder filters).

### 2. SIMD Block Processing (`MAX_BUFFER_SIZE = 64`)

- Single-sample `tick()` / `get_mono()` / `get_stereo()` calls are ergonomic for prototyping, but FunDSP's high-performance path is **block processing** via `process()` over noninterleaved 64-sample buffers (`MAX_BUFFER_SIZE = 64`) explicitly accelerated with `wide::f32x8` ([`docs.rs/fundsp`](https://docs.rs/fundsp)).
- **`BufferArray::<U2>`** stores multichannel blocks completely on the stack (zero heap allocations), while **`BufferVec`** allows runtime channel counts. `BlockRateAdapter` wraps zero-input generators to run block processing behind single-sample APIs, and `biquad_bank()` runs 4-channel `f64` or 8-channel `f32` SIMD biquad filters in parallel.

### 3. Real-Time Thread Safety: `Net`, `Sequencer`, `Shared` & `listen`

- **`Net` Frontend / Backend**: For dynamic graphs (e.g., swapping effects or adding voices at runtime), `net.backend()` produces a real-time-safe audio-thread renderer. Mutations (`replace`, `crossfade(id, Fade::Smooth, 1.0, ...)`, graph chaining) happen on the control thread and publish atomically via `net.commit()`.
- **`Sequencer` Frontend / Backend**: Schedules dynamic sound events with **sample-accurate** start/end times and smooth fade-in/fade-out envelopes (`push`, `push_relative`, `edit_relative`), returning an `EventId` for live cancellation/fade-out. Setting `ReplayMode::All` retains events so `reset()` replays the exact timeline deterministically.
- **Lock-Free Parameter Control**: `shared(val)` creates atomic floats read inside graphs via `var(&shared)` (typically smoothed with `>> follow(0.1)` to avoid zipper noise), while `listen(node)` attaches a lock-free setting channel (`Setting::center_q`, `Setting::attack_release`, addressable up to 4 levels deep via `.left()`, `.right()`, `.index(i)`, `.node(id)`).

### 4. Deterministic Phase & Analytic Signal Flow Analysis

- **Deterministic Pseudorandom Phase**: Generator phases are seeded deterministically from graph topology and node position (so `noise() | noise()` is automatically decorrelated stereo, yet repeatable), and can be pinned explicitly via `.seed(n)` or `.phase(p)` ([`docs.rs/fundsp`](https://docs.rs/fundsp)).
- **Analytic Frequency & Latency Analysis**: Linear subgraphs (filters, delays, mixing, scaling) expose exact analytic transfer functions via `response(ch, hz)` / `response_db()` and causal latency calculation, enabling unit tests that assert filter attenuation or automatic pre-delay compensation.

## Failure Modes, Risks & Performance Gotchas

1. **Debug-Build Underruns**: Deeply nested generic combinators rely heavily on LLVM inlining. As `midi_fundsp` explicitly warns, **compiling in `--debug` yields poor/glitchy audio** ([`midi_fundsp`](https://lib.rs/crates/midi_fundsp)). Always set `[profile.dev.package.fundsp] opt-level = 3` in workspace `Cargo.toml` for playable dev builds.
2. **Hidden First-Use Allocations & `allocate()`**: Before sending a manual `AudioNode` or `AudioUnit` to a real-time audio callback, callers **must** call `.allocate()` (automatic in `Net` and `Sequencer`). Moreover, bandlimited wavetable oscillators (`saw`, `square`, `pulse`, `triangle`, `hammond`, `organ`) allocate global wavetables on first use; for strict zero-allocation or tiny-memory targets, prefer **PolyBLEP** (`poly_saw`, `poly_square`, `poly_pulse`) or DSF oscillators.
3. **Compile-Time & Type-Size Explosion**: Large static `AudioNode` graphs generate massive nested `typenum` types (average `docs.rs` build duration is ~51s, and `fundsp 0.23.0` failed its initial `docs.rs` build; `examples/type.rs` exists specifically to decode opaque compiler errors) ([`docs.rs/fundsp`](https://docs.rs/fundsp)). Insert `Net::wrap(...)` or `unit::<I, O>(...)` type-erasure boundaries between major synth voices or effect buses.
4. **`no_std` Limits**: Disabling `default-features` enables `no_std`, but **`alloc` is still required** for allocating components, and both `Wave` file I/O (`symphonia`) and FFT convolution (`fft-convolver` / `rustfft`) are disabled ([`SamiPerttu/fundsp`](https://github.com/SamiPerttu/fundsp)).

## Comparison vs. Firewheel, Kira, Rodio & Furnace for ROC Arcade

| Dimension                   | FunDSP (`0.23.0`)                                                          | Firewheel (`0.15`)                 | Kira                                  | Furnace / FamiStudio                     |
| :-------------------------- | :------------------------------------------------------------------------- | :--------------------------------- | :------------------------------------ | :--------------------------------------- |
| **Primary Role**            | Procedural DSP & synthesis engine                                          | Real-time-safe audio graph & mixer | Expressive game audio (clocks/tweens) | Retro hardware-accurate chiptune tracker |
| **Device I/O Built-in?**    | No (bring `cpal`, `firewheel`, `AudioWorklet`)                             | Yes (`cpal` + WebAudio)            | Yes (`cpal` + WebAudio)               | Export / synth driver                    |
| **Procedural SFX / Synths** | **Best-in-class** (60+ opcodes, FM, SVF, Moog, FDN reverb, Karplus-Strong) | Custom nodes (bring your own DSP)  | Sample-playback focused               | Chip-emulated chiptune tracks            |
| **`no_std` + Wasm**         | `no_std` (`alloc`) + Wasm proven (`0.23.0`)                                | `std` + Wasm AudioWorklet          | `std`; WebAudio caveats               | C++/C# tooling + drivers                 |
| **Determinism / Rollback**  | **High** (seeded phase, `reset()`, `ReplayMode::All`)                      | Sample-accurate graph scheduling   | Beat clocks; less rewind-oriented     | Deterministic tick/command stream        |
| **License**                 | **MIT OR Apache-2.0**                                                      | MIT / Apache-2.0                   | MIT / Apache-2.0                      | GPLv2 (Furnace) / MIT (FamiStudio)       |

## Cross-Platform, Wasm & Android Implications

- **WebAssembly (Browser / ROC Arcade Web)**: FunDSP `0.23.0` compiles cleanly to `wasm32` (`default-features = false` avoids filesystem/`symphonia` bloat) and runs inside an `AudioWorklet` or Firewheel WebAudio node with predictable 64-sample block processing (`MAX_BUFFER_SIZE = 64`, half of WebAudio's standard 128-frame render quantum—two exact FunDSP blocks per `AudioWorkletProcessor::process` call!).
- **Android (ARM64 / 16 KB Pages)**: Pure Rust with no native C/C++ audio libraries (`libm` + `wide` NEON SIMD), avoiding NDK ABI and 16 KB page alignment headaches when hosted inside an Oboe/AAudio/`cpal` or Firewheel callback.
- **Roc Host ABI**: A Roc Arcade host can expose a compact, data-driven SFX trigger API (e.g., `(SoundId, pitch_hz, pan, gain, seed)`) backed by a Rust `fundsp::Sequencer` or `firewheel` node running pre-allocated FunDSP patches—keeping Roc game modules pure and free of large `.wav`/`.ogg` asset bundles.

## Relevance to `developing-today/code` (ROC Arcade `#28437`, `id`, `Launchpad`)

1. **ROC Arcade Procedural SFX Bank (Zero-Asset Cartridges)**: Build a reusable MIT/Apache-2.0 `roc-arcade-synth` Rust crate wrapping FunDSP `0.23.0` (`prelude32`, PolyBLEP + noise + SVF + `adsr_live` + `limiter_stereo`) to generate retro arcade SFX (coin, jump, laser, explosion, hit-stop, powerup) procedurally in `< 50 KB` of code instead of shipping megabytes of `.wav` files.
2. **Firewheel + FunDSP Hybrid Host**: Use **Firewheel** (or `cpal` + WebAudio `AudioWorklet`) as the real-time device/mixer host and embed **FunDSP** inside custom Firewheel generator/effect nodes—getting Firewheel's hardware/WebAudio graph scheduling alongside FunDSP's rich synthesis opcodes.
3. **Deterministic Audio for Rollback & Replays**: Leverage FunDSP's `.seed()` / `.phase()` pinning, `reset()`, and `Sequencer(..., ReplayMode::All)` so headless CI golden tests and replay tools can render deterministic audio hashes and verify zero-allocation callbacks via `assert_no_alloc`.

## Primary Citations & References

1. [FunDSP `0.23.0` Documentation (`docs.rs/fundsp`)](https://docs.rs/fundsp) — Official API reference, `0.21.0`–`0.23.0` Jan 2026 release dates, dependency list (`wide`, `thingbuf`, `assert_no_alloc`, `resampler`, `symphonia`), `AudioNode`/`AudioUnit`, `Net`/`Sequencer`, SIMD `MAX_BUFFER_SIZE = 64`, and signal-flow analysis.
2. [FunDSP GitHub Repository (`SamiPerttu/fundsp`)](https://github.com/SamiPerttu/fundsp) — Composable graph notation, `no_std` feature configuration, related projects (`bevy_procedural_audio`, `lapis`, `midi_fundsp`, `quartz`), and MIT/Apache-2.0 licensing.
3. [`midi_fundsp` (`lib.rs/crates/midi_fundsp`)](https://lib.rs/crates/midi_fundsp) — `0.8.0` (May 2026, Rust 2024, `fundsp 0.23+std+fft`), real-time `--release` requirement, and `cpal`/`midir` integration notes.
4. [`bevy_procedural_audio` (`docs.rs`)](https://docs.rs/bevy_procedural_audio/latest/bevy_procedural_audio/prelude/fn.semitone_ratio.html) — Actively maintained Bevy integration fork for FunDSP.
5. [Bevy Assets — `bevy_fundsp`](https://bevy.org/assets/) — Legacy Bevy `^0.11` FunDSP plugin listing.
6. [CodeToAudio / Walzer Third-Party Notices](https://codetoaudio.com/walzer/0.2/engine/THIRD_PARTY_NOTICES.txt) — Production Rust/WASM deployment of `fundsp 0.23.0`.
7. [`superduper-dsp` (`github.com/fortunto2/superduper-dsp`)](https://github.com/fortunto2/superduper-dsp/blob/main/CLAUDE.md) — Production CLAP audio plugins built on `fundsp 0.23`.
8. [The Rust How-to Book — Multimedia: Audio](https://john-cd.com/rust_howto/categories/multimedia_audio/index.html) — Ecosystem layering of `cpal`/`rodio` (device I/O) with `fundsp`/`dasp`/`rubato` (DSP and resampling).

## Living Roc Host ABI Cross-Reference

Pure-Rust `no_std`/Wasm audio DSP and sequencer integrations for ROC Arcade cartridges under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `8e56d348149c`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
