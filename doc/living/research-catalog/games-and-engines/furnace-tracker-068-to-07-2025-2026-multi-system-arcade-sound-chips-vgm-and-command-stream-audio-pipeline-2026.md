# Furnace Tracker (`v0.6.8`–`v0.6.8.3` & `0.7`, 2025–2026): Multi-System Arcade/Console Sound Chips, VGM Export, and Command-Stream Audio Pipelines

- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane1-b045-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`, `Refs #28437`

## Executive Summary

[Furnace](https://tildearrow.org/furnace/) ([`tildearrow/furnace`](https://github.com/tildearrow/furnace), GPL-2.0) is the leading open-source, cross-platform multi-system chiptune tracker, offering hardware-accurate real-time emulation of dozens of 8-bit, 16-bit, and arcade sound chips alongside DefleMask module import and over 200 ready-to-use system presets. Its current stable line is **`v0.6.8.3`** (June 12, 2025), following `v0.6.8`–`v0.6.8.2` (March–May 2025), while **`v0.7`** is in active development ([Furnace Releases](https://github.com/tildearrow/furnace/releases); [Open Source Game Dev Tools 2026](https://www.gamegeniuslab.com/the-ultimate-guide-to-open-source-tools-for-indie-game-developers/)).

For the **ROC Arcade Catalog (`#28437`)**, Furnace is uniquely valuable because it spans authentic **arcade sound boards** (Capcom CPS-1 `YM2151 + MSM6295`, CPS-2 `QSound`, Sega System 1/18/24/32/X-Board, Neo Geo `YM2610`, Cave 68000, Konami Bubble System/SCC) and exports not only per-channel `.wav` stems and `.vgm` hardware logs (>80% of the VGM specification), but also **Furnace Command Stream** files designed specifically for custom game sound-driver development ([Furnace Homepage](https://tildearrow.org/furnace/); [Furnace Supported Systems](https://github.com/tildearrow/furnace/blob/master/doc/7-systems/README.md)).

## Architecture & Supported Hardware Scope

| Category                    | Representative Chips & Systems                                                                                                                                            | Engine & Export Capabilities                                                                                                     |
| :-------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------- |
| **Yamaha FM & OPL**         | `YM2151` (OPM), `YM2203` (OPN), `YM2608` (OPNA/PC-98), `YM2610`/`B` (Neo Geo), `YM2612` (Genesis/FM Towns), `YM3812` (OPL2), `YMF262` (OPL3 4-op), `ESS ESFM`             | Multiple selectable emulation cores (including `ymfm`); hard-reset & 4-op paired-channel accuracy                                |
| **Arcade PCM & Custom**     | Capcom `QSound` (CPS-2), `SegaPCM` (16-ch), `OKI MSM6258`/`MSM6295`, `YMZ280B`, Konami `K007232`/`K053260`, Namco `C140`/`C219`/`WSG`, `Ensoniq ES5506`                   | Hardware-accurate arcade presets (CPS-1, CPS-2, Sega X-Board/System 32, Cave 68000) + arbitrary hybrid chip mixing               |
| **Console & Home Computer** | NES `2A03` + `VRC6`/`VRC7`/`MMC5`/`FDS`/`Sunsoft 5B`/`N163`, SNES, Game Boy, PC Engine `HuC6280`, C64 `6581`/`8580 SID`, Atari `TIA`/`POKEY`, Amiga, Commander X16 `VERA` | Per-chip & per-channel `.wav`, **`.vgm`** (>80% spec), `.zsm` (X16), Atari `.bin`/`.sap`, `.txt`, and **Furnace Command Stream** |

Sources: [Furnace Homepage](https://tildearrow.org/furnace/), [Furnace Systems Documentation](https://github.com/tildearrow/furnace/blob/master/doc/7-systems/README.md).

## `v0.6.8` – `v0.6.8.3` Stability & Export Hardening

- **SDL Audio Hotplug Stability (`v0.6.8.2`)**: Fixed crashes and corrupted playback in the SDL audio backend when switching output devices or plugging/unplugging headphones ([Furnace Releases](https://github.com/tildearrow/furnace/releases)).
- **Hardware VGM Export Fidelity (`v0.6.8.2`)**: Fixed initialization ordering for OPL3 and YM2608 mode setup prior to channel configuration, added a ROM-vs-RAM memory-type toggle for YM2608 ADPCM hardware VGM players, and switched NES DPCM bank switching to full-bank writes for `MDPlayer` compatibility.
- **Emulation Core Fixes (`v0.6.8.2`–`v0.6.8.3`)**: Updated Commander X16 `VERA` noise emulation, fixed `ymfm` OPL3 right-panned channels and YM2608 CSM crashes, fixed OPNA/OPNB/OPZ FM hard resets, fixed SID2/OPL/T6W28 muting & DC offset, and resolved 2–3 critical crash bugs in `v0.6.8.3`.
- **Cross-Platform Footprint**: Ships lightweight native builds (~35–36 MB) for Linux (`x86_64`, `aarch64`, `armhf`), macOS (`arm64`/Intel), and Windows (`32`/`64`-bit), with an OpenGL 1.1 / GLES 2.0 / DX6 floor and automatic software-renderer fallback ([Furnace Homepage](https://tildearrow.org/furnace/); [Furnace Releases](https://github.com/tildearrow/furnace/releases)).

## Design Trade-Offs & Relevance to `developing-today/code`

- **Licensing Boundary (GPL-2.0)**: Furnace itself is **GPL-2.0**—completely safe as an offline authoring tool whose exported assets (`.wav`, `.vgm`, `.fur`/Command Stream) are composed by game authors, whereas embedding Furnace's GPL C++ chip cores directly into a permissively licensed ROC Arcade host would trigger GPL copyleft obligations. For an MIT/Apache-2.0 ROC Arcade runtime, pair Furnace authoring with a permissively licensed VGM/FM player (e.g., BSD-3-Clause `ymfm`) or pre-rendered looped stems driven by [Kira](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md).
- **Workflow Trade-Off**: Tracker-first UI excels for authentic chip-constrained composition and tiny binary soundtracks (kilobytes vs. megabytes of OGG/WAV), though DAW-native composers may prefer piano-roll tools like FamiStudio for NES-only tracks ([Furnace Review — UpSound](https://upsound.org/en/software/furnace/)).

## Related Research

- **Companion `r1` Starter**: [Furnace Command Stream & VGM Synth Driver vs. Kira for ROC Arcade Chiptune Audio (2026)](./furnace-command-stream-and-vgm-synth-driver-vs-kira-for-roc-arcade-chiptune-audio-2026.md)
- **Existing Lane 1 Cross-Links**:
  - [Kira Rust Expressive Game Audio: Clocks, Tweens, Mixer & Wasm Limits (2026)](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
  - [Picotron 0.2–0.3 Beta (2026): Fantasy Workstation, PFX6416 Synth & 256K Cartridges](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)
  - [MAME 0.285–0.289 & FBNeo/Fightcade (2026)](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
