# Ares Emulator (v142–v148, 2025–2026): Multi-System Cycle-Accurate Preservation, `libco` Threading, N64 JIT Rewrites, and SDL 3.4 / `librashader` Architecture

- **Status**: `r2` (Deep Research)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Cycle-Accurate Software Emulation vs. FPGA Hardware Preservation (Starter)](./cycle-accurate-emulation-vs-fpga-preservation-starter.md)
  - [MAME 0.285–0.289, FBNeo & Fightcade Preservation](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)

## 1. Executive Summary & Scope

`ares` is an open-source (ISC-licensed) cross-platform, multi-system emulator descended from Near/byuu's `higan` and `bsnes`, prioritizing hardware accuracy and long-term digital preservation across 8-bit through 32/64-bit consoles, handhelds, computers, and arcade systems (including NES/Famicom, SNES/SFC, N64, GBA, PlayStation, Sega Mega Drive/CD/32X/Master System/SC-3000, PC-Engine, MSX, Neo Geo, and Pioneer LaserActive). Between February 2025 (`v142`) and May 30, 2026 (`v148`, plus `nightly 2026-09-23`), `ares` shipped major **N64 CPU & RSP JIT rewrites**, refactored its **PlayStation core onto `libco` cooperative threading**, dropped macOS OpenGL in favor of **Metal** (via `MoltenVK 1.4.1`), upgraded its frontend stack to **SDL `3.4.4`** and **`librashader 0.10.1`**, and added per-core input mapping and `--kiosk` arcade cabinet mode.

## 2. Architecture & Design Mechanics

- **Cooperative Hardware Concurrency (`libco`)**: Rather than approximating inter-chip interactions with coarse scanline/frame slices, `ares` models independent hardware chips (CPU, PPU/VDP, APU/SPU, coprocessors, CD-ROM controllers) as lightweight cooperative coroutines via `libco`, synchronizing whenever one chip reads/writes a shared bus or timing boundary. In `v148`, the Sony PlayStation core was refactored to use `libco` threading (fixing CD-ROM command/busy timing, DMA chopping, MDEC FIFO, and PAL/NTSC GPU clock accuracy), and `libco` aligned `co_active_buffer` on `amd64` and `aarch64`.
- **Unified Driver Abstraction (`ruby` & `nall`)**: Platform I/O (video, audio, input) lives in `ruby`, allowing `ares` to pair accurate emulation cores with modern host backends: Metal (default on macOS as of `v148`), OpenGL `4.6` (added on Windows in `v148`), Vulkan/`MoltenVK 1.4.1`, `librashader 0.10.1` + `slang-shaders` for CRT/LCD post-processing, XAudio2 `2.9`, and `SDL 3.4.4` with deterministic controller device IDs.
- **Selective JIT vs. Pure Interpreter Discipline**: `ares` maintains strict accuracy gates on recompilers. In `v145` (Jul 2025), the team _temporarily removed_ the PlayStation recompiler until interpreter accuracy matured; conversely, in `v148` (May 2026), rewritten N64 VR4300 CPU and RSP JITs delivered major speedups while adding homebrew extensions, reverse-endian mode, and EEPROM timing.
- **Arcade & Cabinet Ergonomics**: `v148` added `--kiosk` mode (launch with zero UI chrome), `--settings-file`, `--save-state`, `--pseudofullscreen`, Dip Switches menu fixes on Linux, per-core input mappings, and manual integer scaling ratios—making `ares` viable inside dedicated arcade cabinets and HTPC frontends.

## 3. History & 2025–2026 Evolution

- **`v142`–`v144` (Feb–Apr 2025)**: Incremental accuracy and build maintenance across cores and platforms.
- **`v145` (Jul 9, 2025)**: Added GBA Real-Time Clock & Game Boy Player support, ARM7TDMI undocumented encodings, Sega SC-3000 support, GBC HDMA/GDMA timing fixes, N64 Transfer Pak GBC selection, PlayStation accuracy fixes (temporarily removing PS1 recompiler), and SDL `3.2.14` / `librashader 0.8.1`.
- **`v146`–`v147` (Aug–Dec 2025)**: Continued multi-core preservation updates and dependency refreshes.
- **`v148` (May 30, 2026 — 300 commits, 20 contributors)**:
  - Rewrote N64 CPU & RSP JITs for major performance gains; added Cubivore support and region-free homebrew ROM headers.
  - Refactored PlayStation core onto `libco` threading with extensive CD-ROM, DMA chopping, MDEC, GPU hblank, and timer IRQ fixes.
  - Added GBA prefetcher 128KiB boundary & OAM stage timings, Super Game Boy GBC loading, Famicom data recorder & Dendy, Pioneer LaserActive disc swapping, and MSX/SC-3000 tape support.
  - Removed macOS OpenGL (defaulting to Metal), added Windows OpenGL `4.6`, upgraded to SDL `3.4.4`, `librashader 0.10.1`, `MoltenVK 1.4.1`, `libchdr 0.3.0`, and added `--kiosk` mode + per-core input mappings.
