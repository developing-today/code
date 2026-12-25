---
created: 2026-12-21
last-modified: 2026-12-21
revision: 1
---

# Tracker Music (`MOD`/`XM`/`IT`), SoundFonts (`SF2`) & Deterministic Procedural Foley

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`playdate-pulp-1bit-handheld-architecture.md`](../software-tools/playdate-pulp-1bit-handheld-architecture.md), [`mml-webaudio-chiptune.md`](../software-tools/mml-webaudio-chiptune.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Module tracker formats (`.mod`, `.xm`, `.it`, `.s3m`), compact SoundFont (`SF2`) wavetables, and parametric procedural foley (sfxr/jsfxr) deliver rich, loop-seamless arcade soundtracks in **10–100 KB** instead of multi-megabyte MP3/OGG streams — critical for instant-loading browser/Wasm and handheld cartridges.

## 2. Key Questions for Dedicated Research Run

- Comparing `libopenmpt` (Wasm) vs. pure-Rust `oximod`/`ym2149` / `AudioWorklet` mixers for zero-glitch browser playback.
- Integrating compact tracker/MML soundtracks with `id-audio-mml` and LaunchpadAudio without exceeding bundle-size budgets.
