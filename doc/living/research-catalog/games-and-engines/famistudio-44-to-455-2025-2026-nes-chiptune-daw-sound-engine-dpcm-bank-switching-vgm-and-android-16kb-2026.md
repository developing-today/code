# FamiStudio (`4.4.x`–`4.5.5`, 2025–2026): Cross-Platform NES Chiptune DAW, Sound Engine, DPCM Bank Switching, VGM Import & Android 16 KB Alignment

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`, `lane1-b046`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [FamiStudio Official Site (`4.5.0` & `4.5.5`, Dec 12, 2026)](https://famistudio.org/)
  - [FamiStudio Official Change Log (`4.3`–`4.5.x`)](https://famistudio.org/doc/changelog/)
  - [BleuBleu/FamiStudio GitHub Releases (`4.4.3`–`4.5.5`)](https://github.com/BleuBleu/FamiStudio/releases)

## Executive Summary

**FamiStudio** is a piano-roll-first chiptune DAW and **NES/Famicom sound engine** written in C#/.NET for Windows, macOS, Linux (FlatHub), iOS, and Android. Rather than requiring tracker-style hexadecimal pattern entry, it bridges modern DAW ergonomics with hardware-accurate 2A03 + expansion-chip playback (FDS, N163, MMC5, VRC6, VRC7, Sunsoft 5B) and direct compilation to **CA65, NESASM, and ASM6** 6502 sound drivers. Following **`4.4.2`–`4.4.4`** (Aug–Nov 2025), **`4.5.0` (Apr 5, 2026)** through **`4.5.5` (Dec 12, 2026)**—sustained primarily by community maintainer Steo—expanded DPCM sample workflows, hardened VGM/NSF/MIDI import-export, and aligned Android native libraries to **16 KB ELF pages**.

## 2025–2026 Release Highlights (`4.4.x` -> `4.5.5`)

| Version             | Date               | Key Capabilities & Fixes                                                                                                                                                                                                                                                                                    |
| :------------------ | :----------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`4.4.2`–`4.4.4`** | Aug–Nov 2025       | **Android 16 KB page-size native library alignment**; Sound Engine delayed-cut & release export fixes; FDS modulation & N163 <-> FDS conversion fixes; iOS Play/Rewind deadlock fix; NSF import & stereo/delay export on Android                                                                            |
| **`4.5.0`**         | Apr 5, 2026        | Option to disable DPCM attack (ignore initial DMC value); DPCM sample colors in oscilloscope video export; initial DMC value import for NSF & text export; piano-roll musical scales context menu; per-mode saved export settings                                                                           |
| **`4.5.1`–`4.5.5`** | Mid – Dec 12, 2026 | VRC7 sustain bit in NSF; dim unsupported channels & make selected patterns unique; PAL VGM timing & periodic noise fixes; NSF/VGM fine-pitch (`-1` and release reset) fixes; mobile piano-roll scroll & tap fixes; macOS `.NET` path detection; Polish translation (`4.5.5` was 100% community-contributed) |

## Sound Engine & Audio Pipeline Trade-Offs

1. **Hardware-Constrained Compactness**: FamiStudio's built-in **NES Sound Engine** supports up to **256 instruments** (regular + expansion) and **up to 256 KB of DPCM samples via bank switching**, with explicit size warnings when a song exceeds target ROM/NSF/driver budgets.
2. **Piano-Roll UX vs. Multi-Chip Breadth**: Compared to **Furnace Tracker** (which targets dozens of arcade/console chips via hex tracker notation and exports `.vgm` / command streams), FamiStudio trades multi-console breadth for dramatically lower onboarding friction for NES-style 2A03 + expansion composition, full mobile/tablet editing, and oscilloscope video export.
3. **Android Packaging Hygiene**: Proactively aligning Android `.so` libraries to **16 KB pages** in late 2025 kept FamiStudio compliant with Google Play's 2025–2027 16 KB enforcement deadline without sacrificing mobile feature parity.

## Relevance to `developing-today/code` & ROC Arcade (`#28437`)

For ROC Arcade games targeting an 8-bit aesthetic, FamiStudio `4.5.5`'s **text export + VGM export + explicit ROM/driver budget warnings** provide an approachable authoring workflow for contributors who prefer piano rolls over hex trackers—pairing cleanly with Furnace Tracker (for Sega/Yamaha FM arcade chips) and Kira (for modern procedural/mixed audio).

## Related Research

- Starter synthesis: [FamiStudio `4.5.5` NES Sound Engine vs. Furnace Tracker & Kira for ROC Arcade Chiptune](./famistudio-455-nes-sound-engine-vs-furnace-tracker-and-kira-for-roc-arcade-chiptune-2026.md)
- Companion audio pipelines: [Furnace Tracker (`0.6.8`–`0.7`) Multi-System Arcade Sound Chips](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md) and [Kira Rust Expressive Game Audio](./kira-rust-expressive-game-audio-clocks-tweens-mixer-and-wasm-limits-2026.md)
