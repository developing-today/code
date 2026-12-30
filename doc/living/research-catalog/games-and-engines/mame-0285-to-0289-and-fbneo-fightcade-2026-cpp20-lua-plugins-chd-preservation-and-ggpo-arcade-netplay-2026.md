---
slug: mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026
title: "MAME (0.285–0.289, 2026) & FinalBurn Neo (FBNeo) / Fightcade: C++20 Migration, Lua Plugin Architecture, CHD Storage & GGPO Rollback Arcade Netplay"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade.md
  - ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md
---

# `MAME` (`0.285`–`0.289`, 2026) & `FinalBurn Neo` (`FBNeo`) / `Fightcade`: C++20 Migration, Lua Plugin Architecture, `CHD` Storage & `GGPO` Rollback Arcade Netplay

## Summary

Classic arcade preservation splits cleanly across two complementary philosophies: **`MAME`** (`0.285` Jan 30, 2026 -> `0.288` May 29, 2026 C++20 migration -> `0.289` Jul 30, 2026 with native Windows ARM64 builds) prioritizes **hardware-accurate preservation**, structured ROM/disk archiving (`chdman` `CHD` Compressed Hunks of Data), and a rich **Lua plugin API**; **`FinalBurn Neo` (`FBNeo`)** focuses on **high-performance, low-latency playability** across CPS-1/2/3, Neo Geo, and Sega System 16, powering **`Fightcade`**'s customized `GGPO` rollback netplay across `8,000+` retro arcade and console titles.

## Architecture & Key Capabilities

- **`MAME` (`0.285`–`0.289`, 2026)**:
  - **C++20 & Modern Platforms**: `MAME 0.288` (May 29, 2026) migrated the codebase to **C++20** (raising Windows baseline to Windows 10+), and `0.289` (Jul 30, 2026) ships official signed ARM64 Windows builds (`mame0289b_arm64.exe`).
  - **Lua Plugin & Introspection Surface**: Exposes Lua Core, Device, Memory, Input, Render, and Debugger classes (`docs.mamedev.org/plugins/`), shipping built-in plugins for `Hiscore`, `Input Macro`, `Layout`, `Off-Screen Reload Helper`, `Timecode Recorder`, and `Game Play Timer`—enabling hitbox overlays, automated emulation tests, and external IPC without recompiling C++ cores.
  - **Preservation Tooling**: `chdman` (`CHD` Compressed Hunks of Data) plus `Imgtool`, `Castool`, and `Floptool` standardize immutable media packaging alongside strict ROM-set hashing.
- **`FinalBurn Neo` (`FBNeo`) & `Fightcade`**:
  - **Playability-First Core**: Forked from `FinalBurn Alpha`, `FBNeo` (`github.com/finalburnneo/FBNeo`) optimizes deterministic save-states, rewinding, and shader pipelines across SDL2 and `libretro` ports.
  - **`Fightcade` Netplay Stack**: Pairs `FightcadeFBNeo`, `FightcadeSnes9x`, and `Flycast-Dojo` with a customized `GGPO` rollback engine inside a VueJS/Electron lobby client (`fightcade.com/about`), delivering arcade-tight P2P fighting-game responsiveness globally.

## Design Trade-Offs & Failure Modes

- **Accuracy vs. Rollback Determinism**: `MAME`'s preservation-first drivers often lack fast, tiny deterministic save-states across every board, which is why competitive online play gravitates to `FBNeo` + `GGPO` where save-state hygiene is strictly enforced.
- **ROM-Set Version Coupling**: `MAME` ROM sets evolve as better hardware dumps arrive (e.g., `0.285`–`0.288` bootleg/EEPROM fixes), creating recurring friction for casual players unless metadata manifests pin exact hashes.

## Cross-Platform, Wasm & Android Implications

- Heavy C++20 `MAME` builds remain desktop-first, while `FBNeo`'s `libretro` port reaches Android/ARM handhelds cleanly—reinforcing why **`ROC Arcade`** (#28437) should pair deterministic, hash-pinned cartridges with a lightweight plugin/overlay API rather than monolithic emulator cores.

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` Catalog & Overlays (#28437)**: Apply **[`MAME`'s Lua plugin hooks (`Hiscore`, `Input Macro`, `Game Play Timer`) and `CHD`-style hash-pinned packaging to `ROC Arcade`](mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `MAME 0.285` (Jan 30, 2026), `MAME 0.288` (May 29, 2026, C++20 migration, Windows 10+ requirement), `MAME 0.289` (Jul 30, 2026, `mame0289b_arm64.exe`), MAME Lua plugin classes and bundled plugins (`Hiscore`, `Input Macro`, `Layout`, `Timecode Recorder`, `Game Play Timer`), `chdman`, `FBNeo` CPS-1/2/3/Neo Geo/System 16 + `libretro` port, and `Fightcade` (`FightcadeFBNeo`, `FightcadeSnes9x`, `Flycast-Dojo`, `GGPO`, `8,000+` games, VueJS/Electron) are verified directly from `mamedev.org`, `docs.mamedev.org`, `github.com/mamedev/mame/releases`, `github.com/finalburnneo/FBNeo`, and `fightcade.com/about`.

## Primary Citations

- [MAMEdev — `MAME 0.288` Release Notes (May 29, 2026, C++20 Migration)](https://www.mamedev.org/?p=564)
- [MAMEdev — `MAME 0.285` Release Notes (Jan 30, 2026)](https://www.mamedev.org/?p=559)
- [GitHub — `mamedev/mame` Releases (`MAME 0.289`, Jul 30, 2026)](https://github.com/mamedev/mame/releases)
- [MAME Docs (`0.289`) — Lua Plugins & `chdman` Reference](https://docs.mamedev.org/plugins/index.html)
- [GitHub — `finalburnneo/FBNeo` Official Repository](https://github.com/finalburnneo/FBNeo)
- [Fightcade — Official About (`FightcadeFBNeo`, `GGPO`, `8,000+` Games)](https://www.fightcade.com/about)
