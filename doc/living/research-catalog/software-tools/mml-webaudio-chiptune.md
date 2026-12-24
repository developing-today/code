---
created: 2026-12-20
last-modified: 2026-12-23
revision: 2
---

# MML & WebAudio Deterministic Chiptune Synthesis

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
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

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
- r2 (2026-12-23): Linked `accesskit-aria-canvas.md` and synced `pkgs/id/packages/id-audio-mml/` path and `package.roc` exports.
