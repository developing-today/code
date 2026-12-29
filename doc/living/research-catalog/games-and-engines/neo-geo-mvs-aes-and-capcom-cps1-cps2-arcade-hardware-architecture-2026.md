# SNK Neo Geo MVS/AES & Capcom CPS-1/CPS-2: Classic 60 Hz Arcade Hardware Architecture (2026)

- **Slug**: `neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b053`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Articles**:
  - [exA-Arcadia & JVS/JAMMA Arcade Hardware Standards (2025-2026)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
  - [JOTEGO jtcores/JTFRAME, SuperStation One & Analogue Pocket openFPGA Arcade (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
  - [MAME 0.285-0.289 & FBNeo/Fightcade (2026): C++20, Lua Plugins & GGPO Netplay](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
  - [Furnace Tracker 0.6.8-0.7 (2025-2026): Multi-System Arcade Sound Chips & VGM](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
  - [Starter: Neo Geo Fix Layer & CPS Sprite-Budget Contracts for ROC Arcade](./neo-geo-fix-layer-and-cps-sprite-budget-contracts-for-roc-arcade.md)

## Executive Summary

The defining "arcade feel" of 1990s 2D fighters, run-and-guns, and beat-'em-ups was not an accident of art direction — it was the direct consequence of three iconic Motorola 68000 + Z80 hardware platforms: **SNK Neo Geo MVS/AES** (1989–2004), **Capcom CPS-1** (1988–1995 hardware production, software through 2000), and **Capcom CPS-2** (debuted September 10, 1993) ([Neo Geo Dev Beginner's Guide](https://www.ajworld.net/neogeodev/beginner/), [CP System (Wikipedia)](https://en.wikipedia.org/wiki/CP_System), [CP System II (Capcom Wiki)](https://capcom.fandom.com/wiki/CP_System_II)).

Each platform solved 60 Hz 2D composition with radically different hardware primitives — Neo Geo abandoned scrolling tilemaps entirely in favor of massive chained **sprites + a static Fix HUD layer**, while CPS-1/CPS-2 paired three hardware-scrolling **tilemap planes** with dense per-scanline sprite engines and dedicated FM/ADPCM/QSound coprocessors.

## Hardware Architecture Comparison (Verified)

| Subsystem                   | SNK Neo Geo MVS / AES                                                           | Capcom CPS-1 (incl. CPS Dash)                                                    | Capcom CPS-2                                 |
| --------------------------- | ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | -------------------------------------------- |
| **Main CPU**                | Motorola 68000                                                                  | Motorola 68000 @ 10/12 MHz                                                       | Encrypted 68000 (DL-1525) @ 16 MHz           |
| **Sound CPU**               | Zilog Z80                                                                       | Zilog Z80 @ 3.579 MHz                                                            | Zilog Z80 @ 8 MHz                            |
| **Sound Chips**             | Yamaha YM2610 + YM3016 DAC                                                      | YM2151 + OKI6295 (CPS Dash: QSound @ 4 MHz + Kabuki Z80)                         | DL-1425 Q1 QSound DSP16A @ 4 MHz             |
| **Video Controller**        | Custom SNK LSPC ("Line Sprite Controller")                                      | 2x CPS Super Chip                                                                | CPS-A / CPS-B @ 16 MHz                       |
| **Resolution & Refresh**    | 320x224 (NTSC) / 320x240 (PAL)                                                  | 384x224 @ **59.6294 Hz**                                                         | 384x224 active (512x262 overscan)            |
| **Sprite Budget**           | **380 displayable sprites**, **96 sprites/scanline**                            | **256 sprites/scanline** (16x16)                                                 | **900 sprites on screen**                    |
| **Background / HUD Layers** | No scrolling tilemaps (backgrounds built from sprites) + **Fix layer**          | **3 hardware tilemaps** (512x512, 1024x1024, 2048x2048)                          | Multi-layer hardware tilemaps + row-scroll   |
| **Color / Palettes**        | 256 palettes x 16 colors (Fix layer restricted to first 16 palettes)            | 16-bit color (12-bit RGB + 4-bit brightness), 4,096 onscreen via 192x16 palettes | 16-bit color (12-bit RGB + 4-bit brightness) |
| **Memory / ROM Ceilings**   | Unbanked cart: 1 MB prog, 128 MB sprite ROM, 128 KB fix, 16 MB ADPCM, 64 KB Z80 | Multi-board ROM carts                                                            | 1,328 KB RAM; max 322 Mbit (40.25 MB) ROM    |

## Architectural Deep-Dive

### 1. SNK Neo Geo MVS / AES: Everything Is a Sprite (Plus the Fix Layer)

- **LSPC Sprite-Only Pipeline**: Rather than allocating silicon to separate scrolling background planes, SNK's **Line Sprite Controller (LSPC)** renders up to **380 sprites** (up to **96 per scanline**) with hardware shrinking/scaling and sprite chaining — allowing developers to assemble parallax backgrounds, giant bosses, and projectiles out of the exact same primitive ([Neo Geo Dev Beginner's Guide](https://www.ajworld.net/neogeodev/beginner/)).
- **Dedicated Fix Layer**: A single non-scrolling 8x8 tile overlay sits permanently above all sprites for scores, timers, credit counters, and health bars, restricted to the **first 16 palettes** (out of 256 total palettes of 16 colors). This hardware-enforced HUD separation guarantees readable UI even under heavy sprite action.
- **Unbanked Cartridge Envelope**: Even before bank-switching, MVS/AES cartridges exposed up to **1 MB program ROM**, **128 MB sprite ROM**, **128 KB fix layer**, **16 MB ADPCM audio**, and **64 KB Z80 music driver** — why Neo Geo fighters carried huge hand-drawn animation frames with zero loading screens.

### 2. Capcom CPS-1 & CPS-2: Layered Tilemaps, 59.63 Hz Timing & Anti-Piracy Lessons

- **CPS-1's Three Tilemaps & Brightness Bits**: CPS-1 combined **3 dedicated tilemap layers** (`512x512`, `1024x1024`, `2048x2048`) with **256 16x16 sprites per scanline** and a clever 16-bit color word (**12-bit RGB + 4-bit per-palette brightness**), letting games execute screen-wide fades, lightning flashes, and shadow palettes without rewriting RGB tables ([CP System (Wikipedia)](https://en.wikipedia.org/wiki/CP_System)). Notice the non-integer refresh rate (**59.6294 Hz**) — a classic timing pitfall for naive 60.00 Hz audio/video sync.
- **CPS-2 Scale & Suicide-Battery Preservation**: Debuting September 10, 1993, CPS-2 scaled CPU clocks (16 MHz encrypted 68000, 8 MHz Z80), sprite capacity (**900 sprites on screen**), and stereo spatial audio (**QSound DSP16A**), while storing decryption keys in battery-backed SRAM ("suicide batteries") ([CP System II (Capcom Wiki)](https://capcom.fandom.com/wiki/CP_System_II)).
- **April 2016 "De-Suicide" Milestone**: In **April 2016**, **Eduardo Cruz, Artemio Urbina, and Ian Court** reverse-engineered CPS-2's security key programming protocol, enabling preservationists to re-flash dead boards cleanly without modifying original hardware or patching ROMs — a landmark case study in why hardware-bound DRM destroys cultural preservation unless open specs exist.

## Design Trade-Offs & Relevance to `developing-today/code` (ROC Arcade `#28437`)

1. **Dedicated HUD ("Fix") Layer Contract**: Exposing an explicit top-most fixed HUD layer in the ROC Arcade renderer (mirroring Neo Geo's Fix layer) keeps score/timer/credit chrome crisp, resolution-independent, and decoupled from camera scrolling or sprite sorting.
2. **Unified Sprite/Tile Budget Telemetry**: Enforcing explicit per-frame sprite budgets and scanline/draw-call counters in ROC Arcade debug overlays gives cartridge authors predictable 60 Hz frame pacing across low-power web, Android, and desktop hosts.
3. **Palette Brightness & Flash Effects**: Supporting a per-palette brightness/tint multiplier (like CPS-1/2's 4-bit brightness channel) enables instant hit-flash, fade-to-black, and damage-tint effects without allocating extra shaders or texture swaps.
4. **Refresh-Rate Agnostic Audio/Frame Sync**: Classic arcade boards rarely ran at exactly `60.000 Hz` (e.g., CPS-1's `59.6294 Hz`); decoupling fixed-timestep simulation from display refresh (with optional integer-step pacing) prevents audio crackle and speed drift.

## Primary Citations

1. [Neo Geo Development Beginner's Guide (ajworld.net)](https://www.ajworld.net/neogeodev/beginner/) — 68000/Z80/YM2610/LSPC specs, 320x224/240, 380 sprites (96/scanline), 256x16 palettes, Fix layer, unbanked ROM limits.
2. [CP System (Wikipedia)](https://en.wikipedia.org/wiki/CP_System) — CPS-1 production timeline (through May 11, 1995; support ended March 31, 2015), 59.6294 Hz refresh, 12-bit RGB + 4-bit brightness, 256 sprites/scanline, 3 tilemaps, CPS Dash QSound/Kabuki.
3. [CP System II (Capcom Wiki)](https://capcom.fandom.com/wiki/CP_System_II) — CPS-2 debut (Sept 10, 1993), 16 MHz DL-1525 68000, 8 MHz Z80, QSound DSP16A, 900 sprites, 1,328 KB RAM, 322 Mbit ROM, and the April 2016 Eduardo Cruz / Artemio Urbina / Ian Court de-suicide breakthrough.
