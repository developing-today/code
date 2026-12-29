# NEC PC Engine / TurboGrafx-16 (`HuC6280`, `HuC6270` VDC, `HuC6260` VCE) and `PCEAS`/`PCEStudio`: 8/16-Bit Hybrid Architecture, MPR Banking, Wavetable PSG, and Lessons for ROC Arcade

- **Status:** Active Reference (`research-library-lane1`, batch `b150`)
- **Last Verified:** 2026-12-28
- **Related Issues:** `#20785`, `#28437`
- **Sibling References:**
  - [LLVM-MOS Modern C/C++23 for 6502 and NES Homebrew Toolchains](./llvm-mos-modern-c-cpp23-6502-and-nes-homebrew-toolchains-2026.md)
  - [NES NMI Dirty-Flag and 9-Byte Entity-Table Patterns for ROC Arcade Starter](./nes-nmi-dirty-flag-and-9byte-entity-table-patterns-for-roc-arcade-starter.md)
  - [Neo Geo MVS/AES & Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [Neo Geo Fix-Layer and CPS Sprite-Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
  - [ares v144 to v148: SDL3 Default, CHD, C++20, parallel-RDP, and Windows ARM64 Preservation](./ares-v144-to-v148-2025-2026-refresh-sdl3-default-chd-cpp20-parallel-rdp-and-windows-arm64-preservation-2026.md)
  - [Jotego JTCORES, JTFRAME, SuperStation One, and Analogue Pocket openFPGA Arcade](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)

## 1. Executive Summary

Released in Japan on October 30, 1987 (and in North America as the TurboGrafx-16 on August 29, 1989), the **NEC / Hudson Soft PC Engine** pioneered a remarkably clean "8-bit CPU + 16-bit graphics" split that bridged the NES/6502 era and the 16-bit SNES/Mega Drive generation ([Rodrigo Copetti](https://www.copetti.org/writings/consoles/pc-engine/)). Rather than pairing a complex 16-bit CPU with a rigid PPU, Hudson Soft paired a **7.16 MHz 65C02-derived CPU (`HuC6280`)** with a built-in **21-bit Memory Mapping Unit (MMU)**, **hardware block-transfer instructions**, a **6-channel stereo wavetable PSG**, and a decoupled two-chip 16-bit video pipeline (**`HuC6270` VDC** + **`HuC6260` VCE**).

For the **ROC Arcade Catalog (`#28437`)**, the PC Engine's architecture and modern browser/Wasm homebrew tooling (such as `PCEAS 3.23` and [`PCEStudio`](https://github.com/terracide303/PCEStudio-public)) highlight five high-leverage design patterns:

1. **Decoupled Geometry/Scanline Generator (VDC) vs. Color Encoder (VCE):** Separating tile/sprite rasterization (`HuC6270`) from palette/DAC encoding (`HuC6260`) lets the SuperGrafx scale to dual background planes by simply adding a second VDC and a priority combiner (`HuC6202`), without redesigning the color pipeline.
2. **Unified 64 KB Word-Addressed VRAM + SATB DMA:** Unlike split OAM/tile/nametable banks, the VDC stores background maps, tiles, and the Sprite Attribute Table in one 64 KB linear VRAM pool and transfers the 64-entry Sprite Attribute Table Buffer (SATB) via hardware DMA.
3. **Zero-Loop Block Transfers & Direct Port Opcodes (`TII`/`TIA`/`ST0`–`ST2`):** Dedicated CPU block-transfer opcodes move tile/palette data into the VDC at hardware speed while keeping main RAM to just **8 KB**.
4. **Compact 32-Step 5-Bit Stereo Wavetable PSG:** Six channels with 32-byte programmable waveforms, 4-bit L/R stereo panning, and optional CPU-driven 5-bit/10-bit PCM deliver rich arcade audio with a tiny memory footprint—an ideal reference for ROC Arcade's built-in synth contract.
5. **Live Chip-Memory Inspection & Wasm Assembler Studios (`PCEStudio`):** Pairing a 60 Hz `init()`/`frame(t, f)` loop with live VRAM, palette, SATB, scanline, and audio inspectors lowers the barrier to writing constrained arcade cartridges.

## 2. Hardware Architecture Deep Dive

Verified from Rodrigo Copetti's [PC Engine / TurboGrafx-16 Architecture](https://www.copetti.org/writings/consoles/pc-engine/), [HuC6280 CPU analysis](https://blink.copetti.org/writings/consoles/pc-engine/cpu/), [8bitworkshop PCE Docs](https://8bitworkshop.com/docs/platforms/pce/index.html), and [Hudson Soft HuC6270 Reference](https://en.wikipedia.org/wiki/Hudson_Soft_HuC6270):

| Subsystem                                    | PC Engine / TurboGrafx-16 Specification                                                                                                                                      | Architectural Notes                                                                                                                                                                                         |
| :------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**                                 | Hudson Soft `HuC6280` (65C02-derived, 8-bit) @ `7.16 MHz` (or `1.79 MHz` slow mode)                                                                                          | Adds built-in 21-bit MMU (`MPR0`–`MPR7` via `TAM`/`TMA`), block-transfer opcodes (`TII`, `TDD`, `TIN`, `TIA`, `TAI`), direct VDC port writes (`ST0`/`ST1`/`ST2`), interrupt controller, and countdown timer |
| **Memory Map & RAM**                         | **8 KB** main Work RAM; **64 KB** 16-bit word-addressed VRAM; 8×8 KB bankable MMU windows (`A13`–`A15` select MPR -> 21-bit physical address)                                | Up to 1 MB HuCard ROM without a mapper (up to 2.5 MB with mapper, e.g., _Street Fighter II_); optional CD-ROM² / Super System Card / Arcade Card RAM expansions                                             |
| **Video Display Controller (`HuC6270` VDC)** | **1 scrolling BG plane** (`256×256` to `1024×512` px of 8×8 4bpp tiles) + **64 sprites** (`16×16`, `16×32`, `16×64`, `32×16`, `32×32`, `32×64`), max **16 sprites/scanline** | Hardware VRAM-to-VRAM and VRAM-to-SATB DMA; configurable scanline/raster interrupt (for parallax splits), sprite-overflow interrupt, and sprite-0 collision interrupt                                       |
| **Video Color Encoder (`HuC6260` VCE)**      | **512-color** RGB333 master palette (`32 × 16-color` palettes: 16 BG + 16 sprite; up to **482** simultaneous colors); resolutions `256×224` up to `512×240`                  | Receives 9-bit color indices from VDC and drives analog DAC; palette writes must occur during VBlank to avoid visible display "snow"                                                                        |
| **Audio (`HuC6280` PSG)**                    | **6 channels** (programmable 32-step × 5-bit wavetable RAM, stereo 4-bit L/R panning, noise on ch5–6, LFO modulation) + optional CPU-driven 5-bit (or paired 10-bit) PCM     | Integrated directly on the CPU die; CD-ROM² adds Redbook CD-DA + ADPCM channel                                                                                                                              |
| **Arcade & Enhanced Variants**               | Used in arcade hardware (_Alien Crush_, _Blazing Lazers_) and the **SuperGrafx** (`2× HuC6270` VDCs + `HuC6202` VPC priority combiner)                                       | Demonstrates composable multi-plane scaling by duplicating the VDC block                                                                                                                                    |

### 2.1 Single-Background-Plane Constraints & Raster-Split Craft

Because the base PC Engine has **only one hardware background layer** (unlike the Mega Drive's two planes or SNES's up to four), developers relied heavily on the `HuC6270`'s **scanline (raster) interrupt** to reprogram X/Y scroll registers mid-frame for multi-layer horizontal parallax, and on its generous **32×16-color palette bank** (up to 482 on-screen colors—vastly exceeding the Mega Drive's 64-color limit) to achieve rich arcade shading.

## 3. Modern Homebrew Toolchains & Browser Studios

- **`HuC` (C) & `PCEAS` (`3.23`, MagicKit / Ulrich Hecht Simplified BSD):** The longstanding C compiler and macro assembler for PC Engine HuCard and CD-ROM² homebrew, alongside `ca65`/`ld65` assembly workflows ([PC Engine Forum, Jan 2025](https://pcengine.proboards.com/thread/1495/started-ca65-ld65)).
- **[`PCEStudio`](https://github.com/terracide303/PCEStudio-public) (GPLv3, inspired by `ppu.toys`):** A browser-based PC Engine development studio that models the `HuC6270` VDC, `HuC6260` VCE, and `HuC6280` PSG accurately while letting authors write 60 Hz Lua "toys" (`init()` and `frame(t, f)`). It bundles **`PCEAS 3.23` compiled to WebAssembly**, renders audio via Mednafen's PSG core + `Blip_Buffer`, and exposes live visual inspectors for VRAM, palettes, sprite tables, registers, scanlines, and audio waveforms—plus scripted gamepad validation. (Note: GPLv3 license due to Mednafen PSG; useful as an architectural/UX reference rather than a direct MIT/Apache dependency.)

## 4. Failure Modes & Hardware Gotchas

1. **VCE Palette "Snow" Outside VBlank:** Writing to the `HuC6260` VCE palette RAM during active scanlines causes visible pixel snow because the VCE shares access between CPU writes and DAC reads.
2. **16-Sprite-Per-Scanline Cutoff:** While `HuC6270` supports large `32×64` sprites, exceeding 16 sprite slivers on a scanline silently drops lower-priority sprites (though the VDC can fire an overflow interrupt so games can rotate SATB priority order).
3. **Mid-Playback Wavetable Clicks:** Updating a PSG channel's 32-step waveform RAM while a note is actively playing (a trick used by _Fire Pro Wrestling 2_ and _Bloody Wolf_) produces audible clicks unless synchronized to waveform boundaries or zero-crossings.
4. **8 KB Work RAM Ceiling:** With only 8 KB of main RAM (versus 64 KB on Mega Drive and 128 KB on SNES), dynamic heap allocation is impossible; all entity tables, map scroll buffers, and audio state must be statically budgeted.

## 5. Concrete Lessons for ROC Arcade Catalog (`#28437`)

| PC Engine Pattern                                     | ROC Arcade Host / Cartridge Contract                                                                                                                                                                                                                  |
| :---------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Decoupled VDC (geometry) + VCE (palette/output)**   | Keep ROC Arcade's logical render list (tilemaps + sprites + palette indices) strictly decoupled from the final color-lookup/CRT/HDR shader pass so palette cycling, fade-outs, and accessibility colorblind palettes require zero game-logic changes. |
| **32-step 5-bit stereo wavetable PSG**                | Add a tiny, deterministic **6-channel stereo wavetable + noise synth** (32-sample waveforms, per-channel L/R pan) to ROC Arcade's built-in audio ABI—providing expressive chiptune/arcade sound without requiring large PCM sample packs.             |
| **Scanline-interrupt parallax & SATB overflow flags** | Expose declarative per-scanline scroll-split bands in the frame command table and surface a debug-HUD sprite-limit overflow indicator (mirroring `HuC6270`'s overflow flag) so cartridge authors spot overdraw immediately.                           |
| **Live Chip-Memory Inspector (`PCEStudio` pattern)**  | Pair ROC Arcade's host shell with an optional toggleable inspector pane showing active tilemap VRAM, palette banks, sprite table entries, and wavetable channels at 60 Hz alongside scripted gamepad replay validation.                               |

## 6. Primary Sources

- [PC Engine / TurboGrafx-16 Architecture — Rodrigo Copetti](https://www.copetti.org/writings/consoles/pc-engine/) & [HuC6280 CPU Chapter](https://blink.copetti.org/writings/consoles/pc-engine/cpu/) — HuC6280 21-bit MMU/MPR banking, HuC6270 VDC, HuC6260 VCE, 6-channel wavetable PSG, and HuCard/CD-ROM² architecture.
- [Hudson Soft HuC6270 — Wikipedia](https://en.wikipedia.org/wiki/Hudson_Soft_HuC6270) — VDC sprite limits, resolutions, and arcade/SuperGrafx usage.
- [PC Engine (TurboGrafx-16) — 8bitworkshop Docs](https://8bitworkshop.com/docs/platforms/pce/index.html) — `TII`/`TDD`/`TIN`/`TIA`/`TAI` block-transfer opcodes, `ST0`/`ST1`/`ST2` VDC opcodes, and 8×8 KB MPR layout.
- [`PCEStudio` GitHub Repository (`terracide303/PCEStudio-public`)](https://github.com/terracide303/PCEStudio-public) — Browser-based PC Engine studio with Wasm `PCEAS 3.23`, 60 Hz Lua `init()`/`frame(t, f)` loop, live chip-memory inspector, and GPLv3 licensing boundary.
