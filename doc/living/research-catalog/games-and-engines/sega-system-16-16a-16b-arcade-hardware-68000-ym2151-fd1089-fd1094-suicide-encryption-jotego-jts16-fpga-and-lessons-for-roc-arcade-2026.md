# Sega System 16 (`16A` / `16B`) Arcade Hardware: `68000` + `YM2151`, `FD1089`/`FD1094` Suicide Encryption, Jotego `JTS16` FPGA, and Lessons for ROC Arcade (`#28437`)

- **Category:** Games & Engines (`doc/living/research-catalog/games-and-engines/`)
- **Status:** Living research brief (December 2026)
- **Primary References:**
  - [Arcade Hacker — Deconstructing Sega's System 16 Security (Part 1)](http://arcadehacker.blogspot.com/2019/10/deconstructing-sega-system16-security-part1.html) — Hardware specs across Pre-System 16, System 16A, System 16B, and System 18, plus Hitachi FD1089/FD1094 security module analysis
  - [Jotego `jotego/jts16` FPGA Core (GitHub)](https://github.com/jotego/jts16) — Cycle-measured System 16A/16B Verilog core for MiSTer/MiST (`60.042 Hz` VSync, `25.1748 MHz` video crystal, `6.2937 MHz` pixel clock, BRAM/LE budgets)
  - [Sega Arcade Hardware Overview (`syltefar.com`, Apr 2026)](https://syltefar.com/entry/?id=18024) & [SYSTEM 16 Reference (`NamuWiki`, Dec 2026)](https://en.namu.wiki/w/SYSTEM%2016)
- **Related Catalog Articles:**
  - [Neo Geo MVS/AES & Capcom CPS-1/CPS-2 Arcade Hardware Architecture](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [Neo Geo Fix Layer & CPS Sprite Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)
  - [SNES `PVSnesLib` & Sega Mega Drive `SGDK` 2.11: 16-Bit PPU/VDP DMA & Asset Pipeline Lessons](./snes-pvsneslib-480-and-sega-mega-drive-sgdk-211-2025-2026-16bit-ppu-mode7-hdma-vdp-dma-lag-frame-isr-and-asset-pipeline-lessons-for-roc-arcade-2026.md)
  - [Sega Model 2, Model 3 & NAOMI 3D Arcade Hardware](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
  - [MAME `0.285`–`0.289` & FBNeo/Fightcade 2026 Preservation & Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 1. Executive Summary

Introduced in 1985–1986 (`System 16A`) and refined in 1986–1987 (`System 16B`), **Sega System 16** established the canonical late-1980s 16-bit arcade template — pairing a `10 MHz` **Motorola 68000** main CPU, a dedicated **Zilog Z80** sound coprocessor driving a **Yamaha `YM2151` (OPM)** 8-channel FM synthesizer + NEC ADPCM speech/SFX, dual scrolling tilemaps plus a fixed text plane, and up to **128 variable-size hardware sprites** with shadow/highlight translucency and (`16B`) hardware sprite scaling. It powered classics including *Shinobi*, *Golden Axe*, *Altered Beast*, *Fantasy Zone*, *Wonder Boy III: Monster Lair*, and Sega's arcade *Tetris*, directly inspired the **Sega Mega Drive / Genesis** home console, and pioneered the **separable motherboard + swappable ROM board** architecture later adopted by Capcom CPS, SNK Neo Geo MVS, and Taito F3.

At the same time, System 16 became a landmark case study in **hardware preservation risk** due to Sega's **Hitachi `FD1089` / `FD1094` battery-backed encrypted 68000 CPU modules** ("suicide batteries"): when the internal lithium battery dies, the volatile decryption key RAM wipes and the PCB bricks permanently until converted to decrypted ROMs + a standard `10 MHz` 68000 or re-keyed.

For **`developing-today/code` and the ROC Arcade Catalog (`#28437`)**, System 16 offers three concrete design models: (1) a crisp `320×224` 60 Hz 2D layer stack (2 parallax tilemaps + 1 HUD/text plane + 128 scaled sprites + 25% shadow/highlight attenuation) that maps cleanly onto a deterministic Roc host ABI; (2) explicit separation of reusable host/motherboard runtime from swappable game cartridge/ROM bundles; and (3) zero-DRM, self-contained cartridge packaging so games never suffer hardware-key rot.

## 2. Hardware Architecture: `System 16A` vs. `System 16B` vs. `Mega Drive`

| Subsystem | Sega `System 16A` (1985–1986) | Sega `System 16B` (1986–1987) | Sega Mega Drive / Genesis (1988) |
| :--- | :--- | :--- | :--- |
| **Main CPU** | Motorola `68000` (or Hitachi `FD1089`/`FD1094` encrypted 68000) @ `10 MHz` | Same (`10 MHz` `68000` / `FD1089` / `FD1094`), optional `i8751` protection MCU | Motorola `68000` @ `7.67 MHz` (NTSC) / `7.61 MHz` (PAL) |
| **Main RAM** | `16 KB` + `2 KB` (`512 KB` typical main ROM ceiling) | `16 KB` main RAM (`2 KB` object, `4 KB` palette, `4 KB` char, `32 KB` scroll RAM) | `64 KB` main RAM + `64 KB` VRAM |
| **Sound CPU** | NEC `uPD780C-1` (Z80 clone) @ `4 MHz` | Zilog `Z80` @ `5 MHz` (or NEC `MC-8123` encrypted Z80) | Zilog `Z80` @ `3.58 MHz` (`8 KB` sound RAM) |
| **Audio Chips** | Yamaha `YM2151` OPM @ `4 MHz` (8-ch FM) + NEC `uPD7751` @ `6 MHz` (3-ch 8-bit ADPCM) | Yamaha `YM2151` OPM @ `4 MHz` + NEC `uPD7759` @ `640 kHz` (8-ch 9-bit ADPCM, `8 kHz`, up to `128 KB` / 256 samples) | Yamaha `YM2612` (6-ch FM + 1 DAC) + TI `SN76489` PSG |
| **Video Resolution & Timing** | `320×224` progressive; `6.2937 MHz` pixel clock; `15.734 kHz` HSync; `~60.042 Hz` VSync (`262` lines, `38`-line / `2.427 ms` VBlank) | Same (`25.1748 MHz` video crystal; `12.5874 MHz` sprite line-buffer render clock) | `320×224` or `256×224` @ `59.92 Hz` (NTSC) |
| **Tilemaps & Text** | 2 scrolling `8×8` tile layers (row/col scroll) + 1 fixed text layer | `315-5197` tilemap generator (2 scrolling + 2 windowed layers, `8×8` tiles, 8 colors/tile) + text layer | 2 scrolling tile planes + 1 window plane (`8×8` tiles) |
| **Sprites & Scaling** | Variable-size sprites (`16` colors/sprite, up to `128` on screen), shadow/highlight | `315-5196` / `315-5213` sprite chipset + `315-5248`/`315-5250` math chips: **hardware sprite scaling/zooming** + shadow/highlight | Up to `80` sprites (max `20`/scanline, `32×32` max), no hardware scaling |
| **Color & Shadow** | `2,048`–`4,096` unique colors on screen (up to `6,144` with shadow/highlight) | Same (`32,768` base RGB + shadow/highlight; `JTS16` models palette `3F` shadow at ~25% attenuation) | `61` simultaneous colors from `512`-color palette (`9`-bit RGB) |
| **Board Modularity** | Integrated main/game PCB | **Separable motherboard + swappable ROM board** (`171-5358` etc.) | Cartridge slot |

*(Sources: [Arcade Hacker Part 1](http://arcadehacker.blogspot.com/2019/10/deconstructing-sega-system16-security-part1.html); [Jotego `jts16`](https://github.com/jotego/jts16); [NamuWiki SYSTEM 16](https://en.namu.wiki/w/SYSTEM%2016); [Sega Mega Drive Reference](https://sonicfamily.fandom.com/wiki/Sega_Mega_Drive).)*

### 2.1 Why System 16B's Separable ROM Board Changed Arcade Engineering

Prior to System 16B, most arcade operators had to replace an entire PCB when rotating cabinets. System 16B split the hardware into a **reusable motherboard** (CPU, RAM, video/audio ASICs, I/O) and a **swappable ROM daughterboard**, dramatically reducing operator conversion costs ([NamuWiki SYSTEM 16](https://en.namu.wiki/w/SYSTEM%2016)). Capcom (CPS-1/2), SNK (Neo Geo MVS), Taito (F3), and Konami (GX) all adopted variations of this motherboard/cartridge split. System 18 (1989) later added the Mega Drive's `YM7101` VDP alongside the System 16B chipset plus dual `YM3438` FM and `RF5C68` PCM audio.

## 3. Anti-Piracy, `FD1089`/`FD1094` Suicide Batteries & Preservation

To combat rampant 1980s arcade bootlegging, Sega partnered with Hitachi to build epoxy-potted, battery-backed encrypted `68000` modules (**`FD1089`** and **`FD1094`**) as well as encrypted Z80 modules (**`MC-8123`**) and `i8751` protection MCUs ([Arcade Hacker Part 1](http://arcadehacker.blogspot.com/2019/10/deconstructing-sega-system16-security-part1.html)).

- **Failure Mode ("Suicide Battery"):** Each `FD1089`/`FD1094` module stores a game-specific 8 KB decryption key table in battery-backed SRAM inside the CPU package. Every instruction fetch is decrypted on the fly depending on opcode/address state. Once the internal battery depletes (typically after 10–25 years), the key table zeroes out and the board permanently fails to boot.
- **Preservation & Recovery:** Community reverse-engineering (MAME team, Chris Hardy, Eduardo Cruz / Arcade Hacker, and System 16B Multi-ROM kits) recovered decryption tables for nearly the entire System 16 library, allowing dead boards to be revived by replacing the `FD1089`/`FD1094` module with a standard `10 MHz` Motorola `68000` and burning decrypted EPROMs (or installing a System 16B Multi ROM board) ([Arcade-Projects System 16B Multi](https://www.arcade-projects.com/threads/sega-system-16b-multi-sales-installation-and-support.19865/)).
- **Emulation & FPGA Note:** In Jotego's `JTS16` FPGA core, encrypted ROM sets do not function if the core is compiled with the lightweight `J68` 68000 CPU module; full decryption/compatibility requires the complete 68000 soft-core path ([`jotego/jts16`](https://github.com/jotego/jts16)).

## 4. FPGA Cycle-Accuracy & Hardware Timing (`Jotego JTS16`)

Jose Tejada's GPLv3 **`JTS16`** Verilog core (`jts16` for 16A, `jts16b` for 16B + `i8751`) provides exact PCB-measured reference timings from a real System 16B (`171-5358`) board ([`jotego/jts16`](https://github.com/jotego/jts16)):

- **Measured Video Clocks:** Master video crystal `25.1748 MHz`, sprite line-buffer render clock `12.5874 MHz`, pixel clock `6.2937 MHz`, `400` pixels/line (`63.555 us`, `15.734 kHz` HSync), `262` lines/frame (`60.042 Hz` VSync), and `38`-line (`2.427 ms`) VBlank window.
- **FPGA Resource Footprint:** `jts16` (16A) uses `22,149` logic elements and `374,458` BRAM bits; `jts16b` (16B + `i8751`) uses `23,073` logic elements and `364,218` BRAM bits — fitting comfortably on MiSTer (Cyclone V) while pushing older MiST/SiDi (`24,624` LEs) to timing closure limits.
- **Non-Standard Cabinet I/O:** Several System 16 titles use specialized inputs beyond 8-way joystick + buttons (e.g., *SDI* 2-axis trackball, *Passing Shot* 4-player, *Major League* 3-axis analog, *Dump Matsumoto* via `i8751`, *Ace Attack* via `CXD1095`), plus an `8255` PPI handling sound latch (`PA`), coin lock (`PB3–0`), display enable (`PB4`), screen flip (`PB7`), and amplifier mute (`PC0`).

## 5. Concrete Lessons for ROC Arcade (`#28437`) & `doc/roc-arcade-program/`

1. **System 16B as a "Tier-2 16-Bit" ROC Arcade Fantasy Profile:** Alongside our [Neo Geo Fix Layer & CPS Sprite Budget](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md) contracts, System 16B defines an ideal deterministic 2D arcade contract: `320×224` @ `60 Hz`, 2 scrolling parallax tilemaps + 1 fixed HUD/text layer + 128 scaled sprites + 1-bit shadow/highlight attenuation (25% darkening), with zero framebuffer overdraw surprises because the sprite line buffer enforces deterministic scanline budgets.
2. **Host-vs.-Cartridge Boundary Mirrors System 16B's Motherboard/ROM Split:** Just as System 16B separated a shared motherboard from swappable ROM boards, ROC Arcade should keep the host runtime (clock, audio mixer, input latch, sprite/tile renderer) strictly invariant across games while packaging each Roc game as a pure, self-contained cartridge bundle with explicit I/O capability declarations (standard 8-way + buttons vs. trackball/analog/4-player, modeled after `JTS16`'s special-input manifest).
3. **Zero-DRM Cartridge Preservation Guarantee:** The `FD1089`/`FD1094` suicide-battery saga is a permanent warning against tying executable game assets to volatile hardware keys or online license checks. Every ROC Arcade cartridge in `#28437` should ship as deterministic, content-addressed, unencrypted assets (verified via BLAKE3/SHA-256) so any title remains playable decades from now.
4. **Explicit `8255`-Style Sound-Latch & Mute/Flip Signals:** System 16's clean separation between main game logic (`68000`) and audio playback (`Z80` + `YM2151` + `uPD7759` driven through an `8255` command latch with hardware `MUTE` and `FLIP` bits) translates directly into a clean Roc-to-host command ring buffer for audio triggers, cocktail-cabinet screen flip, and attract-mode mute.
