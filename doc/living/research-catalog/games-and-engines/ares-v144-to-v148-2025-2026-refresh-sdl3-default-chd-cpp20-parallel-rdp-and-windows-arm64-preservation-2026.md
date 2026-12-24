# `ares` (`v144`–`v148` & Sep 2026 Nightly Refresh): SDL3 Migration, Default CHD Support, C++20, `paraLLEl-RDP` Reset Fixes, and Windows ARM64 Preservation

- **Tier**: `r2` (Refresh Deep Dive)
- **Lane**: `games-and-engines` (Lane 1, Batch 050)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Refreshes**: [`ares` Multi-System Preservation Emulator (2026)](./ares-multi-system-preservation-emulator-2026.md)
- **Related Starter (`r1`)**: [`ares` v148 SDL3, CHD, and Accuracy-First Preservation Lessons for ROC Arcade](./starter-ares-v148-sdl3-chd-and-accuracy-first-preservation-lessons-for-roc-arcade-2026.md)
- **Related Catalog Entries**:
  - [MAME 0.285–0.289 & FBNeo/Fightcade C++20, Lua & CHD Preservation](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [PCSX2 2.4–2.8 Qt6, Wayland, GS Shaders & Namco System 246](./pcsx2-24-to-28-qt6-wayland-gs-shaders-namco-system-246-and-failure-modes-2026.md)

## Executive Summary

**`ares`** (`ares-emulator/ares`, ISC license, successor to `higan` and `bsnes`) is the benchmark open-source, accuracy-first multi-system preservation emulator. Refreshing our earlier 2026 overview, `ares` progressed steadily across **`v144`** (April 28, 2025) through **`v148`** (May 30, 2026) and active **`nightly 2026-09-23`** development builds ([ares GitHub Releases](https://github.com/ares-emulator/ares/releases); [Bezel — ares v148 Tracker](https://retrobezel.com/retro-news/emulators/ares/)). The 2025–2026 engineering cycle modernized `ares`'s host platform and preservation packaging — migrating to **SDL3**, enabling **MAME CHD compressed disc images by default**, adopting **C++20**, shipping **Windows ARM64 (`clang-cl`)** builds, and fixing subtle N64 `paraLLEl-RDP` save-state/reset bugs ([FreshPorts `emulators/ares`](https://www.freshports.org/emulators/ares); [ares Issue #2100](https://github.com/ares-emulator/ares/issues/2100); [SourceForge ares v146 Mirror](https://sourceforge.net/projects/ares.mirror/files/v146/)).

## Release Delta (`v144` → `v148` + Sep 2026 Nightly)

| Release                  | Published    | Verified Platform & Preservation Changes                                                                                                                     |
| :----------------------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v144`**               | `2025-04-28` | **Switched host layer to SDL3**; added **CHD compressed disc support enabled by default**                                                                    |
| **`v145`**               | `2025-07-09` | Incremental core accuracy & platform updates                                                                                                                 |
| **`v146`**               | `2025-08-26` | **N64 `paraLLEl-RDP` reinitialization on system reset** (addressing N64 save-state/reset regressions `#2100`); Windows ARM64 (`clang-cl`) binaries with PDBs |
| **`v147`**               | `2025-12-23` | **C++20 compiler requirement** adopted (`USES=compiler:c++20-lang`); linker fix (`#2329`)                                                                    |
| **`v148`**               | `2026-05-30` | Latest stable release across Windows, macOS, Linux, and FreeBSD                                                                                              |
| **`nightly 2026-09-23`** | `2026-09-23` | Active rolling development track beyond `v148`                                                                                                               |

_Sources: [ares GitHub Releases](https://github.com/ares-emulator/ares/releases), [FreshPorts `emulators/ares`](https://www.freshports.org/emulators/ares), [Bezel ares v148](https://retrobezel.com/retro-news/emulators/ares/), [ares Issue #2100](https://github.com/ares-emulator/ares/issues/2100)._

## Architectural Takeaways for Preservation & ROC Arcade (`#28437`)

1. **SDL3 + CHD as the 2026 Preservation Baseline**: `ares v144`'s simultaneous move to **SDL3** and **default CHD** mirrors [MAME 0.285–0.289](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md) and confirms that modern cross-platform hosts are converging on SDL3 for input/display/audio and CHD for lossless, seekable optical/cartridge archives.
2. **GPU/RDP State Reset Discipline on Save-State Loads (`#2100`)**: `ares v146`'s N64 `paraLLEl-RDP` reset fix illustrates a recurring emulator/runtime bug class — **restoring CPU/RAM state without reinitializing the GPU/renderer state machine** corrupts rendering or freezes execution. Any ROC Arcade save-state or rollback host must treat GPU pipeline/texture caches as derived state invalidated or rebuilt on every state load.
3. **First-Class ARM64 Packaging (`clang-cl`)**: Shipping native Windows ARM64 + PDB symbols alongside macOS/Linux ARM64 reflects 2026 desktop/handheld hardware diversity.

## Primary Sources

- [ares-emulator/ares — GitHub Releases (`v144`–`v148` & Nightly)](https://github.com/ares-emulator/ares/releases)
- [FreshPorts — `emulators/ares` (`v144` SDL3/CHD, `v147` C++20, `v148` May 2026)](https://www.freshports.org/emulators/ares)
- [Bezel — `ares` Latest Version `v148` Release Tracker (Dec 13, 2026)](https://retrobezel.com/retro-news/emulators/ares/)
- [ares Issue #2100 — N64 `paraLLEl-RDP` Reset Reinitialization (`v146`)](https://github.com/ares-emulator/ares/issues/2100)
