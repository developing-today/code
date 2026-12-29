# Butano: Modern C++ Game Boy Advance (GBA) Homebrew Engine — Zero-Heap ETL Pools, RAII Hardware Handles, ARM/THUMB Bus Split, and mGBA/FPGA Lessons for ROC Arcade (2026)

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1`)
**Related Issues:** `#20785`, `#28437`
**Scope:** [`Butano`](https://github.com/gvaliente/butano) (`© 2020–2026` Gustavo Valiente, zlib license) architecture, zero-heap / zero-exception / zero-RTTI C++ engine design over `ETL` and `CTTI`, GBA hardware memory-bus constraints (`ARM7TDMI` 16.78 MHz, 32-bit `IWRAM` vs. 16-bit `EWRAM`/ROM), `devkitARM` vs. `Wonderful Toolchain` permissive licensing, multi-backend audio (`Maxmod`, `Apex Audio System`, `GBT Player`, `advgm`), MiSTer FPGA vs. mGBA hardware accuracy lessons, and concrete design takeaways for ROC Arcade (`#28437`).

## 1. Executive Summary

[`Butano`](https://github.com/gvaliente/butano) is the flagship modern C++ high-level game engine for Nintendo's **Game Boy Advance (GBA)**, actively maintained through December 2026 under the permissive **zlib license**. Unlike low-level C register-banging kits (`libtonc`, `GBDK-2020`, `PVSnesLib`), Butano wraps the GBA's tight hardware limits (`16.78 MHz` ARM7TDMI, `32 KB` fast IWRAM, `256 KB` EWRAM, `96 KB` VRAM, `128` OAM sprites) behind expressive **RAII and shared-ownership handles**—allowing developers to spawn sprites, scrolling/affine backgrounds, text, and raster effects in a single line of C++ while strictly banning **heap allocations, C++ exceptions, and RTTI** ([Butano GitHub](https://github.com/gvaliente/butano)).

Butano ships with the complete source code and Creative Commons assets of two full showcase games—**Butano Fighter** and **Varooom 3D** (a 60 FPS 3D racer running on a 16.78 MHz CPU without a 3D GPU)—and powers active 2025–2026 community releases such as _TGMA_ (_Tetris: The Grandmaster 1 & 2_ for GBA) and _SEPTEM_ (December 2026) ([SEPTEM Credits](https://sarasol.itch.io/septem)). For ROC Arcade (`#28437`), Butano demonstrates how high-level declarative ergonomics and zero-allocation deterministic memory discipline are not opposites: fixed-capacity `ETL` pools, explicit bus placement (`IWRAM` vs. `EWRAM`/ROM), and permissive end-to-end toolchain licensing (`zlib`/`MIT`/`ISC` with `Wonderful Toolchain`) provide a direct blueprint for ROC Arcade's host runtime and cartridge contracts.

## 2. Game Boy Advance Hardware Baseline & Bus Architecture

Every architectural choice in Butano stems directly from the GBA's asymmetric memory-bus topology ([Tonc GBA Hardware](https://www.coranac.com/tonc/text/hardware.htm); [Copetti GBA Analysis](https://www.copetti.org/writings/consoles/game-boy-advance/); [Game Boy Advance Specs](https://en.wikipedia.org/wiki/Game_Boy_Advance)):

| Region                | Address Range             | Size             | Bus Width      | Architectural Role & Code Placement Rule                                                                                          |
| :-------------------- | :------------------------ | :--------------- | :------------- | :-------------------------------------------------------------------------------------------------------------------------------- |
| **System ROM (BIOS)** | `0000:0000h`–`0000:3FFFh` | `16 KB`          | `32-bit`       | Execute-only BIOS routines (decompression, math, interrupts).                                                                     |
| **EWRAM**             | `0200:0000h`–`0203:FFFFh` | `256 KB`         | `16-bit`       | External work RAM & multiboot target; prefer `16-bit` **THUMB** code and bulk game state.                                         |
| **IWRAM**             | `0300:0000h`–`0300:7FFFh` | `32 KB`          | `32-bit`       | On-SoC zero-wait-state RAM; place hot **ARM** `32-bit` inner loops (audio mixing, software 3D, rasterizers) and stack here.       |
| **IO / PAL / OAM**    | `0400:0000h`–`0700:03FFh` | `1 KB` each      | `16/16/32-bit` | Memory-mapped hardware registers, `256` BG + `256` sprite 15-bit color palettes, and `128` sprite entries (`32` affine matrices). |
| **VRAM**              | `0600:0000h`–`0601:7FFFh` | `96 KB`          | `16-bit`       | `64 KB` tilemap/bitmap backgrounds + `32 KB` sprite tiles (`240×160` 3:2 TFT LCD at `59.7275 Hz`, 15-bit `32,768` colors).        |
| **Game Pak ROM**      | `0800:0000h`+             | Up to `32 MB`    | `16-bit`       | Main code & immutable assets; `16-bit` bus makes **THUMB** code significantly faster than `32-bit` ARM instructions.              |
| **Cart RAM**          | `0E00:0000h`+             | ~`64 KB` typical | `8-bit`        | Save storage (`SRAM`, Flash ROM, or EEPROM).                                                                                      |

The GBA's `16.7772 MHz` **ARM7TDMI** lacks a hardware floating-point unit (FPU) and hardware 3D rasterizer, provides `4` tilemap background layers (up to `2` affine rotate/scale/shear layers) plus `3` bitmap modes, `14` hardware interrupts, a `512 kbit/s` 4-player Game Link Cable, and `6` audio channels (`4` legacy Game Boy DMG tone/noise generators plus `2` stereo 8-bit **DirectSound** DAC channels mixed in software by the CPU/DMA).

## 3. Butano Engine Architecture & Composed Ecosystem

Rather than reinventing low-level GBA drivers from scratch, Butano composes battle-tested, permissively licensed GBA libraries beneath a cohesive zero-allocation C++ API ([Butano GitHub](https://github.com/gvaliente/butano); [SEPTEM License Notice](https://sarasol.itch.io/septem)):

- **Zero-Heap, Zero-Exception, Zero-RTTI Core:** Butano provides a custom standard library backed by **ETL (Embedded Template Library, MIT)** for fixed-capacity pool containers (`bn::vector`, `bn::pool`, etc.) and **CTTI (MIT)** for compile-time unique type IDs without RTTI. Every sprite, background, palette, and affine matrix is managed via RAII / shared-ownership handles whose backing slots live in static pools—eliminating fragmentation and GC/allocator pauses on a `288 KB` total RAM machine.
- **Hardware Abstraction & Math Stack:** Delegates register access and ABI intrinsics to `Tonclib` (`libtonc`, MIT), `Universal GBA Library` (`UGBA`, MIT), `agbabi` (zlib), and `stdgba` (zlib); fast fixed-point math to `gba-modern` (MIT) and `UGBA`; fast decompression to `Cult-of-GBA BIOS` (MIT); formatting to `posprintf` (public domain); stateless RNG to `whisky`; and line clipping to `scivision` Cohen–Sutherland (MIT).
- **Pluggable Audio & Multiplayer:** Supports four audio engines—`Maxmod` (ISC), `Apex Audio System`, `GBT Player` (MIT), and `advgm`—plus 4-player link-cable networking via `gba-link-connection` (MIT).
- **Integrated Asset Pipeline & Diagnostics:** Ships build-time asset converters for sprites, tilemaps, fonts, and audio, alongside runtime asserts, emulator logging (mGBA), and built-in CPU/VBlank code profiling.
- **Dual Toolchain Support (`devkitARM` vs. `Wonderful Toolchain`):** Builds on Windows, macOS, and Unix-like hosts via either `devkitARM` (MPL-2.0 start-up code) or **Wonderful Toolchain** (zlib start-up code) ([SEPTEM Credits](https://sarasol.itch.io/septem)). Choosing Wonderful Toolchain yields a **100% permissive (`zlib`/`MIT`/`ISC`/public domain)** binary license tree with zero copyleft obligations.

## 4. Comparison Across Retro Console Homebrew SDKs (2026)

| SDK / Engine                                                                                                                                                                     | Target Hardware                            | Language & Memory Model                                      | License Hygiene                                                 | Key Takeaway for ROC Arcade                                                    |
| :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------- | :----------------------------------------------------------- | :-------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| **Butano** (`2020–2026`)                                                                                                                                                         | GBA (`ARM7TDMI` `16.78 MHz`, `288 KB` RAM) | Modern C++ (RAII, zero-heap `ETL` pools, no exceptions/RTTI) | `zlib` (+ `MIT`/`ISC` libs; `zlib` Wonderful Toolchain startup) | High-level RAII ergonomics and strict static-pool determinism coexist cleanly. |
| **[GBDK-2020](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)**                                                                                             | Game Boy / GBC (`SM83`)                    | C (`SDCC`) / ASM (`RGBDS`)                                   | Permissive / mixed                                              | Extreme bank-switching & tile-budget discipline.                               |
| **[PVSnesLib / SGDK](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)** | SNES / Mega Drive                          | C + ASM (`rescomp`, VDP/HDMA pipelines)                      | MIT (SGDK)                                                      | Strict VBlank DMA budgeting and build-time asset compilation.                  |
| **[libdragon / RDK](./libdragon-to-reality-development-kit-rdk-rdpq-rsp-opus-tiny3d-and-ares-homebrew-mode-for-roc-arcade-2026.md)**                                             | Nintendo 64 (`VR4300` + RSP/RDP)           | C/C++ (`rdpq`, `tiny3d`, Opus)                               | Unlicense / public domain                                       | Microcode coprocessor pipelines and `ares` homebrew-mode verification.         |
| **[KallistiOS](./kallistios-222-kos-chain-gcc15-sh4der-pvr-and-dreamcast-rs-archival-2025-2026-sh4-powervr2-dma-and-retro-sdk-lessons-for-roc-arcade-2026.md)**                  | Dreamcast (`SH-4` + PowerVR2)              | C/C++ (`GCC 15`, DMA tile-accelerator)                       | KOS / BSD-like                                                  | Modern compiler modernization (`kos-chain`) on legacy silicon.                 |

## 5. Failure Modes, Hardware Accuracy & Web/Wasm Packaging

1. **Emulator vs. Real-Hardware / FPGA Timing Divergence:** In _TGMA_ (_Tetris: The Grandmaster 1 & 2_ for GBA), the developer documented an audio assert in Butano that **only triggered on MiSTer FPGA** and not in standard software emulators, requiring a Butano upgrade to resolve ([GBAtemp TGMA Thread](https://gbatemp.net/threads/tgma-tetris-the-grandmaster-1-and-2-for-gba.668851/)). Software emulators alone cannot guarantee cycle-exact interrupt/DMA timing—pairing **mGBA 0.11.0**'s Lua/GDB test harness (see [mGBA 0.10.5–0.11](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)) with real hardware or cycle-accurate FPGA validation remains essential.
2. **Pool Exhaustion & IWRAM Overflow:** Because Butano eliminates dynamic heap allocation, exceeding fixed pool capacities (sprites, OAM affine matrices, VRAM tiles, or `32 KB` IWRAM stack/code budgets) trips runtime asserts rather than silently paging. Developers must explicitly budget pool sizes per scene and profile VBlank/CPU load continuously.
3. **Browser / Wasm Distribution Constraints:** Running GBA ROMs in browser WebAssembly emulators requires `window.crossOriginIsolated === true` and `SharedArrayBuffer` (`256 MB` shared `WebAssembly.Memory`), and source-only Butano projects (`Varooom 3D`, `Butano Fighter`) cannot be compiled inside the browser without an AOT `devkitARM` or `Wonderful Toolchain` build pipeline ([CRT Play June 2026](https://www.crtplay.com/blog/gba-emulator)).

## 6. Architectural Lessons for ROC Arcade (`#28437`)

1. **Zero-Heap Handle Pools for Deterministic 60 Hz Frames:** Butano's `ETL`-backed RAII handles prove that ergonomic, high-level game APIs need zero runtime `malloc`/`free` calls. ROC Arcade's host runtime can expose declarative sprite/layer/audio handles backed by fixed-capacity arenas, guaranteeing zero allocator jitter within the [Arcade Input-to-Photon Latency Budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md).
2. **Hot-Path vs. Bulk-Memory Discipline (`IWRAM` vs. `EWRAM`):** The GBA's `32-bit IWRAM` (`32 KB`) vs. `16-bit EWRAM`/ROM split directly mirrors modern L1/L2 cache-residency discipline: keep per-frame inner loops (audio mixing, collision, fixed-point transforms) compact and cache-resident while streaming bulk assets from read-only memory.
3. **Automated Emulator + Hardware CI Harnesses:** Combine mGBA's `savestate-in-PNG` and Lua/GDB stub (see [mGBA Savestate-in-PNG & Lua/GDB Harness](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)) with deterministic input-replay tests so timing regressions are caught automatically before shipping cartridge builds.
4. **End-to-End Permissive Toolchain Provenance:** Unlike retro SDKs with copyleft or unclear assembly provenance, Butano + Wonderful Toolchain achieves a clean `zlib`/`MIT`/`ISC` dependency graph—matching ROC Arcade's clean-room distribution goals.

## 7. Related Catalog Entries

- [mGBA 0.10.5–0.11 (2025–2026): GBA/GB Accuracy, Savestate-in-PNG, Lua Scripting & GDB Stub](./mgba-0105-to-011-2025-2026-gba-gb-accuracy-savestate-in-png-lua-scripting-gdb-stub-and-bus-factor-lessons-2026.md)
- [mGBA Savestate-in-PNG and Lua/GDB Harness for ROC Arcade Cartridge Testing (2026)](./mgba-savestate-in-png-and-lua-gdb-harness-for-roc-arcade-cartridge-testing-2026.md)
- [GBDK-2020 4.4, SDCC, RGBDS, and GB Studio Homebrew Toolchains (2026)](./gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md)
- [SNES PVSnesLib 4.8.0 and Sega Mega Drive SGDK 2.11 (2025–2026): 16-Bit PPU, Mode 7/HDMA & VDP DMA](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
- [libdragon to Reality Development Kit (RDK): `rdpq`, RSP, Opus, `tiny3d` & `ares` Homebrew Mode](./libdragon-to-reality-development-kit-rdk-rdpq-rsp-opus-tiny3d-and-ares-homebrew-mode-for-roc-arcade-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 8. Primary Sources

- [Butano GitHub Repository (`GValiente/butano`)](https://github.com/gvaliente/butano)
- [Tonc: GBA Hardware & Memory Sections Reference](https://www.coranac.com/tonc/text/hardware.htm)
- [Rodrigo Copetti: Game Boy Advance Architecture — A Practical Analysis](https://www.copetti.org/writings/consoles/game-boy-advance/)
- [Game Boy Advance Technical Specifications — Wikipedia](https://en.wikipedia.org/wiki/Game_Boy_Advance)
- [SEPTEM (SaraSol Games, Dec 20, 2026) — Butano & Wonderful Toolchain License Breakdown](https://sarasol.itch.io/septem)
- [GBAtemp: _TGMA — Tetris: The Grandmaster 1 & 2 for GBA_ (Butano MiSTer FPGA Audio Assert Note)](https://gbatemp.net/threads/tgma-tetris-the-grandmaster-1-and-2-for-gba.668851/)
- [CRT Play (June 23, 2026): _How We Put a GBA in Your Browser: 256MB SharedArrayBuffer and the Limits of WebAssembly_](https://www.crtplay.com/blog/gba-emulator)
