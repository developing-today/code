# Kira Beat Clocks & Mixer vs. `sokol_audio.h` Procedural Synth for `Roc` Arcade

- **Slug**: `kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter`
- **Category**: Deterministic Game Audio & Cross-Platform Host Architecture
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Kira Rust Expressive Game Audio: Clocks, Tweens, Mixer & Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [sokol_gfx Vulkan Resource Views, sokol-shdc & Zig/Rust Arcade Hosts (2026)](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
  - [ROC Arcade Program Census](../../../roc-arcade-program/CENSUS.md)
  - [ROC Arcade Program Requirements](../../../roc-arcade-program/REQUIREMENTS.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Hosting audio for the 298-game **ROC Arcade** catalog pits two sharply different designs against each other: **Kira (`0.12.6`)**, a high-level, backend-agnostic Rust game audio engine with sample-accurate `Clock` scheduling, `Tween`/`Easing` parameter automation, sub-track `Effect` mixers, `Modulator`s, and `Spatial` audio ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)), versus **`sokol_audio.h`**, a standalone C99 single-header streaming PCM backend offering either a raw audio-thread callback or a main-loop push ring buffer over tightly packed 32-bit float samples ([floooh/sokol `sokol_audio.h`](https://github.com/floooh/sokol/blob/master/sokol_audio.h)). Because pure `Roc` game cores (`App.roc`) must remain deterministic across native desktop, Android, Wasm, and rollback netplay, **neither library should own gameplay state**: the clean architecture emits declarative audio commands from `Roc`, using **Kira** (with optional custom procedural `Sound` implementations and `assert_no_alloc`) for expressive music/rhythm/SFX hosts, and **`sokol_audio.h`** for minimal C/Zig/Wasm chiptune hosts where binary size and raw PCM determinism dominate.

## 2. Side-by-Side Architecture Comparison

| Dimension                 | Kira (`0.12.6`, Rust)                                                                                                                    | `sokol_audio.h` (C99 / Zig / Rust FFI)                                                                                   |
| ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| **Abstraction Level**     | Full game audio engine (`AudioManager`, `TrackBuilder`, `Clock`, `Tween`, `Modulator`, `Spatial`)                                        | Thin OS audio-stream abstraction (32-bit float PCM `-1.0..+1.0`, tightly packed mono/stereo frames)                      |
| **Execution Model**       | Lock-free gameplay→audio command queues (`command_writers_and_readers`) over `cpal` backend                                              | Two mutually exclusive modes: **Callback** (separate audio thread except Emscripten) or **Push** (main-loop ring buffer) |
| **Asset Decoding**        | Built-in `symphonia` (`mp3`, `ogg`, `vorbis`, `flac`, `wav`, `pcm`) via `StaticSoundData` & `StreamingSoundData`                         | None (bring your own decoder or procedural synthesizer)                                                                  |
| **Beat & Parameter Sync** | First-class `Clock` (`ClockSpeed::TicksPerMinute`), `StartTime`, `Tween`/`Easing`, `FilterBuilder`                                       | Manual sample-counter arithmetic inside the PCM generator                                                                |
| **Real-Time Safety**      | Optional `assert_no_alloc` feature panics if audio thread allocates/deallocates; `cpal-realtime` default                                 | Zero-allocation C99 callback by design when paired with fixed-state synth                                                |
| **Dev-Build Trap**        | Explicit docs warning: unoptimized `dev` builds cause poor playback & slow loading; set `opt-level = 3` for `kira`, `cpal`, `symphonia*` | Minimal C99 overhead even in debug builds                                                                                |

## 3. Mechanics & Deterministic Host Patterns

### 3.1 Kira (`0.12.6`) Building Blocks

- **Cargo features**: Default features enable `cpal`, `cpal-realtime`, `cpal-realtime-dbus`, and `symphonia` (`mp3`, `ogg`, `vorbis`, `flac`, `wav`, `pcm`). Optional `serde` supports serializing settings, and `assert_no_alloc` enforces allocation-free audio-thread execution in test/CI builds ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- **Custom procedural synthesis inside Kira**: Kira is not limited to pre-recorded files. Implementing Kira's `Sound`, `Effect`, and `Modulator` traits with `command_writers_and_readers` lets a host run a deterministic chiptune/FM synthesizer _inside_ Kira's mixer graph, gaining sub-track reverb/low-pass `FilterBuilder` effects, `Tween` ducking, and `Clock`-quantized note triggers without giving up procedural audio ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- **Mandatory Cargo profile rule**: Per Kira's crate documentation, workspace `Cargo.toml` must enable `[profile.dev.package.kira] opt-level = 3` (alongside `cpal` and `symphonia*`) so debug-mode arcade iteration does not crackle or stall asset loading.

### 3.2 `sokol_audio.h` Dual Modes

- **Callback mode**: Registers a stream callback invoked from a dedicated OS audio thread on desktop/mobile (and on the WebAudio callback / main thread in Emscripten), writing tightly packed 32-bit float frames directly ([floooh/sokol `sokol_audio.h`](https://github.com/floooh/sokol/blob/master/sokol_audio.h)).
- **Push mode**: Lets the simulation loop push small PCM blocks into `sokol_audio`'s internal ring buffer, matching fixed-timestep 60 Hz arcade loops that already synthesize `sample_rate / 60` samples per frame.

### 3.3 Rollback Netplay (`GGRS`) & Determinism Boundary

- **Rule 1 (Never read audio time in simulation)**: Neither Kira's `Clock` nor `sokol_audio`'s sample cursor may feed back into `App.roc` gameplay physics or RNG; `App.roc` stays frame-indexed (`tick: U64`) and emits pure declarative `AudioCmd` values.
- **Rule 2 (Confirmed-frame gating vs. speculative SFX)**: During `GGRS` rollback, transient impact SFX triggered on unconfirmed frames should either be deduplicated by `(tick, sound_id)` or re-triggered only when a rollback invalidates the frame, while background music tracks (`Clock` / `Tween`) run continuously on confirmed time to avoid jarring audio stutters.
- **Rule 3 (Procedural synth snapshotting)**: For chiptune games requiring exact audio state replay across save-states, a pure fixed-point/float synth state struct (running either under `sokol_audio.h` push mode or as a custom Kira `Sound`) can be snapshotted alongside game state—something decoded `StreamingSoundData` handles cannot cheaply do.

## 4. Trade-Offs & Failure Modes

- **Wasm streaming & memory footprint**: In browser/Wasm builds, disk-backed `StreamingSoundData` is unavailable; Kira hosts must embed compact OGG/Vorbis loops via `StaticSoundData::from_cursor` or synthesize music procedurally via a custom `Sound` trait. `sokol_audio.h` avoids bundling `symphonia` entirely, shrinking `.wasm` payloads substantially for retro cartridges.
- **Audio-thread allocation regressions**: Without `assert_no_alloc` enabled in Kira CI tests, accidental `Vec`/`String` allocations inside custom `Sound` or `Effect` implementations cause periodic buffer underruns on Linux/Android.
- **Push-mode ring-buffer drift**: In `sokol_audio.h` push mode, frame-rate jitter (e.g., 59.94 Hz vs. 60 Hz or tab throttling in browsers) can underflow or overflow the ring buffer unless the host dynamically adjusts samples-per-frame by ±1–2 samples based on `saudio_expect()`.

## 5. Cross-Platform, Wasm & Android Implications

- **Desktop (Linux/macOS/Windows)**: Kira over `cpal` (`cpal-realtime` + `cpal-realtime-dbus` on Linux) handles device routing, effects, and beat-locked music cleanly; `sokol_audio.h` provides zero-dependency C/Zig parity with `sokol_gfx`.
- **Browser / Wasm**: Both require user-gesture audio context unlock before playback. `sokol_audio.h` runs on the Emscripten WebAudio path with minimal binary overhead; Kira works with `StaticSoundData` or custom procedural `Sound` traits, avoiding `StreamingSoundData`.
- **Android (Launchpad)**: Both map onto Android's native audio stack (AAudio/Oboe via `cpal` in Kira; OpenSL ES / AAudio in `sokol_audio.h`), where buffer-size negotiation and real-time thread priority dominate end-to-end latency.

## 6. Evidence Classification

### Verified Facts

- Kira `0.12.6` provides `AudioManager`, `StaticSoundData`, `StreamingSoundData`, `Tween`/`Easing`, `TrackBuilder` sub-tracks with `FilterBuilder` effects, `Clock`/`ClockSpeed::TicksPerMinute`, `StartTime`, `Modulator`, and `Spatial`, plus custom `Sound`/`Effect`/`Modulator` traits using `command_writers_and_readers` ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- Kira's default features include `cpal`, `cpal-realtime`, `cpal-realtime-dbus`, and `symphonia` (`mp3`, `ogg`, `vorbis`, `flac`, `wav`, `pcm`); optional features include `serde` and `assert_no_alloc` (which panics on audio-thread allocation/deallocation) ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- Kira's documentation explicitly warns that unoptimized `dev` profiles cause poor audio playback and slow file loading and recommends `[profile.dev.package.kira] opt-level = 3` (alongside `cpal` and `symphonia*`) ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- `sokol_audio.h` is a standalone C99 header offering two mutually exclusive modes—Callback (separate audio thread except Emscripten) and Push (main-loop ring buffer)—using tightly packed 32-bit float samples in `-1.0..+1.0` ([floooh/sokol `sokol_audio.h`](https://github.com/floooh/sokol/blob/master/sokol_audio.h)).

### Vendor / Project Claims

- Kira positions itself as an expressive, backend-agnostic game audio library tailored for adaptive music and real-time parameter tweens ([Kira 0.12.6 Docs.rs](https://docs.rs/kira/latest/kira/)).
- `sokol` positions `sokol_audio.h` as a minimal, cross-platform C99 audio-streaming backend designed to pair cleanly with `sokol_app.h` and `sokol_gfx.h` ([floooh/sokol](https://github.com/floooh/sokol)).

### Speculation & Open Benchmark Questions

- Real-world Android AAudio/Oboe end-to-end latency delta between Kira (`cpal`) and `sokol_audio.h` on target Launchpad hardware has not yet been measured in this repo and requires a device-level loopback benchmark.
- Whether ROC Arcade's 298-game catalog should standardize on a single hybrid Rust host (Kira + a shared custom procedural chiptune `Sound` crate) vs. maintaining a parallel `sokol_audio.h` C/Zig host for ultra-small Wasm cartridges remains an architectural choice to validate against Wasm bundle-size budgets.

## 7. Primary Citations

1. [Kira `0.12.6` Crate Documentation (Docs.rs)](https://docs.rs/kira/latest/kira/) — Full API surface (`AudioManager`, `Clock`, `Tween`, `TrackBuilder`, `FilterBuilder`, `Modulator`, `Spatial`), default/optional features (`assert_no_alloc`, `symphonia`, `cpal-realtime`), custom `Sound`/`Effect`/`Modulator` traits, and `dev` profile `opt-level = 3` warning.
2. [floooh/sokol `sokol_audio.h`](https://github.com/floooh/sokol/blob/master/sokol_audio.h) — Standalone C99 header API, Callback vs. Push modes, Emscripten threading note, and 32-bit float tightly packed frame format.
3. [floooh/sokol Repository](https://github.com/floooh/sokol) — Minimal cross-platform C99 header family overview.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade (`doc/roc-arcade-program/`, `#28437`)**: Define a single host-agnostic `AudioCmd` union in the Roc platform interface (`PlaySfx`, `SetMusicTempo`, `TriggerBeatEvent`, `SynthNote`, `TweenTrackGain`) so all 298 cartridges stay 100% deterministic and portable across Kira and `sokol_audio.h` hosts.
- **Roc (`pkgs/id/apps/*/core/App.roc`)**: Keep `App.roc` free of wall-clock audio queries; drive rhythm/beat games from fixed-timestep tick counters while letting Kira's `Clock` handle smooth audio-side quantization and `Tween` crossfades.
- **`id` & Super**: In the Rust workspace (`Cargo.toml`), add `[profile.dev.package.kira] opt-level = 3` (and `cpal`/`symphonia*`) whenever Kira is enabled, and run audio-thread CI checks with Kira's `assert_no_alloc` feature so Super's desktop host never regresses into allocation-induced audio glitches.
- **Launchpad (Android) & Fleet**: Add an automated Launchpad Android latency smoke test comparing `cpal`/AAudio vs. `sokol_audio.h` on physical devices, and let Fleet CI verify Wasm cartridge size budgets (flagging when `symphonia` + embedded OGG exceeds cartridge limits and recommending a custom procedural `Sound` synth instead).
