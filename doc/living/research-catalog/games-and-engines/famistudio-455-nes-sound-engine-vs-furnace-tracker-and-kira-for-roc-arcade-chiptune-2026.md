# FamiStudio `4.5.5` NES Sound Engine vs. Furnace Tracker & Kira for ROC Arcade Chiptune

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-25
- **Next Refresh**: 2027-06-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [FamiStudio Official Site (`4.5.0` & `4.5.5`, Dec 12, 2026)](https://famistudio.org/)
  - [FamiStudio Official Change Log (`4.3`–`4.5.5`)](https://famistudio.org/doc/changelog/)
  - [BleuBleu/FamiStudio GitHub Releases (`4.4.3`–`4.5.5`)](https://github.com/BleuBleu/FamiStudio/releases)
  - [Furnace Tracker Official Homepage (`v0.6.8.3` / `0.7`)](https://tildearrow.org/furnace/)
  - [tildearrow/furnace GitHub Releases & Supported Systems](https://github.com/tildearrow/furnace/releases)
  - [tesselode/kira GitHub Repository (Pure-Rust Game Audio)](https://github.com/tesselode/kira)

## 1. Executive Summary

Building a cohesive audio pipeline for the 298-game **ROC Arcade Catalog (`#28437`)** requires separating **offline composition/authoring** from **permissively licensed, deterministic runtime playback**. Rather than treating **FamiStudio `4.5.5`**, **Furnace Tracker (`v0.6.8.3` / `0.7`)**, and **Kira (Rust)** as mutually exclusive competitors, ROC Arcade should position them as a **three-role layered stack**:

1. **FamiStudio `4.5.5`** (piano-roll DAW, Dec 12, 2026) as the lowest-friction authoring front-end for **8-bit NES/Famicom 2A03 + expansion-chip** soundtracks, offering desktop + mobile/Android (16 KB-aligned) composition, explicit ROM/driver byte-budget warnings, and text/NSF/VGM/WAV export ([FamiStudio Changelog](https://famistudio.org/doc/changelog/)).
2. **Furnace Tracker (`v0.6.8.3` / `0.7`)** (hex tracker, GPL-2.0) as the multi-system authoring workhorse for **authentic 16-bit & arcade sound boards** (Capcom CPS-1/CPS-2, Neo Geo `YM2610`, Sega `YM2151`/`YM2612`, Namco/Konami PCM), exporting `.vgm` logs, per-channel `.wav` stems, and compact **Furnace Command Stream** data ([Furnace Homepage](https://tildearrow.org/furnace/)).
3. **Kira** (pure-Rust, MIT/Apache-2.0) as the **native host-side adaptive mixer** for desktop/Android ROC hosts—providing sample-accurate musical `Clock`s, parameter `Tween`s, and hierarchical filtered sub-tracks—paired with a lightweight **WebAudio / procedural synth fallback** for WebAssembly (`wasm32`) and rollback-netplay titles where Kira's threading and non-rewindable state impose hard boundaries ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

## 2. Comparative Architecture & Feature Matrix

| Dimension                    | FamiStudio `4.5.5`                                                                                     | Furnace Tracker (`v0.6.8.3` / `0.7`)                                                                               | Kira (`tesselode/kira`)                                                                               |
| :--------------------------- | :----------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| **Primary Role**             | Offline NES/Famicom piano-roll DAW + 6502 sound engine                                                 | Offline multi-system hex tracker (200+ presets)                                                                    | Embedded pure-Rust runtime audio engine & mixer                                                       |
| **Sound Chip / Synth Scope** | NES `2A03` + FDS, N163, MMC5, VRC6, VRC7, Sunsoft 5B; 256 instruments; up to 256 KB bank-switched DPCM | Yamaha FM/OPL (`YM2151`, `YM2610`, `YM2612`, `OPL2`/`OPL3`), CPS-1/2 (`QSound`), SegaPCM, SNES, GB, SID, NES, etc. | Sample-based PCM (`StaticSoundData`, streaming) + custom `Sound` trait + real-time DSP filters/reverb |
| **Authoring UX**             | Modern piano-roll DAW; musical scales menu; mobile/tablet touch editing                                | Classic hexadecimal pattern tracker; deep register-level macro control                                             | Code-driven Rust API (`AudioManager`, `Clock`, `Tween`, sub-tracks); no GUI DAW                       |
| **Export / Runtime Format**  | CA65/NESASM/ASM6 6502 drivers, `.nsf`, `.vgm`, text export, `.wav`/`.mp3`/`.ogg`, oscilloscope video   | `.vgm` (>80% spec), **Furnace Command Stream**, per-channel `.wav`, `.zsm`, `.sap`, `.txt`                         | In-process Rust playback via `cpal` / Oboe / WebAudio static buffers                                  |
| **Runtime License Impact**   | Offline authoring safe; check engine/export terms before embedding C#/.NET code                        | **GPL-2.0** tool: offline export safe, **do not embed GPL C++ cores** in MIT/Apache hosts                          | **MIT / Apache-2.0**: safe to embed directly in ROC Rust hosts and `id`                               |
| **Wasm / Web Viability**     | Exports `.vgm` / `.ogg` / `.wav` for web players                                                       | Exports `.vgm` / command streams for permissive Wasm players (e.g., BSD `ymfm`)                                    | Static in-memory buffers only; **no file loading or streaming sounds in Wasm**                        |
| **Android Readiness**        | Native Android app aligned to **16 KB ELF pages** (since `4.4.2`–`4.4.4`)                              | Desktop-focused (~35–36 MB Linux/macOS/Windows builds)                                                             | Supports Android via Rust audio backends; requires shared `libc++` (`stdcxx`) & 16 KB alignment check |

## 3. History, Mechanics & State Models

### 3.1 FamiStudio (`4.4.2` → `4.5.5`, 2025–2026)

- **Evolution**: Built in C#/.NET across Windows, macOS, Linux (FlatHub), iOS, and Android. Releases `4.4.2`–`4.4.4` (Aug–Nov 2025) delivered Android 16 KB ELF alignment and delayed-cut/release sound-engine fixes; `4.5.0` (Apr 5, 2026) added DPCM attack disable (ignoring initial DMC value), DPCM sample colors in oscilloscope export, initial DMC value import for NSF/text, and a piano-roll scales menu; `4.5.1`–`4.5.5` (through Dec 12, 2026—with `4.5.5` 100% community-contributed) tightened VRC7 sustain, PAL VGM timing, periodic noise, fine-pitch release resets, and mobile touch scrolling ([FamiStudio Changelog](https://famistudio.org/doc/changelog/)).
- **State Model**: Pattern-and-envelope state machine compiled into compact 6502 driver tables or register-write streams (`.vgm`/`.nsf`). Explicit byte-budget warnings catch sample bloat before assets hit cartridge or web-bundle limits.

### 3.2 Furnace Tracker (`v0.6.8` → `v0.6.8.3` & `0.7`)

- **Evolution**: Stable `v0.6.8.3` (June 12, 2025) hardened SDL audio hotplug stability (`v0.6.8.2`), OPL3/YM2608 VGM initialization ordering, full-bank NES DPCM writes for `MDPlayer`, and `ymfm` emulation accuracy while `v0.7` advances in active development ([Furnace Releases](https://github.com/tildearrow/furnace/releases)).
- **State Model**: Tick-stepped register-stream engine. Its **Furnace Command Stream** format strips tracker UI metadata into compact register commands ideal for tiny custom synth drivers (kilobytes instead of megabytes of PCM stems).

### 3.3 Kira (`tesselode/kira`, 2025–2026)

- **State Model**: Lock-free command-queue split between the game thread (`AudioManager`) and real-time audio thread. `StaticSoundData` uses shared ownership so `.clone()` spawns overlapping arcade SFX with zero heap allocation; `Clock` (`ClockSpeed::TicksPerMinute`) schedules sample-accurate transitions; `Tween` interpolates volume, playback rate, and filter cutoffs smoothly on the audio thread ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

## 4. Design Trade-Offs, Failure Modes & Pipeline Guardrails

| Failure Mode                               | Affected Tool(s)     | Root Cause & ROC Arcade Mitigation                                                                                                                                                                                                                                         |
| :----------------------------------------- | :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **GPL-2.0 Copyleft Contamination**         | Furnace Tracker      | Embedding Furnace's GPL C++ chip cores into a permissive ROC host triggers GPL obligations. **Mitigation**: Use Furnace strictly offline; play exported `.vgm` via permissive cores (e.g., BSD-3-Clause `ymfm`) or pre-rendered looped stems via Kira.                     |
| **Wasm Streaming Silence / Memory Bloat**  | Kira                 | Kira's streaming backend relies on OS threads unsupported in `wasm32` (plus browser autoplay gates, `#124`). **Mitigation**: Decode short looping chiptune stems from embedded bytes (`StaticSoundData::from_cursor`) or route web BGM through a thin WebAudio/VGM bridge. |
| **Rollback Netplay Audio Desync (`GGRS`)** | Kira                 | Kira runs on wall-clock audio threads and cannot snapshot/rewind audio state natively. **Mitigation**: Deduplicate SFX triggers by simulation frame ID and keep music clocks decoupled from rollback frames.                                                               |
| **Linear Fade Abruptness**                 | Kira                 | Linear amplitude tweens sound abrupt compared to logarithmic decibel curves (`#114`). **Mitigation**: Author crossfades in decibels or use perceptual easing curves.                                                                                                       |
| **Chip-Scope Mismatch**                    | FamiStudio           | FamiStudio targets NES `2A03` + NES expansion chips only—cannot author Genesis/CPS/Neo Geo FM boards. **Mitigation**: Route 8-bit NES-style games to FamiStudio and 16-bit/arcade FM games to Furnace.                                                                     |
| **Android `libc++` & 16 KB Drift**         | Kira (Android hosts) | Android audio backends can require shared `libc++` (`stdcxx` feature `#51`) and explicit 16 KB ELF alignment. **Mitigation**: Enforce the `16 KB` ELF CI gate on every ROC Android host build.                                                                             |

## 5. Recommended Hybrid Pipeline for ROC Arcade (`#28437`)

1. **Asset Tiering**:
   - _8-bit NES/Famicom games_: Compose in **FamiStudio `4.5.5`**, commit human-readable FamiStudio text/project sources + exported `.vgm` and looped `.ogg`/`.wav` stems.
   - _16-bit / Arcade FM & PCM games_: Compose in **Furnace `v0.6.8.3+`**, commit `.fur` sources + exported `.vgm` / Command Stream and per-channel stems.
2. **Host Playback Contract**:
   - Expose a narrow declarative Roc host effect (`PlaySfx`, `SetMusicLayer`, `QueueOnBeat`, `TweenLowPass`) implemented on desktop/Android with **Kira** (MIT/Apache-2.0) and on `wasm32` with `StaticSoundData::from_cursor` + WebAudio streaming/VGM playback for long BGM tracks.
   - Keep pure Roc game logic 100% decoupled from audio thread state so deterministic simulation tests and rollback snapshots remain unaffected.

## 6. Evidence Classification

### Verified Facts

- FamiStudio `4.5.5` (Dec 12, 2026) is a 100% community-contributed release following `4.5.0` (Apr 5, 2026) and `4.4.2`–`4.4.4` (Aug–Nov 2025); it supports 256 instruments, up to 256 KB bank-switched DPCM, CA65/NESASM/ASM6 drivers, text/NSF/VGM export, and 16 KB-aligned Android native libraries ([FamiStudio Changelog](https://famistudio.org/doc/changelog/), [FamiStudio Releases](https://github.com/BleuBleu/FamiStudio/releases)).
- Furnace Tracker (`v0.6.8.3`, June 12, 2025; `v0.7` in development) is GPL-2.0, emulates 200+ arcade/console systems (including CPS-1/2, Neo Geo, Sega FM, NES), and exports `.vgm` (>80% spec), per-channel `.wav`, and Furnace Command Stream files ([Furnace Homepage](https://tildearrow.org/furnace/), [Furnace Releases](https://github.com/tildearrow/furnace/releases)).
- Kira (`tesselode/kira`) is dual-licensed MIT/Apache-2.0, provides zero-copy `StaticSoundData::clone()`, `Clock`s, `Tween`s, and filtered sub-tracks, and explicitly documents that Wasm cannot load static sounds from files and does not support streaming sounds, with no official C API yet ([GitHub — tesselode/kira](https://github.com/tesselode/kira)).

### Vendor / Community Claims

- Community reviews note that FamiStudio's piano-roll UX lowers onboarding friction compared to hex trackers for DAW-native composers while trading away Furnace's multi-console chip breadth.

### Speculation & Open Prototype Questions

- CPU and latency profiles of 64 simultaneous voices + 4 filtered sub-tracks in Kira on `wasm32` and Android ARM64 have not yet been benchmarked inside a ROC Arcade host prototype.
- Whether ROC Arcade should ship a permissive Rust/Wasm VGM player (e.g., `ymfm`-backed) vs. pre-rendered looping OGG stems for all 298 titles depends on target bundle-size budgets per game.

## 7. Relevance to `developing-today/code`

- **Roc & ROC Arcade (`#28437`)**: Establishes a clear, contributor-friendly authoring standard (FamiStudio `4.5.5` for 8-bit NES tracks, Furnace `v0.6.8.3+` for arcade FM/PCM) backed by a permissive Kira + WebAudio host playback contract with clean deterministic boundaries.
- **`id` (`id-web` & `id-android`)**: Any embedded arcade preview or notification/UI audio in `id` can reuse Kira's MIT/Apache-2.0 Rust crate natively while avoiding Kira streaming on `id-web` Wasm.
- **Launchpad**: Android arcade host shells inherit Kira's `stdcxx` and 16 KB ELF alignment requirements; FamiStudio's mobile app also enables on-device soundtrack sketching on Android tablets.
- **Fleet & Super**: CI asset pipelines on Fleet can run headless FamiStudio CLI / Furnace CLI exports to verify `.vgm`/stem reproducibility and enforce per-game audio byte budgets automatically.

## 8. Related Research

- Primary deep dive: [FamiStudio (`4.4.x`–`4.5.5`, 2025–2026)](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md)
- Companion audio research: [Furnace Tracker (`0.6.8`–`0.7`)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md) and [Kira Rust Expressive Game Audio](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
- Companion deterministic audio starter: [Kira Beat Clocks vs. `sokol_audio` for ROC Arcade](./kira-beat-clocks-vs-sokol-audio-for-roc-arcade-deterministic-audio-starter.md)
