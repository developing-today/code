---
created: 2026-12-20
last-modified: 2026-12-21
last-modified: 2026-12-23
revision: 2
---

# MML & WebAudio Deterministic Chiptune Synthesis

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#20785`, `#28437`, `#28667`, `#28659`, `#28322`, `#28443`, `#27687`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`bbs-doorsys-fossil.md`](../protocols-standards/bbs-doorsys-fossil.md), [`tic80-fantasy-computer-ram-wasm-cartridges.md`](tic80-fantasy-computer-ram-wasm-cartridges.md), [`STATUS-lane1-b010.md`](../STATUS-lane1-b010.md)
- **Last Updated:** `2026-12-21`
- **Tracking Issue(s):** `#28667`, `#28659`, `#28322`, `#28443`, `#27687`, `#20785`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md), [`bbs-doorsys-fossil.md`](../protocols-standards/bbs-doorsys-fossil.md), [`wgpu-webgpu-graphics.md`](wgpu-webgpu-graphics.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Tracking Issue(s):** `#28667, #28659, #28322, #28443`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`bbs-doorsys-fossil.md`](../protocols-standards/bbs-doorsys-fossil.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Music Macro Language (MML) is a compact, human-readable text notation for encoding chiptune melodies, tempos, octaves, envelopes, and multi-channel SFX — ideal for procedural rendering inside WebAudio, native audio sinks, and tiny game cartridges.

## 2. Architecture / Mechanics / Specification

- **Text-Native Representation:** Channels like `T120 O4 L8 CDEFGAB` compile to deterministic note-event schedules in a few hundred bytes rather than megabytes of MP3/WAV blobs.
- **WebAudio Synthesis:** Maps square/triangle/sawtooth/noise oscillators + ADSR gain envelopes directly onto `AudioContext` / `AudioWorklet` sample clocks.
- **Accessibility & Budget:** Tiny asset footprint, zero binary CDN dependency, easy mute/volume/reduced-audio preferences.

## 3. State of the Art & Prior Art

- **Strengths:** Tiny bundle sizes (zero R2 blob churn for SFX), deterministic playback, shareable directly as graph text objects.
- **Limitations:** Requires browser user-gesture unlock before `AudioContext.resume()`, plus mobile battery/background tab handling.

## 4. Related Entities for Recursive Discovery

- [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md) — non-audio cues paired with SFX for deaf/hard-of-hearing accessibility.

## Supplemental: Relevance to `developing-today/code`

Directly aligns with `#28322` (`pkgs/id/packages/id-audio-mml/`, a landed zero-dependency pure Roc package exporting `Track`, `Tempo`, `Source`, `Midi`, `TempoMap`, and `Arrangement`), Super World bar music/jukebox scope (`#27687`), and Android `LaunchpadAudio` (`pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/LaunchpadAudio.java`).

## Change log

- r2 (2026-12-21): Upgraded to Active Baseline in Lane 1 `b010` with 4-channel fantasy-console alignment, `AudioWorklet` determinism notes, and `id-audio-mml` tempo-map cap guardrails.
  Directly aligns with `#28322` (`id-audio-mml` pure Roc shared kit, including `TempoMap.roc`), Super World bar music/jukebox scope (`#27687`), ROC Arcade Catalog (`#28437`), and Android `LaunchpadAudio` (`pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/LaunchpadAudio.java`).
- AudioWorklet deterministic fixed-point PCM synthesis for bit-exact cross-browser audio.
- **Strengths**: Tiny bundle sizes (zero R2 blob churn for SFX), deterministic playback across web and native hosts, and direct storage as plain-text graph objects.
- **Limitations**: Browsers require a user-gesture unlock before `AudioContext.resume()`, mobile OSes aggressively suspend background audio tabs, and WebAudio oscillator antialiasing varies subtly across Chromium/WebKit/Gecko unless rendered inside a custom `AudioWorklet` DSP.

## 3. State of the Art, Trade-Offs & Prior Art

- **Text-Native Representation**: Channels such as `T120 O4 L8 CDEFGAB` compile to deterministic note-event schedules in a few hundred bytes rather than megabytes of MP3/WAV blobs.
- **4-Channel Retro Alignment**: Mirrors classic 4-channel fantasy-console and handheld architectures (e.g., TIC-80's 4 configurable-waveform channels at 60 Hz tick granularity, WASM-4's 2 pulse + 1 triangle + 1 noise channels, and PICO-8's 4-channel synth), making cross-platform audio parity straightforward.
- **WebAudio Synthesis**: Maps square/triangle/sawtooth/noise oscillators + ADSR gain envelopes directly onto `AudioContext` / `AudioWorklet` sample clocks, avoiding `setTimeout` main-thread jitter.
- **Tempo-Map & Cap Safety**: Parsing and tempo-map composition must enforce strict event/tempo caps (see `id-audio-mml` tempo-map cap verification) so malformed or adversarial MML strings cannot trigger unbounded synthesis allocations.
- **Accessibility & Budget**: Tiny asset footprint, zero binary CDN dependency, easy mute/volume/reduced-audio preferences, and clean pairing with visual cues.
  Music Macro Language (MML) is a compact, human-readable text notation for encoding chiptune melodies, tempos, octaves, envelopes, and multi-channel SFX—ideal for procedural rendering inside WebAudio, native Android/desktop audio sinks, and tiny fantasy-console-style game cartridges.
- **Status:** `Active Baseline` (Upgraded in Lane 1 `b010`)
- r2 (2026-12-20): Upgraded from `Starter Draft` to `Deep Research Complete` (Lane 1 Batch 002) with `AudioWorklet` 128-frame quantum mechanics, `SharedArrayBuffer` vs `postMessage` trade-offs, autoplay/anti-pop failure modes, and `id-audio-mml` / `LaunchpadAudio.java` parity plan.
- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- **Pure Roc Shared Kit (`#28322`, `id-audio-mml`)**: Keeping MML parsing and event-schedule compilation in a zero-dependency pure Roc package lets all **294** ROC Arcade apps emit identical deterministic note schedules to **WebAudio** (browser/`id-explorer`), **Android `LaunchpadAudio`** (`pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/LaunchpadAudio.java`), and **Super World's bar jukebox** (`#27687`, `#28443`).
- **Concrete Next Actions**:
  1. Standardize a 4-channel + soft-limiter MML playback contract shared between `id-explorer` WebAudio (`AudioWorklet` / `AudioContext.currentTime` lookahead, no `SharedArrayBuffer` dependency) and Android `LaunchpadAudio.java` (matching 2–5 ms anti-pop release ramps and lifecycle pause/resume).
  2. Store user-authored jukebox tracks as plain-text MML nodes inside `id-graph-v1` so players can remix and share Super World arcade music in `< 2 KB` per song.
- [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md) — Pairing visual/ARIA cues with chiptune SFX for deaf/hard-of-hearing players.
- `nsf-gbs-vgm-chiptune-formats` (queued) — Hardware register-dump audio formats for retro console preservation.
- `web-audio-dsp-wasm-worklets` (queued) — Rust-to-Wasm `AudioWorklet` DSP crates (`fundsp`, `dasp`) and lock-free ring buffers.
- **Comparable Formats**: **MIDI / SoundFont** (richer instruments, but requires multi-MB `.sf2` banks), **VGM / NSF / GBS** (hardware register dumps requiring CPU/APU emulation), **Tracker modules (`.mod`/`.xm`/`.it`)** (sample-based, tens to hundreds of KB), and **MP3/Opus** (zero CPU synth cost, but megabytes per track and non-editable as text).
- **Key Trade-Offs & Verified Failure Modes**:
  1. **Audio Glitches from Main-Thread Jitter or Dynamic Wasm Compilation (Verified)**: Compiling Wasm inside `AudioWorkletGlobalScope` mid-stream or scheduling notes via `setTimeout` causes audible clicks/dropouts; pre-compile modules during init and schedule on `AudioContext.currentTime`.
  2. **Oscillator Clicks on Abrupt Stop (Verified)**: Stopping an oscillator at non-zero amplitude produces an audible DC pop; always apply a short 2–5 ms linear/exponential release ramp (`linearRampToValueAtTime`).
  3. **Multi-Channel Clipping**: Summing 4 full-amplitude square waves exceeds `±1.0` float range; route through a master `GainNode` (e.g., `0.25` per channel) + `DynamicsCompressorNode`.

### 2.1 MML Compilation to Deterministic Event Streams

1. **Text → Tick Schedule**: A pure parser (`id-audio-mml` in Roc) compiles an MML string into a flat, deterministic list of `(sample_or_tick_offset, channel, freq_hz_or_midi_note, duration, waveform, adsr_envelope)` events.
2. **Classic 4-Channel Chiptune Voice Model**: Mirrors NES/Game Boy/WASM-4 hardware—**2 Pulse/Square channels** (with variable 12.5% / 25% / 50% duty cycle), **1 Triangle/Sawtooth bass channel**, and **1 LFSR Noise channel** for percussion and retro SFX—plus optional simple 2-op FM synthesis for Sega/AdLib-era timbre.
3. **Sample-Accurate Lookahead Scheduling**: Rather than driving notes from `setTimeout`/`requestAnimationFrame` (which jitters by 16–50 ms), schedule notes ahead against `AudioContext.currentTime` (typically 50–100 ms lookahead window) or render directly inside an `AudioWorkletProcessor`.

### 2.2 WebAudio `AudioWorklet` & `SharedArrayBuffer` Patterns (Verified)

- **`AudioWorkletGlobalScope`**: Runs user-supplied JS or **WebAssembly DSP** on a dedicated real-time audio rendering thread processing fixed **128-frame render quanta** (~2.67 ms at 48 kHz), replacing the deprecated main-thread `ScriptProcessorNode` ([Chrome AudioWorklet Design Pattern](https://developer.chrome.com/blog/audio-worklet-design-pattern), [Web Audio API Cheat Sheet, Nov 2026](https://joellof.com/blog/web-audio-api-cheat-sheet/)).
- **Wasm + `SharedArrayBuffer` Ring Buffer**: For heavy custom synths or emulator audio cores, a Dedicated Worker writes PCM samples into a lock-free `SharedArrayBuffer` ring buffer coordinated via `Int32Array` + `Atomics`, while the `AudioWorkletProcessor` drains 128 frames per quantum with zero GC pauses.
- **No-COOP/COEP Fallback**: Because `SharedArrayBuffer` requires Cross-Origin Isolation (`COOP: same-origin`, `COEP: require-corp`), lightweight MML chiptune playback should **compile the MML score to compact event buffers sent once via `postMessage`** (or run standard `OscillatorNode` + `GainNode` lookahead scheduling), avoiding any mandatory `SharedArrayBuffer` requirement!

### 2.3 Cross-Platform, Wasm & Android Implications

- **Browser Autoplay Policy (Verified)**: All modern browsers (Chrome, Safari/iOS, Firefox) start `AudioContext` in `"suspended"` state until a direct user gesture (`pointerdown`/`keydown`) calls `audioContext.resume()`; SFX triggered before gesture unlock are silently dropped unless queued or ignored gracefully.
- **Mobile Background & Thermal Hygiene**: Always suspend `AudioContext` on `document.visibilitychange === "hidden"` and release Android `AudioTrack` focus on `Activity.onPause()` to prevent background battery drain and OS audio-focus conflicts.
- **Accessibility**: Pair every gameplay-critical audio cue (hit, timer warning, turn prompt) with visual/ARIA feedback ([`accesskit-aria-canvas.md`](accesskit-aria-canvas.md), [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md)), honor user mute/volume settings, and keep default master gain conservative (`<= -6 dBFS`) with a soft limiter to prevent multi-channel clipping.
  **Music Macro Language (MML)** is a compact, text-native notation (originating in 1970s–1980s BASIC/NEC PC-88/MSX/NES sound drivers like `PPMCK` and `FamiTracker` text exports) that encodes multi-channel chiptune melodies, tempos, octaves, duty cycles, volume envelopes, and sound effects as plain ASCII strings (e.g., `T120 O4 L8 CDEFGAB`). Pairing MML with **WebAudio (`AudioWorklet` + `AudioContext`)** and native Android audio sinks enables **kilobyte-scale procedural game music and SFX** with zero MP3/OGG/WAV CDN bloat, deterministic sample-clock scheduling, and native shareability as plain text inside content-addressed graph stores (`id-graph-v1`).
- **Status:** `Deep Research Complete`
- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked `accesskit-aria-canvas.md` and synced `pkgs/id/packages/id-audio-mml/` path and `package.roc` exports.