- **Nightly (`2026-09-23`)**: Ongoing post-`v148` work including Super Multitap support on SFC.

## 4. Design Trade-Offs & Failure Modes

| Dimension                             | Strength                                                                            | Trade-Off / Failure Mode                                                                                                                              |
| :------------------------------------ | :---------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Cycle-Accurate `libco` Coroutines** | Eliminates entire classes of game-specific hacks; exposes authentic hardware quirks | Significantly higher single-thread CPU overhead than HLE/scanline emulators (e.g., RetroArch fast cores); harder to run on low-power ARM/Wasm targets |
| **Strict Preservation Scope**         | Clean, readable C++ reference implementation of dozens of historical systems        | Smaller arcade board coverage than MAME/FBNeo; experimental cores (like PS1) trade speed for accuracy until stable                                    |
| **Host Binary Distribution**          | Native macOS universal, Windows x64/arm64, Linux, and FreeBSD 15.0 builds           | Windows code-signing certificate expired as of `v148` (unsigned Windows binaries trigger SmartScreen warnings until replaced)                         |
| **No Built-in Rollback Netplay**      | Keeps core architecture uncluttered and deterministic                               | Unlike Fightcade/FBNeo or RetroArch, lacks integrated GGPO/rollback online multiplayer                                                                |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - `ares v148` (May 30, 2026, commit `0aafd85`) shipped 300 commits from 20 contributors, including N64 CPU/RSP JIT rewrites, `libco`-threaded PlayStation core, macOS Metal default / OpenGL removal, SDL `3.4.4`, `librashader 0.10.1`, `MoltenVK 1.4.1`, `libchdr 0.3.0`, `--kiosk` flag, and expired Windows signing certificate notice ([ares GitHub Releases](https://github.com/ares-emulator/ares/releases)).
  - `ares v145` (Jul 9, 2025) verified ARM7TDMI/GBA RTC, SC-3000, and temporary PS1 recompiler removal.
- **Qualitative / Unbenchmarked Claims**:
  - Release notes state "significant performance gains across the N64 library" in `v148` without publishing standardized FPS/frame-time tables across specific host CPUs; independent hardware benchmarks are needed for low-power/handheld targets.
- **Speculation / Open Questions**:
  - When the PlayStation recompiler will return and whether `ares` will add additional arcade boards or official WebAssembly/Android builds.

## 6. Cross-Platform, Wasm & Android Implications

- **Desktop & Cabinets (Linux/macOS/Windows/FreeBSD)**: First-class support including `aarch64` macOS/Windows and FreeBSD `15.0`, plus `--kiosk`, `--pseudofullscreen`, and `slang-shaders` via `librashader`.
- **Wasm & Android**: `ares`'s reliance on native `libco` assembly context-switching, desktop GPU drivers, and heavy single-thread cycle accuracy makes it poorly suited to browser Wasm and unoptimized for mobile Android compared to libretro cores or lightweight fantasy consoles.

## 7. Relevance to `developing-today/code` (`ROC Arcade #28437`, Homelab Cabinets)

- **Timing & Hardware-Reference Gold Standard**: When designing retro-inspired constraints or CRT shader pipelines (`slang-shaders` + `librashader`) for **ROC Arcade (`#28437`)**, `ares` serves as the readable, non-hacked reference for authentic PPU/APU/input polling timings and integer viewport scaling.
- **Kiosk & Per-Core Input Ergonomics**: `v148`'s `--kiosk`, `--settings-file`, deterministic SDL `3.4.4` controller IDs, and per-core input mappings are directly useful both for homelab arcade cabinets and as UX patterns for a ROC Arcade launcher.

## 8. Primary Citations

1. [ares-emulator/ares Official GitHub Releases (`v140`–`v148`, `nightly 2026-09-23`)](https://github.com/ares-emulator/ares/releases)
