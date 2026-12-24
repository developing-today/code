# ScummVM (`2.9.1` → `2026.1.0`–`2026.4.0` CalVer, 2025–Oct 2026): `MetaEngine` Plugins, `OSystem` HAL & Deterministic `Event Recorder`

- **Slug**: `scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026`
- **Category**: `games-and-engines`
- **Lane**: Lane 1 — Games & Engines
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [ScummVM `MetaEngine` Detection & `Event Recorder` Patterns for ROC Arcade Catalog](./scummvm-metaengine-detection-and-event-recorder-patterns-for-roc-arcade-catalog-2026.md)
  - [MAME `0.285`–`0.289` & FBNeo/Fightcade Preservation](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Libretro & RetroArch Core ABI](./libretro-and-retroarch-core-abi-2025-2026-retro-serialize-serialization-quirks-run-ahead-latency-and-arcade-frontend-patterns-2026.md)

## 1. Executive Summary & 2026 CalVer Cadence

In 2026, **ScummVM** transitioned from its legacy `2.x` numbering (`2.9.1` "Slappin da BASS", May 25, 2025) to a **quarterly CalVer release cadence**: `2026.1.0` ("Like a version", Jan 31, 2026) → `2026.2.0` → `2026.3.0` ("Carousels & Killer Whales") → **`2026.4.0` ("Never-slop", Oct 11, 2026)**, marking the project's 25th anniversary ([ScummVM Release Notes](https://docs.scummvm.org/en/latest/help/release.html), [ScummVM News Archive](https://www.scummvm.org/news/archive/), [GitHub Releases](https://github.com/scummvm/scummvm/releases)).

Unlike hardware emulators (MAME, Dolphin, PCSX2), ScummVM reimplements **high-level game script interpreters and engines** in portable C++, allowing original commercial game assets to run natively across desktops, Android, iOS, Libretro, Dreamcast, Haiku, Atari, and retro consoles with minimal CPU overhead.

## 2. Architecture: `OSystem`, `MetaEngine` & `Event Recorder`

- **`OSystem` Hardware Abstraction Layer**: Every platform implements `OSystem` (`OSystem_SDL`, `OSystem_Android`, `OSystem_iOS7`, `OSystem_libretro`, `OSystem_Dreamcast`, `OSystem_3DS`, `OSystem_Wii`, `OSystem_Atari`, etc.), exposing uniform `getMillis()`, `delayMillis()`, `getEventManager()`, `getHardwareInputSet()`, `getKeymapperDefaultBindings()`, graphics surfaces, audio mixing, and sandboxed filesystem access ([ScummVM Events & Time API](https://doxygen.scummvm.org/dc/d87/group__common__system__event__time.html)).
- **`MetaEngine` + Declarative Detection + Dynamic Plugins**: Each supported game engine splits into a lightweight `detection.cpp` table (matching filenames/MD5 hashes so the launcher identifies hundreds of titles without loading engine binaries) and a `MetaEngine` factory (`createInstance(OSystem*, Engine**, DetectedGame)`), backed by dynamic plugin loading so ScummVM can run on memory-constrained targets with only a few megabytes of RAM ([HOWTO-Engines](https://wiki.scummvm.org/index.php/HOWTO-Engines), [MetaEngine Doxygen](https://doxygen.scummvm.org/de/d61/class_meta_engine.html)).
- **Extended Saves Contract**: Engines opt into launcher-level save management via `MetaEngine::hasFeature()` + `checkExtendedSaves()`, implementing `loadGameStream()` and `saveGameStream()` for engine-only payload serialization while ScummVM manages thumbnails, timestamps, and metadata.
- **Deterministic `Event Recorder`**: ScummVM records full input/timer event streams for demo playback and regression testing. Crucially, engines must register their `RandomSource` instances with the framework so RNG state replays identically, and `OSystem` calls accept a `skipRecord` flag so pausing into the Global Main Menu (GMM) does not pollute deterministic recordings.

## 3. 2026 Enhancements, Performance & Failure Modes

- **2026.1–2026.4 Highlights**: Faster OPL3 AdLib sound-chip emulator + `NULL` OPL driver for low-end targets; native YM2149, CDDA, PAL-timing C64 SID audio, and simulated MT-32 LCD messages; ImGui `1.92.6` integration; major compile-time and RAM reductions in TinyGL; installer-less archive extraction; unpacked GUI themes and local `po/` translation loading; new/expanded engines including Gamos (7 titles), Freescape (CPC/C64/Amiga/Atari ST audio + WASD + mobile touch + debugger), Nancy Drew (6 new titles + auto-save flag fixes), M4, SCUMM, TsAGE, and LastExpress ([GitHub Releases](https://github.com/scummvm/scummvm/releases)).
- **Failure Modes**:
  1. **Unregistered RNG Desyncs**: Any engine using unseeded or unregistered randomness breaks `Event Recorder` replay.
  2. **Sandboxed Mobile Storage**: iOS/iPadOS required explicit `2026.1.0` fixes when FluidSynth SoundFont existence checks failed under sandboxed filesystems ([App Store Release Notes](https://apps.apple.com/mr/app/scummvm/id6446184412?l=fr-FR&platform=mac)).
  3. **Original Game Bugs vs. Engine Reimplementation**: Reimplementing scripts exposes original game deadlocks (e.g., V-Cruise deadlocks, M4 Wolf conversation freezes) that require explicit per-game workarounds rather than hardware-level fidelity.

## 4. Cross-Platform, Wasm & Android Implications

ScummVM ships official Android builds (`2026.3.0` on Google Play alongside `2026.4.0` desktop/port binaries), iOS/iPadOS builds, and `OSystem_libretro` cores ([ScummVM Downloads](https://www.scummvm.org/ca/downloads/)). Separating detection metadata from dynamic engine plugins keeps mobile startup fast even as the supported engine catalog grows past 100+ engines.

## 5. Concrete Relevance to Our Projects (`ROC Arcade`, `id`, `Super`, `Launchpad`)

ROC Arcade Catalog (`#28437`) faces the exact same architectural problem as ScummVM: hosting dozens of heterogeneous games inside one unified shell. Directly adoptable patterns:

1. **Detection-Only Catalog Layer**: Keep lightweight cartridge metadata/hash detection decoupled from runtime code loading.
2. **Mandatory `RandomSource` Registration + `skipRecord` Pause Isolation**: Enables zero-effort deterministic replay tests and attract-mode demos across every ROC Arcade cartridge.
3. **Host-Managed Extended Save Envelopes**: Cartridges serialize only game state streams; the host manages thumbnails, timestamps, and cloud/local sync.

## 6. Primary Citations

- [ScummVM Release Notes (`2.9.1` → `2026.1.0`+)](https://docs.scummvm.org/en/latest/help/release.html)
- [ScummVM News Archive (`2026.4.0` "Never-slop", Oct 11, 2026)](https://www.scummvm.org/news/archive/)
- [`scummvm/scummvm` GitHub Releases](https://github.com/scummvm/scummvm/releases)
- [ScummVM Wiki: `HOWTO-Engines`](https://wiki.scummvm.org/index.php/HOWTO-Engines)
- [ScummVM Doxygen: `MetaEngine` & `Events and Time`](https://doxygen.scummvm.org/dc/d87/group__common__system__event__time.html)
