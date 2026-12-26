# BizHawk (`2.10`–`2.11.1`, 2025–May 2026) & Dec 2026 Dreamcast Core: Waterbox Determinism, `.bk2` / TAStudio Greenzone Decay, PSP/3DS Savestate Pitfalls, and Lua Automation for ROC Arcade

- **Catalog lane**: Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status**: Living research note (baseline anchored December 26, 2026)
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**:
  - [TASEmulators/BizHawk Releases](https://github.com/TASEmulators/BizHawk/releases) (`2.10` Jan 7, 2025 → `2.11` Sep 20, 2025 → `2.11.1` May 1, 2026)
  - [BizHawk `2.11` & Dec 2026 Dreamcast Coverage (Retro Replay)](https://retro-replay.com/bizhawk-2-11-released-new-cores-fixes-and-features-arrive-in-september-2025/)
  - [BizHawk Issue `#4560` (TAStudio/Basic Bot Regression)](https://github.com/TASEmulators/BizHawk/issues/4560), [Issue `#4642` (PSP Core Determinism & Greenzone Stragglers)](https://github.com/TASEmulators/BizHawk/issues/4642), and [Issue `#2510` (Multitrack / `TAStudioMPR`)](https://github.com/TASEmulators/BizHawk/issues/2510)
  - [Waterbox Determinism Sandbox Lineage (`chimera-common-minibox`)](https://github.com/ToolAssisted-run/chimera-common-minibox) & [BizHawk TAS Architecture Overview](https://www.insertmorecoins.es/en/bizhawk-the-speedrun-emulator/)

## Executive Summary

**BizHawk** (`EmuHawk`) is the flagship multi-system emulator frontend built specifically for **Tool-Assisted Speedruns (TAS)**, frame-exact input replay verification, RAM inspection, and Lua-driven automation across dozens of retro consoles and PCs. Unlike general-purpose play frontends (RetroArch, ES-DE), BizHawk treats **bit-for-bit determinism** as a hard contract: given the same ROM, BIOS, core settings, and `.bk2` input movie file, replaying from frame 0 must reproduce the exact same execution trace every time ([InsertMoreCoins](https://www.insertmorecoins.es/en/bizhawk-the-speedrun-emulator/)).

Across 2025–2026 (`2.10` → `2.11` → `2.11.1`, plus Dreamcast core support landing December 13, 2026), BizHawk expanded aggressively into modern/complex systems (**3DS via Encore**, **DSDA-Doom**, **DOSBox-X**, **experimental PPSSPP/PSP**, and **Dreamcast**) while exposing exact engineering lessons directly applicable to **ROC Arcade Catalog (`#28437`)** and `doc/roc-arcade-program/`:

1. **Separating portable input logs (`.bk2`) from mutable editing state (`.tasproj` + Greenzone)**: `.bk2` stores minimal per-frame input logs and metadata for long-term archival and cross-version replay, whereas `.tasproj` adds an interactive piano-roll state cache (**Greenzone**) managed by `TasStateManager` with smart **Greenzone decay** so memory stays bounded during long editing sessions ([InsertMoreCoins](https://www.insertmorecoins.es/en/bizhawk-the-speedrun-emulator/)).
2. **Deterministic native core sandboxing (`Waterbox`)**: Wrapping third-party C/C++ emulator cores inside a custom determinism sandbox (`Waterbox`, also adapted by Chimera's `chimera-common-minibox`) constrains heap layout, host syscalls, and memory snapshots so savestates capture complete core state without host-OS nondeterminism ([chimera-common-minibox](https://github.com/ToolAssisted-run/chimera-common-minibox)).
3. **Real-world determinism leaks in modern cores (`#4642` & `#4560`)**: Wrapping complex 3D/handheld cores (PPSSPP in `2.11.1` and Encore 3DS) exposed two classic failure modes—**persistent save-file bleed across savestates** and **RNG divergence when clearing the Greenzone**—while `2.11` briefly broke automated bots (`Basic Bot`) by auto-disabling TAStudio Recording Mode on savestate/branch load (fixed in `2.11.1`) ([Issue #4642](https://github.com/TASEmulators/BizHawk/issues/4642); [Issue #4560](https://github.com/TASEmulators/BizHawk/issues/4560)).

## 2025–2026 Release Timeline

| Release | Date | New Cores & Key Changes | Source |
| --- | --- | --- | --- |
| **`2.10`** | Jan 7, 2025 | Added **Encore** (Citra 3DS), **PUAE** (Amiga), **Stella** (Atari 2600), and **ChannelFHawk**; updated Genplus-GX and QuickerNES | [GitHub Releases](https://github.com/TASEmulators/BizHawk/releases) |
| **`2.11`** | Sep 20, 2025 | Added **DSDA-Doom** (Doom/Heretic/Hexen) and **DOSBox-X** (DOS/early Windows); updated `melonDS` (JIT, partial DSi SD, savestates), `Encore` (UTC RTC, DLC/Update CIAs, savestates), `Faust` (SNES), `C64Hawk` (Lorenz C64 tests); EmuHawk gained relative mouse, OpenAL improvements, RetroAchievements offline crash fix, faster DiscoHawk CHD writes, and Lua memory/comm fixes | [GitHub Releases](https://github.com/TASEmulators/BizHawk/releases); [Retro Replay](https://retro-replay.com/bizhawk-2-11-released-new-cores-fixes-and-features-arrive-in-september-2025/) |
| **`2.11.1`** | May 1, 2026 | Added **experimental PPSSPP (PSP)** core; fixed DSDA-Doom analog weapon selection; fixed TAStudio/Basic Bot recording-mode regression (`#4560`); shipped `TAStudioMPR` multitrack improvements; Linux x64 (`92.7 MB`) and Windows x64 (`93.4 MB`) builds | [GitHub Releases](https://github.com/TASEmulators/BizHawk/releases); [Issue #4560](https://github.com/TASEmulators/BizHawk/issues/4560); [Issue #2510](https://github.com/TASEmulators/BizHawk/issues/2510) |
| **Dreamcast Core** | Dec 13, 2026 | BizHawk Dreamcast core support landed in late 2026 | [Retro Replay](https://retro-replay.com/bizhawk-2-11-released-new-cores-fixes-and-features-arrive-in-september-2025/) |

## Core Architecture & Engineering Trade-Offs

### 1. Waterbox Determinism Sandbox vs. Direct Native Cores

Most emulators link C/C++ cores directly into the host process, where `malloc` address randomization, uninitialized stack bytes, host wall-clock RTCs, and background audio/GPU threads silently poison savestate reproducibility. BizHawk's **Waterbox** architecture isolates deterministic native cores inside a controlled memory sandbox with deterministic memory allocation and host-controlled I/O, ensuring that snapshotting a core's linear memory produces a byte-exact savestate.

**Trade-off**: Complex modern cores with JIT compilers, GPU hardware renderers, or large virtual filesystems (like PPSSPP, Encore 3DS, and melonDS JIT) are difficult or impossible to run purely inside Waterbox without major rewrites—forcing BizHawk to host them outside the strict sandbox and chase determinism leaks case-by-case.

### 2. `.bk2` Portable Input Logs vs. TAStudio `.tasproj` & Greenzone Decay

- **`.bk2` (Movie Archive)**: A compact, version-resilient input log recording every controller button/axis state per frame plus core/ROM/BIOS metadata. Because `.bk2` contains no raw savestate blobs, it survives core/UI upgrades and serves as the canonical verification artifact for TASVideos judges.
- **`.tasproj` (TAStudio Piano Roll + Greenzone)**: Wraps the input log with a timeline of cached savestates ("Greenzone") managed by `TasStateManager` so authors can scrub backward and edit frame $N$ without re-simulating from frame 0. To keep RAM usage under control on large-RAM systems, TAStudio uses a **smart Greenzone decay** algorithm that progressively thins older intermediate states while preserving dense snapshots near the edit cursor, paired with custom `InputRoll` rendering for 2–3× faster UI redraws across RAM Watch, RAM Search, Trace Logger, and Debugger ([InsertMoreCoins](https://www.insertmorecoins.es/en/bizhawk-the-speedrun-emulator/)).

### 3. Failure Modes Observed in 2025–2026

| Failure Mode | Observed Case | Root Cause & Lesson |
| --- | --- | --- |
| **Persistent save-file bleed across savestates** | PSP (`#4642`) & 3DS (`Encore`) cores | Virtual storage / flash save files mutated outside the savestate buffer survive state loads, breaking rewind and TAStudio branching ([Issue #4642](https://github.com/TASEmulators/BizHawk/issues/4642)) |
| **Greenzone-clear RNG divergence** | PSP (`#4642`) | Clearing cached states and replaying from frame 0 yields different enemy spawns than scrubbing within Greenzone—proving savestate serialization missed hidden host/thread/timing state ([Issue #4642](https://github.com/TASEmulators/BizHawk/issues/4642)) |
| **Modal state regressions breaking bots** | `2.11` TAStudio + `Basic Bot` (`#4560`) | Implicitly toggling Recording Mode off on branch/state load silently discarded automated bot inputs until fixed in `2.11.1` ([Issue #4560](https://github.com/TASEmulators/BizHawk/issues/4560)) |
| **Host RTC nondeterminism** | 3DS (`Encore`, fixed in `2.11`) | Unpinned local timezones/clocks desync replays across machines; pinning RTC to explicit UTC timestamps is mandatory for reproducible movies |

## Concrete Relevance to ROC Arcade Catalog (`#28437`) & `doc/roc-arcade-program/`

1. **Adopt the `.bk2` / `.tasproj` split for ROC Arcade replay & CI golden-frame tests**:
   - Store **canonical ROC Arcade replays** as tiny, immutable, human-inspectable per-frame input logs (plus cartridge BLAKE3 hash, host ABI version, and explicit UTC virtual clock seed)—never commit heavy raw memory snapshots to Git.
   - Keep **rewind / Greenzone state caches** strictly ephemeral in the host runner, thinned with a logarithmic/decay retention policy (dense snapshots for recent frames, sparse keyframes for older history) so memory stays bounded on mobile and Wasm hosts.
2. **Enforce a Greenzone-clear determinism CI gate**:
   - Inspired directly by BizHawk `#4642`, every ROC Arcade cartridge CI suite should run a **snapshot-vs-clean-replay equivalence test**: advance to frame $T$, save/load state mid-run, continue to frame $T+K$, and assert that the final state hash equals an uninterrupted replay from frame 0. Any divergence immediately catches leaked persistent storage, unseeded RNG, or host-clock reads.
3. **Pure Roc + Wasm/host linear memory already gives Waterbox-grade determinism by construction**:
   - Because ROC Arcade cartridges run pure functional Roc logic over explicit host-owned state and virtualized save buffers (zero ambient OS syscalls, zero wall-clock reads, zero hidden heap pointers), ROC Arcade gets BizHawk's **Waterbox** determinism guarantees natively across Linux, macOS, Windows, Android, and WebAssembly—without needing OS-level memory sandboxing hacks.
4. **Expose a headless Lua/scriptable verification harness**:
   - BizHawk's Lua memory/input hooks and `Basic Bot` show how valuable scriptable frame-advance + RAM/state watchpoints are for automated playtesting, regression hunting, and achievement trigger validation (`rcheevos`-style). Keeping recording/playback mode transitions explicit (never silently toggled by state loads, avoiding `#4560`) makes headless CI bots rock-solid.

## Related Catalog Notes

- [Ares v144–v148 (2025–2026 Refresh): SDL3 Default, CHD, C++20, Parallel-RDP & Windows ARM64 Preservation](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
- [PPSSPP 1.19–2.0.2 (2025–2026): XMB LLE, IR JIT, SDL3, Metal, Oboe Android 17 & Ad-Hoc Relay](./ppsspp-119-to-202-2025-2026-xmb-lle-ir-jit-sdl3-metal-oboe-android-17-and-ad-hoc-relay-2026.md)
- [melonDS 1.0–1.1, melonDS DS Libretro & melonDS Android 2.0 (2025–2026): Multi-Instance Core, Compute Renderer, DSi DSP HLE & Dual-Screen Lessons for ROC Arcade](./melonds-10-to-11-melonds-ds-libretro-and-melonds-android-20-2025-2026-multi-instance-core-compute-renderer-dsi-dsp-hle-and-dual-screen-lessons-for-roc-arcade-2026.md)
- [Flycast v2.5–v2.7 (2025–2026): Dreamcast, NAOMI Multiscreen, GGPO, Battle Cable & DCNet](./flycast-v25-to-v27-2025-2026-dreamcast-naomi-multiscreen-ggpo-battle-cable-and-dcnet-2026.md)
- [RetroAchievements & `rcheevos` (2025–2026): Declarative Memory Triggers, Array VM, Hardcore Mode & Custom Hosts](./retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026.md)
- [ScummVM 2026 CalVer (2026.1–2026.4): MetaEngine, OSystem, Event Recorder & Multi-Engine Preservation](./scummvm-2026-calver-20261-to-20264-metaengine-osystem-event-recorder-and-multi-engine-preservation-2026.md)
