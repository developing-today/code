# Super Nintendo (PVSnesLib 4.8.0) and Sega Mega Drive / Genesis (SGDK 2.11): 2025–2026 16-Bit Hardware Architecture, Lag-Frame ISRs, Bus-Safe DMA, and Asset Pipeline Lessons for ROC Arcade

- **Status:** Active Reference (`research-library-lane1`, batch `b149`)
- **Last Verified:** 2026-12-28
- **Related Issues:** `#20785`, `#28437`
- **Sibling References:**
  - [Neo Geo MVS/AES & Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [Neo Geo Fix-Layer and CPS Sprite-Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
  - [LLVM-MOS Modern C/C++23 for 6502 and NES Homebrew Toolchains](./llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md)
  - [NES NMI Dirty-Flag and 9-Byte Entity-Table Patterns for ROC Arcade Starter](./nes-nmi-dirty-flag-and-9byte-entity-table-patterns-for-roc-arcade-starter.md)
  - [mGBA 0.10.5 to 0.11 GBA/GB Accuracy, Savestate-in-PNG, Lua Scripting, GDB Stub, and Bus-Factor Lessons](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
  - [Tiled and LDtk 2D Level Pipelines for ROC Arcade](./tiled-and-ldtk-2d-level-pipelines-roc-arcade-2026.md)

## 1. Executive Summary

The 16-bit home console generation—anchored by the **Super Nintendo / Super Famicom** and the **Sega Mega Drive / Genesis**—sits directly between the 8-bit NES/6502 constraints and the 16-bit arcade boards (Neo Geo MVS, Capcom CPS-1/CPS-2) already cataloged in this library. Both platforms remain actively developed by modern homebrew communities in 2025–2026 through two mature C SDKs: **[PVSnesLib](https://github.com/alekmaul/pvsneslib/releases)** (reaching `4.8.0` on November 25, 2026) and **[SGDK](https://github.com/Stephane-D/SGDK/releases)** (reaching `2.11` in April 2025).

Examining the hardware architectures alongside real 2024–2026 SDK engineering fixes reveals six concrete invariants that transfer directly to the **ROC Arcade Catalog (`#28437`)** host/runtime design:

1. **Lag-frame-aware VBlank/frame boundaries:** PVSnesLib `4.3.0` rewrote its VBlank ISR with explicit `lag_frame_counter` detection so overrun frames never corrupt OAM DMA or drop edge-triggered `keysUp()`/`keysDown()` transitions.
2. **Zero-CPU per-scanline effects (HDMA) vs. CPU-scheduled HBlank callbacks:** SNES HDMA streams register tables per scanline without interrupting the CPU; Mega Drive uses `HINTERRUPT_CALLBACK` and per-line H-scroll tables. For ROC Arcade's pure-functional host ABI, declarative per-frame render-command tables mirror HDMA far more cleanly than imperative per-scanline callbacks.
3. **Co-processor bus contention & audio handshakes:** Mega Drive's 68000 DMA stalls the Z80 audio bus (requiring SGDK's `Z80_useBusProtection`, `Z80_setForceDelayDMA()`, and `HALT_Z80_ON_IO`), while SNES's decoupled SPC700 avoids bus contention at the cost of IPC handshake deadlocks (fixed by PVSnesLib `4.6.0`'s `snesmod` streaming watchdog `#334`).
4. **Declarative build-time asset compilers & map patching:** SGDK's `rescomp` and PVSnesLib's `gfx4snes`/`tmx2snes`/`smconv` (unified in `4.8.0`) compile Tiled `.tmx`/`.tmj` maps, flipped-tile deduplication (`#319`), and sprite slices ahead of time, while SGDK `2.10`–`2.11` (`MapDataPatchCallback`, `COLUMN_AHEAD`/`ROW_AHEAD`) and PVSnesLib `4.4.0` (`DynamicMap`/`mapbuffer`) formalize streaming mutation of large maps inside tiny RAM budgets.
5. **Deterministic memory, fixed-point math, and PRNG contracts:** SGDK `2.00` ships fixed-capacity `pool`/`object` allocators, `fix16`/`fix32`, reproducible `random()`, and a symbol-backed crash handler (Vladikcomper)—all directly analogous to ROC Arcade's zero-allocation deterministic tick loop.
6. **Compiler/linker invariants at ABI boundaries:** PVSnesLib `4.3.0` forces `tcc` imaginary registers to Direct Page offset `$00` (failing the build if displaced), and `4.8.0` fixed a subtle 24-bit bank-aware `NULL` bug where `$7F:0000` tested equal to `NULL` because only the low 16 bits were checked.

## 2. 16-Bit Hardware Architecture Comparison

The two consoles represent contrasting hardware philosophies documented in Rodrigo Copetti's [Super Nintendo / Famicom Architecture](https://www.copetti.org/writings/consoles/super-nintendo/) and [Mega Drive / Genesis Architecture](https://www.copetti.org/writings/consoles/mega-drive-genesis/) analyses:

| Subsystem                | Super Nintendo / Super Famicom                                                                                                             | Sega Mega Drive / Genesis                                                                                         | ROC Arcade Implication                                                                                      |
| :----------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------- |
| **Main CPU**             | Ricoh 5A22 (65C816) @ 2.68 MHz (SlowROM) / 3.58 MHz (FastROM); 16-bit ALU, 24-bit banked addressing (64 KB banks), relocatable Direct Page | Motorola 68000 @ 7.67 MHz; 32-bit registers, 16-bit external bus, flat linear 24-bit address space                | Flat linear addressing simplifies entity/state tables; banked architectures punish pointer/NULL assumptions |
| **Work RAM**             | 128 KB WRAM (two 64 KB banks `$7E`/`$7F`) + 64 KB VRAM + 64 KB dedicated Audio PSRAM                                                       | 64 KB main 68k RAM + 64 KB VRAM + 8 KB Z80 sound RAM                                                              | Explicit fixed-size pools beat heap fragmentation under strict RAM budgets                                  |
| **Video Processor**      | S-PPU1 + S-PPU2; standard `256×224`, 8 BG modes (incl. Mode 7 affine), hardware Color Math (add/sub/half)                                  | Yamaha YM7101 VDP; `320×224` (H40) or `256×224` (H32), 2 scroll planes (A/B) + Window, Shadow/Highlight           | Standardize logical virtual resolution + explicit plane/layer contracts                                     |
| **Color Palette**        | 256 active colors from 32,768 (RGB555)                                                                                                     | 64 active colors (4×16 palettes) from 512 (RGB333)                                                                | Palette-indexed layer budgets encourage crisp visual hierarchy                                              |
| **Sprite Budget**        | 128 sprites total; 32 sprites/scanline; 34 8×8 tile slivers/scanline                                                                       | 80 sprites total (H40); 20 sprites/scanline; 320 sprite pixels/scanline                                           | Explicit per-frame & per-scanline sprite/draw-call budgets prevent silent flicker                           |
| **DMA & Raster Effects** | 8-channel General DMA + **HDMA** (hardware per-scanline register updates with zero CPU overhead)                                           | VDP DMA (68k-to-VRAM, VRAM fill/copy) + per-line H-scroll table + H-Int CPU callbacks                             | Prefer declarative per-frame raster/effect command lists (HDMA model) over host callbacks                   |
| **Audio Subsystem**      | Sony SPC700 (S-SMP) + S-DSP: 8-ch 16-bit BRR ADPCM, Gaussian interpolation, echo/FIR; fully decoupled bus                                  | Yamaha YM2612 (6-ch 4-op FM + ch6 8-bit DAC) + TI SN76489 PSG (3 square + 1 noise); Z80 shares bus during 68k DMA | Decouple audio thread via lock-free command ring + watchdog timeouts on streaming handshakes                |
| **Cartridge Expansion**  | Enhancement chips on cart bus (Super FX, SA-1, DSP-1, CX4)                                                                                 | SVP (Virtua Racing), lock-on/bank-switchers                                                                       | Keep core host ABI small and expose optional extensions via versioned capability flags                      |

## 3. PVSnesLib (`4.3.0`–`4.8.0`, 2024–2026) Deep Dive

[PVSnesLib (`alekmaul/pvsneslib`)](https://github.com/alekmaul/pvsneslib/releases) pairs a C compiler toolchain (`816-tcc`, `816-opt`, `wla-dx`) with SNES runtime libraries (`lib`) and asset tools (`gfx4snes`, `tmx2snes`, `smconv`, `constify`). Its 2024–2026 release history is a goldmine of real-world embedded game-engine bug classes:

### 3.1 Lag-Frame-Safe VBlank ISR & Input Integrity (`4.3.0`)

In `4.3.0` (June 10, 2024), PVSnesLib added HiROM/FastROM support (`#273`) and rewrote `vblank.asm` (`#282`) to distinguish normal frames from **lag frames**:

- `WaitForVBlank()` coordinates with a `lag_frame_counter` so that when game logic overruns a 16.67 ms frame, the NMI/VBlank handler **skips partial OAM DMA** and preserves pad state instead of overwriting half-updated sprite buffers or swallowing `keysUp()`/`keysDown()` edge transitions.
- Automatic OAM DMA only runs on non-lag frames.
- **Direct Page Alignment Guard:** `4.3.0` forces `tcc` imaginary registers to Direct Page address `0`, instructing `wla-dx` to fail the build if anything displaces them—eliminating the 65C816's silent +1-cycle penalty whenever `D.l != 0`.

### 3.2 Streaming Maps, Tile Deduplication & Audio Watchdogs (`4.4.0`–`4.6.0`)

- **`4.4.0` (March 8, 2025):** Added `spcPauseMusic` / `spcResumeMusic` (`#213`) plus `DynamicMap` and `mapbuffer` examples for mutating scrollable tilemaps in WRAM.
- **`4.5.0` (December 27, 2025):** Added configurable SRAM bank/offset for LoROM and HiROM saves (`#317`) and **flipped tile deduplication** (`#319`) to shrink VRAM tile footprints automatically.
- **`4.6.0` (July 28, 2026):** Introduced auto-generated `hdr.asm` ROM headers (breaking legacy manual headers), a `Mode7Affine` example (`#330`), unlimited asset subdirectories (`#333`), and an **`snesmod` SFX streaming handshake watchdog (`#334`)** fixing a real-hardware hang (`#226`) where missed SPC700 IPC acknowledgments could deadlock the main CPU.

### 3.3 Compiler Correctness & Unified Asset Tooling (`4.7.0`–`4.8.0`)

- **`4.7.0` / `4.7.1` (November 7 & 15, 2026):** Improved `816-tcc` code speed and reduced generated ROM size, alongside a null-pointer fix (`#350`).
- **`4.8.0` (November 25, 2026):**
  - Fixed a classic segmented/banked-memory compiler bug in `816-tcc`: pointers to `$7F:0000` (the start of the second 64 KB WRAM bank) were misclassified as `NULL` because only the low 16 bits were tested against zero.
  - Fixed a store-reordering bug in the `816-opt` peephole optimizer.
  - Added `spcSetMusicLoop(u8)` and `spcIsMusicPlaying()` to `SNESMOD`.
  - Fixed `tmx2snes` loading of Tiled 1.12 `.tmj` JSON maps (`#341`).
  - Rewrote `constify` and `smconv` in C with a unified CLI parser matching `gfx4snes`, eliminating drift across build-pipeline tools.

## 4. SGDK (`2.00`–`2.11`, 2024–2025) Deep Dive

[SGDK (`Stephane-D/SGDK`)](https://github.com/Stephane-D/SGDK/releases) ([repository](https://github.com/Stephane-D/sgdk)) targets the Motorola 68000 with GCC and a rich, game-oriented C runtime plus the declarative `rescomp` asset compiler.

### 4.1 Runtime Architecture, Audio Bus Protection & Crash Diagnostics (`2.00`)

Released in January 2024, SGDK `2.00` established the modern Mega Drive homebrew baseline:

- **XGM2 Audio Driver & `xgm2tool`:** Replaced legacy XGM with improved compression, multi-channel PCM/FM/PSG scheduling, and explicit Z80/68k bus protection (`HALT_Z80_ON_IO` PCM mitigation, `Z80_useBusProtection`, and `Z80_setForceDelayDMA()`). Because VDP DMA from the 68000 locks out Z80 access to ROM/main bus, delaying or guarding DMA prevents audible PCM distortion and bus stalls.
- **Vladikcomper Error Handler:** Built-in 68000 exception screen with symbol-resolved stack backtrace, dramatically shortening hardware debugging cycles.
- **Deterministic Game Runtime Primitives:** Fixed-capacity `pool` and `object` allocators, volatile-safe `fix16`/`fix32` fixed-point types, `bool` shrunk from `u16` to `u8`, reproducible `random()`, `SYS_nextFrame()`, and `HINTERRUPT_CALLBACK` for raster effects.
- **Declarative Asset Compilation (`rescomp`):** Compiles `.res` manifests covering Tiled TMX maps, tilesets, automatic sprite slicing, and XGM2 audio tracks into linkable C/ASM assets with zero runtime parsing.

### 4.2 Dynamic Map Patching & Audio Polish (`2.10`–`2.11`)

Released April 1–2, 2025, `2.10` and `2.11` focused on streaming level mutation and audio stability:

- **`MapDataPatchCallback(..)`** and **`MAP_overridePlaneSize(..)`** enable runtime modification of streamed tilemaps (destructible tiles, doors, animated switches) without duplicating entire map arrays in 64 KB RAM.
- **`COLUMN_AHEAD` / `ROW_AHEAD`** tuning controls off-screen tile prefetch margins during fast scrolling.
- Integrated `musicg` into `XGM2Tool` and resolved XGM2 loop, PCM, and PSG edge cases.

### 4.3 Licensing & Build Ergonomics

- **Licensing:** SGDK's library and tools are MIT-licensed; the bundled `m68k` GCC toolchain and `libgcc` are GPLv3 with the GCC Runtime Library Exception (allowing closed or permissively licensed ROM binaries).
- **Linux/CI Workflow:** While upstream SGDK is Windows-first, the community maintains native Linux container builds via `doragasu/docker-sgdk`, making reproducible CI ROM compilation straightforward.

## 5. Concrete Lessons for ROC Arcade Catalog (`#28437`)

Mapping these 16-bit engineering lessons onto `doc/roc-arcade-program/` yields six actionable contracts for ROC Arcade's host/platform ABI and starter templates:

| 16-Bit Pattern                                              | Source Precedent                                                                                    | ROC Arcade Host / Cartridge Contract                                                                                                                                          |
| :---------------------------------------------------------- | :-------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Lag-frame-safe input & present boundary**                 | PVSnesLib `4.3.0` (`vblank.asm`, `lag_frame_counter`)                                               | Never drop `pressed`/`released` edge bits on slow frames; latch edge inputs across sub-ticks and skip partial present swaps if a frame overruns.                              |
| **Declarative per-frame raster/effect tables**              | SNES HDMA vs. Mega Drive `HINTERRUPT_CALLBACK`                                                      | Express palette swaps, parallax scroll splits, and affine/Mode-7 transforms as pure Roc data tables submitted once per frame—avoiding host-to-Roc per-scanline callbacks.     |
| **Bounded IPC / audio command ring with watchdog**          | PVSnesLib `4.6.0` (`#334`) & SGDK `2.00` (`Z80_useBusProtection`)                                   | Keep audio synthesis on a decoupled host thread fed by a fixed-size command ring; enforce bounded timeouts on streaming handshakes and never block the sim tick on audio I/O. |
| **Build-time asset compiler + flipped-tile dedup**          | SGDK `rescomp`, PVSnesLib `4.5.0` (`#319`) & `4.8.0` (`tmx2snes` `.tmj` `#341`)                     | Standardize a single build-time asset pipeline (Tiled `.tmj` / LDtk -> packed Roc/binary tables with H/V-flip deduplication) and unified CLI flags across tools.              |
| **Streaming map patch overlays**                            | SGDK `2.10` (`MapDataPatchCallback`, `COLUMN_AHEAD`/`ROW_AHEAD`) & PVSnesLib `4.4.0` (`DynamicMap`) | Keep base level maps immutable in ROM/const data and represent destructible/interactive tiles as a compact sparse patch overlay in Roc game state.                            |
| **Deterministic pools, fixed-point & symbol crash screens** | SGDK `2.00` (`pool`, `fix16`/`fix32`, reproducible `random()`, Vladikcomper backtrace)              | Ship a deterministic fixed-point + PRNG starter module and a structured host crash overlay displaying the Roc state hash, tick number, and last input frame for bug repros.   |

## 6. Primary Sources

- [PVSnesLib Releases (`alekmaul/pvsneslib`)](https://github.com/alekmaul/pvsneslib/releases) — Verified `4.3.0` through `4.8.0` release notes (`#213`, `#226`, `#273`, `#282`, `#317`, `#319`, `#330`, `#333`, `#334`, `#341`, `#350`).
- [SGDK Releases (`Stephane-D/SGDK`)](https://github.com/Stephane-D/SGDK/releases) & [SGDK Repository](https://github.com/Stephane-D/sgdk) — Verified `2.00`, `2.10`, and `2.11` features, `rescomp`, XGM2, and MIT/GPLv3+exception licensing.
- [Super Nintendo / Famicom Architecture — Rodrigo Copetti](https://www.copetti.org/writings/consoles/super-nintendo/) — Ricoh 5A22, S-PPU1/2, Mode 7, HDMA, SPC700/S-DSP, and enhancement-chip architecture.
- [Mega Drive / Genesis Architecture — Rodrigo Copetti](https://www.copetti.org/writings/consoles/mega-drive-genesis/) — Motorola 68000, Z80 bus sharing, YM7101 VDP, YM2612 FM + SN76489 PSG architecture.
