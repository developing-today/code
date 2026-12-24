# Flycast (`v2.5`–`v2.7`, 2025–2026): Dreamcast, NAOMI / NAOMI 2 / Atomiswave / System SP, Multiscreen, GGPO & DCNet

- **Slug**: `flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`naomi-multiscreen-and-battle-cable-cabinet-linking-lessons-for-roc-arcade-starter.md`](./naomi-multiscreen-and-battle-cable-cabinet-linking-lessons-for-roc-arcade-starter.md), [`mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md`](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md), [`retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md`](./retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

Flycast (`flyinghead/flycast`) is the premier open-source multi-platform emulator for Sega's SH-4 / PowerVR2 family—covering **Dreamcast**, **NAOMI**, **NAOMI 2**, **Atomiswave**, and **System SP** arcade boards—available both as a standalone app (Linux AppImage, Windows, macOS, Android APK, UWP/Xbox, Nintendo Switch) and a libretro core ([GitHub — flyinghead/flycast](https://github.com/flyinghead/flycast), [Releases](https://github.com/flyinghead/flycast/releases)). Across **`v2.5` (May 7, 2025)**, **`v2.6` (January 10, 2026)**, and **`v2.7` (August 19, 2026)**, Flycast transformed 3D arcade preservation by pairing **GGPO rollback netplay**, **DCNet** (a free VPN linking 30+ online Dreamcast servers), **Battle Cable match-code cabinet linking** (`F355`, `Virtual-On Oratorio Tangram`), **NAOMI multiscreen** (`Airline Pilot`, `Sega Strike Fighter`, `Derby Owners Club`), **per-pixel OIT rendering on mobile OpenGL ES**, **RetroAchievements**, and hardware-adapter support (`DreamConn+`, `DreamPicoPort`, `DreamPotato`)—while community fork **HollyCast** extends Flycast with browser invites and experimental Sega Hikaru support ([Releases](https://github.com/flyinghead/flycast/releases), [HollyCast](https://hollycast.org/)).

## Architecture & Arcade Systems Engineering

1. **PowerVR2 Deferred Tile-Based Rendering & Per-Pixel OIT**:
   - Sega's PowerVR2 hardware uses order-independent translucency sorting that breaks naive alpha-blending pipelines. Flycast implements per-pixel OIT across Vulkan, DX11, and—starting in **`v2.6` (Jan 2026)**—**OpenGL ES on mobile** (alongside major Mali GPU fixes in `v2.5`/`v2.6`), plus late-2026 macOS **Metal renderer** development ([Releases](https://github.com/flyinghead/flycast/releases), [Metal CI Commit](https://github.com/flyinghead/flycast/actions/runs/42436230752)).
2. **Cabinet-Authentic Input, Output & Multi-Board Linking**:
   - **Per-game cabinet layouts**: Unlike generic emulators, Flycast defines button positions per arcade title (`flycast_Arcade.yml`), supports TATE vertical screen rotation (`Ikaruga`, `Under Defeat`), Free Play / Service / Test switches, racing wheels/force feedback (`F355`, `Initial D`), light guns (DemulShooter), HID barcode/RFID card readers (`Mushi King`, `Dinosaur King`, `Virtua Fighter 4`), and **MameHooker digital lamp/FFB broadcast** ([RetroBat NAOMI Wiki](https://wiki.retrobat.org/systems-and-emulators/supported-game-systems/arcade/sega/sega-naomi), [Releases](https://github.com/flyinghead/flycast/releases)).
   - **Networking & Cabinet Linking**: Supports **GGPO rollback** for fighting games (`v1.3+`), **NAOMI linked-cabinet networking** & **Battle Cable match-code server** (`v2.6`), **DCNet** VPN (`v2.5`), and **NAOMI multiscreen** (`v2.7`) ([Releases](https://github.com/flyinghead/flycast/releases)).
3. **Frame Pacing, Zero-Load GD-ROM & Preservation Ergonomics**:
   - `v2.5` reduced GD-ROM arcade load times to near-zero and accelerated HLE BIOS access; `v2.7` added automatic frame-rate detection and pacing plus Android Google Auto Backup for VMU/NVRAM saves ([Releases](https://github.com/flyinghead/flycast/releases)).

## Design Trade-Offs & Failure Modes

| Dimension              | Standalone Flycast (`v2.7`)                                                                  | `libretro: flycast` Core                                       | Trade-Off                                                                       |
| :--------------------- | :------------------------------------------------------------------------------------------- | :------------------------------------------------------------- | :------------------------------------------------------------------------------ |
| Netplay & cabinet link | Built-in GGPO, DCNet, Battle Cable, NAOMI linked cabinets                                    | RetroArch netplay/shaders, no standalone DCNet/Battle Cable UI | Standalone Flycast is strictly superior for networked arcade & multi-board play |
| Mobile / iOS           | Android APK (targeting Android 16 in late-2026 CI); **iOS dropped in `v2.6`**                | Depends on RetroArch mobile builds                             | iOS JIT/App Store friction led upstream to drop iOS in `v2.6`                   |
| Texture upscaling      | Removed in `v2.6` (focus on integer scaling & clean filtering)                               | Handled via RetroArch slang shaders                            | Reduces maintenance surface & VRAM bloat at the cost of built-in xBRZ/upscaling |
| BIOS & ROM coupling    | Requires MAME-matched `naomi.zip` / game-specific BIOS zips (`hod2bios.zip`, `f355bios.zip`) | Same BIOS requirements                                         | Strict MAME ROMset/BIOS version alignment needed for zero-friction launch       |

### Key Failure Modes

- **Mobile GPU Per-Pixel OIT Fragility**: PowerVR2 per-pixel sorting stresses mobile tile-based GPUs (Mali/Adreno), historically requiring driver-specific workarounds (custom Adreno drivers in `v2.4`, Mali per-pixel fixes in `v2.5`/`v2.6`) ([Releases](https://github.com/flyinghead/flycast/releases)).
- **Platform Churn (iOS Removal)**: `v2.6` dropped iOS support outright, underscoring the long-term maintenance cost of JIT-dependent native emulators on locked-down mobile OSes.
- **Standalone vs. Core Feature Drift**: Features like wheel mappings, Battle Cable match-code server, and NAOMI multiscreen land first (or exclusively) in standalone Flycast rather than the libretro core ([RetroBat NAOMI Wiki](https://wiki.retrobat.org/systems-and-emulators/supported-game-systems/arcade/sega/sega-naomi)).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `v2.5` (May 7, 2025): DCNet (30+ servers), zero-load GD-ROM arcade, DreamConn+/DreamPicoPort, redesigned mobile on-screen arcade gamepad.
  - `v2.6` (Jan 10, 2026): OpenGL ES per-pixel rendering, Battle Cable match-code server, integer scaling, iOS dropped, texture upscaling removed.
  - `v2.7` (Aug 19, 2026): Frame-rate detection & pacing, NAOMI multiscreen, localization, Android Auto Backup for VMU/NVRAM (`flycast-2.7.apk` is `34.6 MB`, `AppImage` is `19.5 MB`) ([Releases](https://github.com/flyinghead/flycast/releases)).
- **Gaps**:
  - No standardized frame-time or GGPO rollback-cost benchmark on Android 16 / macOS Metal is published in the release notes.

## Cross-Platform, Wasm & Android Implications

- **Android**: First-class target (`34.6 MB` APK in `v2.7`, Google Auto Backup for saves, custom Adreno driver support, Android 16 `Back` handler updates in late-2026 CI) ([Releases](https://github.com/flyinghead/flycast/releases), [Android 16 CI](https://github.com/flyinghead/flycast/actions/runs/35333483309)).
- **Wasm**: Flycast itself is C++ with SH-4 JIT (not a lightweight Wasm core), though community projects like **HollyCast** explore browser-mediated invites and phone-as-VMU/wheel pairing ([HollyCast](https://hollycast.org/)).

## Relevance to `developing-today/code` (`Roc` Arcade Catalog `#28437`)

- **Cabinet & Multi-Device UX Blueprint**: Flycast's **per-game arcade input schemas** (hiding unused on-screen buttons per game), **TATE rotation**, **Battle Cable match-code rooms**, **multiscreen cabinet layouts**, and **MameHooker digital output broadcast** (lamps/haptics) are directly reusable design patterns for the `Roc` Arcade Catalog shell and multiplayer lobbies.
- **Next Action**: See starter specification [`naomi-multiscreen-and-battle-cable-cabinet-linking-lessons-for-roc-arcade-starter.md`](./naomi-multiscreen-and-battle-cable-cabinet-linking-lessons-for-roc-arcade-starter.md).

## Primary Sources

- [Releases · flyinghead/flycast (v1.3 through v2.7, Aug 2026)](https://github.com/flyinghead/flycast/releases)
- [GitHub — flyinghead/flycast](https://github.com/flyinghead/flycast)
- [Sega NAOMI & Flycast Reference — RetroBat Wiki (Dec 2026)](https://wiki.retrobat.org/systems-and-emulators/supported-game-systems/arcade/sega/sega-naomi)
- [HollyCast (Flycast-based Dreamcast/NAOMI/Hikaru Emulator)](https://hollycast.org/)
