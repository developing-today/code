# GB Studio & GBDK-2020: Game Boy / GBC Homebrew & ROM Constraint Engineering

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](../topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md), [`uxn-varvara-16bit-fantasy-computer.md`](uxn-varvara-16bit-fantasy-computer.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**GB Studio** (visual + scriptable game creator built on top of **GBDK-2020** and SDCC) compiles projects directly into authentic `.gb`/`.gbc` ROM files runnable on real Game Boy / Game Boy Color / ModRetro Chromatic hardware, emulators, and embedded web players ([GB Studio Docs](https://gbstudio.dev/docs/), [OpenAI ModRetro Chromatic Guide](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic)).

## 2. Architecture / Mechanics (Starter Summary)

- **Hardware-enforced constraints**: `160 × 144` resolution, 4 shades per palette, strict sprite-per-scanline (`10`) and tile VRAM limits, and MBC bank switching — producing instant-boot, ultra-readable portable games.
- **Web + Hardware duality**: Single `.gbsproj` source exports both flashable `.gbc` cartridge ROMs and browser-playable builds ([GB Studio Docs](https://gbstudio.dev/docs/)).
- **Pending deep research**: GBVM bytecode interpreter overhead vs. raw GBDK-2020 C/RGBDS assembly, hUGEDriver 4-channel Game Boy APU tracker format, and lessons for ROC Arcade's sprite/tile budget rules.

## 3. Related Entities & Relevance to `developing-today/code`

- Complements [`uxn-varvara-16bit-fantasy-computer.md`](uxn-varvara-16bit-fantasy-computer.md) as a real-hardware reference for constrained 2D arcade asset pipelines and single-source web + handheld export.

## 4. Primary Citations & Links

- [GB Studio Documentation](https://gbstudio.dev/docs/)
- [Building a Retro Handheld Game with ModRetro Chromatic — OpenAI](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic)
