---
created: 2026-12-20
last-modified: 2026-12-26
revision: 3
---

# MML & WebAudio Deterministic Chiptune Synthesis

- **Status:** `Deep Research Complete`
- **Category:** `software-tool`
- **Tracking Issue(s):** `#20785`, `#27687`, `#28322`, `#28437`, `#28443`, `#28659`, `#28667`
- **Related Entries:** [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md), [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md), [`bbs-doorsys-fossil.md`](../protocols-standards/bbs-doorsys-fossil.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Updated:** `2026-12-26`

## 1. Overview

**Music Macro Language (MML)** is a compact, text-native notation (originating in 1970s–1980s BASIC/NEC PC-88/MSX/NES sound drivers like `PPMCK` and `FamiTracker` text exports) that encodes multi-channel chiptune melodies, tempos, octaves, duty cycles, volume envelopes, and sound effects as plain ASCII strings (e.g., `T120 O4 L8 CDEFGAB`). Pairing MML with **WebAudio (`AudioWorklet` + `AudioContext`)** and native Android audio sinks enables **kilobyte-scale procedural game music and SFX** with zero MP3/OGG/WAV CDN bloat, deterministic sample-clock scheduling, and native shareability as plain text inside content-addressed graph stores (`id-graph-v1`).

## 2. Architecture / Mechanics / Specification

### 2.1 MML Compilation to Deterministic Event Streams

1. **Text -> Tick Schedule:** A pure parser (`id-audio-mml` in Roc) compiles an MML string into a flat, deterministic list of `(sample_or_tick_offset, channel, freq_hz_or_midi_note, duration, waveform, adsr_envelope)` events.
2. **Classic 4-Channel Chiptune Voice Model:** Mirrors NES/Game Boy/TIC-80/WASM-4/PICO-8 hardware — **2 Pulse/Square channels** (with variable 12.5% / 25% / 50% duty cycle), **1 Triangle/Sawtooth bass channel**, and **1 LFSR Noise channel** for percussion and retro SFX — plus optional simple 2-op FM synthesis for Sega/AdLib-era timbre.
3. **Sample-Accurate Lookahead Scheduling:** Rather than driving notes from `setTimeout`/`requestAnimationFrame` (which jitters by 16–50 ms), schedule notes ahead against `AudioContext.currentTime` (typically 50–100 ms lookahead window) or render directly inside an `AudioWorkletProcessor`.
4. **Tempo-Map & Cap Safety:** Parsing and tempo-map composition must enforce strict event/tempo caps (see `id-audio-mml` tempo-map cap verification) so malformed or adversarial MML strings cannot trigger unbounded synthesis allocations.

### 2.2 WebAudio `AudioWorklet` & `SharedArrayBuffer` Patterns (Verified)

- **`AudioWorkletGlobalScope`:** Runs user-supplied JS or **WebAssembly DSP** on a dedicated real-time audio rendering thread processing fixed **128-frame render quanta** (~2.67 ms at 48 kHz), replacing the deprecated main-thread `ScriptProcessorNode` ([Chrome AudioWorklet Design Pattern](https://developer.chrome.com/blog/audio-worklet-design-pattern), [Web Audio API Cheat Sheet, Nov 2026](https://joellof.com/blog/web-audio-api-cheat-sheet/)).
- **Wasm + `SharedArrayBuffer` Ring Buffer:** For heavy custom synths or emulator audio cores, a Dedicated Worker writes PCM samples into a lock-free `SharedArrayBuffer` ring buffer coordinated via `Int32Array` + `Atomics`, while the `AudioWorkletProcessor` drains 128 frames per quantum with zero GC pauses.
- **No-COOP/COEP Fallback:** Because `SharedArrayBuffer` requires Cross-Origin Isolation (`COOP: same-origin`, `COEP: require-corp`), lightweight MML chiptune playback should **compile the MML score to compact event buffers sent once via `postMessage`** (or run standard `OscillatorNode` + `GainNode` lookahead scheduling), avoiding any mandatory `SharedArrayBuffer` requirement.

### 2.3 Cross-Platform, Wasm & Android Implications

- **Browser Autoplay Policy (Verified):** All modern browsers (Chrome, Safari/iOS, Firefox) start `AudioContext` in `"suspended"` state until a direct user gesture (`pointerdown`/`keydown`) calls `audioContext.resume()`; SFX triggered before gesture unlock are silently dropped unless queued or ignored gracefully.
- **Mobile Background & Thermal Hygiene:** Always suspend `AudioContext` on `document.visibilitychange === "hidden"` and release Android `AudioTrack` focus on `Activity.onPause()` to prevent background battery drain and OS audio-focus conflicts.
- **Accessibility:** Pair every gameplay-critical audio cue (hit, timer warning, turn prompt) with visual/ARIA feedback ([`accesskit-aria-canvas.md`](accesskit-aria-canvas.md), [`ux-mobile-accessibility.md`](../crosscutting/ux-mobile-accessibility.md)), honor user mute/volume settings, and keep default master gain conservative (`<= -6 dBFS`) with a soft limiter to prevent multi-channel clipping.

## 3. State of the Art, Trade-Offs & Prior Art

- **Comparable Formats:** **MIDI / SoundFont** (richer instruments, but requires multi-MB `.sf2` banks), **VGM / NSF / GBS** (hardware register dumps requiring CPU/APU emulation), **Tracker modules (`.mod`/`.xm`/`.it`)** (sample-based, tens to hundreds of KB), and **MP3/Opus** (zero CPU synth cost, but megabytes per track and non-editable as text).
- **Strengths:** Tiny bundle sizes (zero R2 blob churn for SFX), deterministic playback across web and native hosts, and direct storage as plain-text graph objects.
- **Key Trade-Offs & Verified Failure Modes:**
  1. **Audio Glitches from Main-Thread Jitter or Dynamic Wasm Compilation (Verified):** Compiling Wasm inside `AudioWorkletGlobalScope` mid-stream or scheduling notes via `setTimeout` causes audible clicks/dropouts; pre-compile modules during init and schedule on `AudioContext.currentTime`.
  2. **Oscillator Clicks on Abrupt Stop (Verified):** Stopping an oscillator at non-zero amplitude produces an audible DC pop; always apply a short 2–5 ms linear/exponential release ramp (`linearRampToValueAtTime`).
  3. **Multi-Channel Clipping & Antialiasing Variance:** Summing 4 full-amplitude square waves exceeds `±1.0` float range (route through a master `GainNode` at `0.25` per channel + `DynamicsCompressorNode`), and WebAudio oscillator antialiasing varies subtly across Chromium/WebKit/Gecko unless rendered inside a custom `AudioWorklet` DSP.

## 4. Related Entities for Recursive Discovery

- [`accesskit-aria-canvas.md`](accesskit-aria-canvas.md) — Pairing visual/ARIA cues with chiptune SFX for deaf/hard-of-hearing players.
- `nsf-gbs-vgm-chiptune-formats` (queued) — Hardware register-dump audio formats for retro console preservation.
- `web-audio-dsp-wasm-worklets` (queued) — Rust-to-Wasm `AudioWorklet` DSP crates (`fundsp`, `dasp`) and lock-free ring buffers.

## Supplemental: Relevance to `developing-today/code`

- **Pure Roc Shared Kit (`#28322`, `pkgs/id/packages/id-audio-mml/`):** Landed zero-dependency pure Roc package exporting `Track`, `Tempo`, `Source`, `Midi`, `TempoMap`, and `Arrangement`, enabling ROC Arcade apps to emit identical deterministic note schedules to **WebAudio** (`id-explorer`), **Android `LaunchpadAudio`** (`pkgs/id/android/launchpad/src/main/java/today/developing/id/launchpad/LaunchpadAudio.java`), and **Super World's bar jukebox** (`#27687`, `#28443`).
- **Concrete Next Actions:**
  1. Standardize a 4-channel + soft-limiter MML playback contract shared between `id-explorer` WebAudio (`AudioWorklet` / `AudioContext.currentTime` lookahead, no `SharedArrayBuffer` dependency) and Android `LaunchpadAudio.java` (matching 2–5 ms anti-pop release ramps and lifecycle pause/resume).
  2. Store user-authored jukebox tracks as plain-text MML nodes inside `id-graph-v1` so players can remix and share Super World arcade music in `< 2 KB` per song.

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1.
- r2 (2026-12-23): Upgraded to `Deep Research Complete` with `AudioWorklet` 128-frame quantum mechanics, `SharedArrayBuffer` vs `postMessage` trade-offs, 4-channel fantasy-console alignment, `id-audio-mml` tempo-map cap guardrails, `package.roc` exports, and `LaunchpadAudio.java` parity plan.
- r3 (2026-12-26): Removed duplicate YAML `last-modified` key, consolidated 3x duplicated metadata and reversed tail sections, and dropped three broken relative links (`tic80-fantasy-computer-ram-wasm-cartridges.md`, `STATUS-lane1-b010.md`, `wgpu-webgpu-graphics.md`).
