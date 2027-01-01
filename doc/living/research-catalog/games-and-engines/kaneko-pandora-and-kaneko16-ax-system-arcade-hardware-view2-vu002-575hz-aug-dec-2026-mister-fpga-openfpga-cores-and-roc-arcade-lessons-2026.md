# Kaneko `Pandora` & `Kaneko 16` (AX System) Arcade Hardware (`VIEW2`, `VU-002`, `57.50 Hz`) — Aug–Dec 2026 MiSTer FPGA / openFPGA Cores and ROC Arcade Lessons

- **Catalog Lane**: `games-and-engines` (Research Library Lane 1)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Primary Targets**: `doc/roc-arcade-program/` (non-60 Hz `57.50 Hz` timing, sprite-only vs. hybrid tilemap pipelines, GPLv3 FPGA boundary vs. MIT/Apache ROC runtime, reusable memory-controller/video-block architecture)

---

## 1. Executive Summary

Before migrating to the SH-2-based **Kaneko Super Nova System (SKNS)** in 1996, Kaneko Seisakusho built two widely licensed 68000-era arcade graphics families that powered not only Kaneko's own catalog (_Explosive Breaker_, _Great 1000 Miles Rally_, _Air Buster_, _DJ Boy_) but also Toaplan's _Snow Bros._ and a wave of Korean SemiCom boards:

1. **Kaneko `Pandora` (`kaneko/snowbros.cpp` & `kaneko/kan_pand.cpp`, 1990–1999)**: A sprite-centric ASIC shared across Toaplan's _Snow Bros._ (`MC68000` at `8 MHz`) and SemiCom's successor boards (`MC68000` at `12 MHz` + `87C52` protection MCU). In **December 2026**, [`ppriest/Arcade-Pandora_MiSTer`](https://github.com/ppriest/Arcade-Pandora_MiSTer) shipped a MiSTer DE10-Nano core implementing `TG68K.C`, `T80` sound CPU, `YM3812`, dumped `87C52` MCU (or 512-byte `protdata`), and `57.50 Hz` timing (`5.333 MHz` pixel clock, `354` dots/line, `262` lines, `256×224` visible) with `+4.031 ns` `clk_sys` setup slack.
2. **Kaneko `16-bit` / AX System (`kaneko/kaneko16.cpp`, 1991–1996)**: Pairs a `12 MHz` or `16 MHz` Motorola `68000` with Kaneko's **`VIEW2`** tilemap controller (up to 4 tilemaps), **`VU-002` / `KC-002`** 160-pin PQFP sprite ASIC (up to **1,024 sprites**, doubled on dual-sprite-chip boards), optional **`VU-003`** 15-bit high-color pixmap backgrounds, `YM2149`/`YM2151`/`OKI6295` audio, and **`CALC3`/`TOYBOX`** protection MCUs. In **August–December 2026**, [`alphanu1/kaneko16-mister`](https://github.com/alphanu1/kaneko16-mister) (`GPL-3.0-or-later`) brought Kaneko 16 (_Explosive Breaker_, _Great 1000 Miles Rally_) to MiSTer FPGA, and its `VIEW2`/SDRAM RTL immediately spawned Analogue Pocket openFPGA ports ([`Great-1000-Miles-Rally-Pocket`](https://github.com/Frazilpop/Great-1000-Miles-Rally-Pocket/blob/main/THIRD-PARTY.md), [`World-Rally-Pocket`](https://github.com/Frazilpop/World-Rally-Pocket), [`Snow-Board-Championship-Pocket`](https://github.com/Frazilpop/Snow-Board-Championship-Pocket)).

---

## 2. Hardware Architecture & Lineage Comparison

| Subsystem                | Kaneko `Pandora` (`snowbros.cpp`)                                                              | Kaneko `16-bit` / AX System (`kaneko16.cpp`)                                                             | Successor: Kaneko SKNS (`1996`)            |
| :----------------------- | :--------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- | :----------------------------------------- |
| **Main CPU**             | `MC68000` at `8 MHz` (Toaplan) or `12 MHz` (SemiCom)                                           | `MC68000` at `12 MHz` (`16 MHz` on later boards)                                                         | Hitachi `SH-2` at `28.636 MHz`             |
| **Sound CPU / Audio**    | `Z80` (`4` or `6 MHz`) + `YM3812` (OPL2)                                                       | `YM2149` / `YM2151` / `OKI6295`                                                                          | `YMZ280B` (`16.666 MHz` ADPCM)             |
| **Video / Sprites**      | Kaneko `Pandora` sprite ASIC (`256×224` visible)                                               | `VIEW2` (up to 4 tilemaps) + `VU-002`/`KC-002` (1,024 sprites) + `VU-003` 15-bit pixmap                  | `ALTAIR` + `DENEB` (RLE sprites)           |
| **Protection / MCU**     | Dumped `87C52` MCU or 512-byte `protdata` (SemiCom)                                            | Custom `CALC3` / `TOYBOX` protection MCUs                                                                | Region/BIOS checks                         |
| **Video Timing**         | `5.333 MHz` dot clock, `354` dots × `262` lines → **`57.50 Hz`** (`15.07 kHz` HSync)           | Board-dependent ~`59`–`60 Hz`                                                                            | `59.597100 Hz`                             |
| **2026 FPGA Core**       | [`ppriest/Arcade-Pandora_MiSTer`](https://github.com/ppriest/Arcade-Pandora_MiSTer) (Dec 2026) | [`alphanu1/kaneko16-mister`](https://github.com/alphanu1/kaneko16-mister) (Aug 2026, `GPL-3.0-or-later`) | `srg320/Arcade-SKNS_MiSTer` (Aug–Sep 2026) |
| **Representative Games** | _Snow Bros._, _More More Plus_, SemiCom boards                                                 | _Explosive Breaker_, _Great 1000 Miles Rally_, _Blood Warrior_, _Gals Panic_                             | _Cyvern_, _Gals Panic S_, _Senkyu_         |

_Sources: [ppriest/Arcade-Pandora_MiSTer](https://github.com/ppriest/Arcade-Pandora_MiSTer), [alphanu1/kaneko16-mister](https://github.com/alphanu1/kaneko16-mister), [MAME `kaneko16.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/kaneko16.cpp), [Luca's MAME Drivers](https://www.lucaelia.com/mame.php/drivers)._

---

## 3. Architectural Deep Dives & Failure Modes

### 3.1 MAME Timing Kludges vs. PCB Reality (`Pandora` `57.50 Hz`)

`ppriest/Arcade-Pandora_MiSTer` highlights a classic arcade preservation trap: MAME's `snowbros.cpp` specifies `57.5 Hz` and `262` lines (`set_refresh_hz`, `set_size`) without recording a dot clock or horizontal total, whereas PCB notes record a **`15.68 kHz`** line rate (which implies ~**`273` lines** at `57.5 Hz`). To match MAME's `262`-line, `57.50 Hz` contract cleanly on MiSTer, `ppriest` synthesized a `48 MHz / 9 = 5.333 MHz` pixel clock with `354` dots per line (`15.07 kHz` HSync) and documented the exact trade-off in `docs/HACKS.md` and `docs/MAME_KLUDGES.md`.

### 3.2 Modular Custom Silicon (`VIEW2` + `VU-002` + `VU-003`) & FPGA Reuse

Kaneko 16's clean separation of concerns—`VIEW2` for scrolling tilemaps, `VU-002` (`KC-002`) for 1,024 hardware sprites (scalable to dual sprite chips on higher-end PCBs), and `VU-003` for 15-bit direct-color backgrounds—mirrors how modern 2D game engines separate tilemap batching, sprite instancing, and full-color backdrop passes. In 2026 FPGA development, that modularity paid an unexpected dividend: `alphanu1`'s SDRAM controller and `VIEW2` register blocks from `kaneko16-mister` were reused directly across Analogue Pocket openFPGA cores for both Kaneko (_Great 1000 Miles Rally_) and Gaelco (_World Rally_, _Snow Board Championship_) boards ([`World-Rally-Pocket`](https://github.com/Frazilpop/World-Rally-Pocket)).

### 3.3 Protection MCUs (`87C52`, `CALC3`, `TOYBOX`)

Both families relied on custom MCUs to deter bootleggers: SemiCom's `Pandora` boards ran an `87C52` MCU (now either emulated directly on FPGA or bypassed via MAME's 512-byte `protdata` RAM preload at reset), while Kaneko 16 boards used `CALC3` and `TOYBOX` protection chips (requiring dedicated MAME simulation before prototypes and later AX games became playable).

### 3.4 Licensing Boundary (`GPL-3.0-or-later`)

`alphanu1/kaneko16-mister` is licensed **`GPL-3.0-or-later`** ([`THIRD-PARTY.md`](https://github.com/Frazilpop/Great-1000-Miles-Rally-Pocket/blob/main/THIRD-PARTY.md)). As with other GPLv2/GPLv3 MiSTer cores, RTL and code cannot be copied into MIT/Apache-2.0 ROC Arcade host codebases—lessons must be applied strictly at the architectural and specification level.

---

## 4. Cross-Platform, Wasm & Android Implications

- **Cyclone V FPGA portability**: Both `Arcade-Pandora_MiSTer` (DE10-Nano `5CSEBA6`, `+4.031 ns` `clk_sys` slack, `+0.672 ns` HDMI PLL slack, max ROM set `3.3 MB`) and `kaneko16-mister` (ported to Analogue Pocket openFPGA) prove that 16-bit 68000 + dual-ASIC sprite/tilemap architectures fit comfortably on mid-tier FPGAs with ample timing margin.
- **Software emulation (Android / Wasm)**: Both `snowbros.cpp` and `kaneko16.cpp` run at full speed in MAME and FinalBurn Neo on ARM64 Android and Wasm hosts, but `Pandora`'s `57.50 Hz` refresh rate requires VRR or dynamic audio resampling to prevent periodic 2.5 fps frame drops on fixed `60 Hz` mobile panels.

---

## 5. Concrete Lessons for ROC Arcade (`#28437`)

1. **Another non-60 Hz floor (`57.50 Hz`)**: Alongside Seta (`57.4449 Hz`), DECO32 (`57.7 Hz`), CPS-3 (`59.599 Hz`), and CV1000 (`60.018 Hz`), `Pandora`'s `57.50 Hz` reinforces that ROC Arcade's host compositor must support arbitrary fractional refresh rates via VRR + audio DRC.
2. **Explicit `MAME_KLUDGES` / assumption manifests**: `ppriest`'s practice of separating verified PCB measurements from inferred timing constants (`docs/HACKS.md`, `docs/MAME_KLUDGES.md`) is an ideal convention for `doc/roc-arcade-program/` hardware-profile specs so future contributors know which timings are measured vs. derived.
3. **Three-tier 2D render graph (`VIEW2` + `VU-002` + `VU-003`)**: Structuring ROC Arcade's 2D renderer around (a) a direct-color backdrop pass (`VU-003`), (b) up to 4 hardware-scrolled tilemap layers (`VIEW2`), and (c) a 1,024-sprite instanced queue (`VU-002`) cleanly covers nearly every 1988–1996 16-bit arcade genre with predictable GPU/Wasm frame budgets.

---

## 6. Related Catalog Articles

- [Kaneko Super Nova System (SKNS) — SH-2 `28.636 MHz`, `ALTAIR`/`DENEB`, `YMZ280B`, `59.6 Hz` & Aug 2026 MiSTer FPGA](./kaneko-super-nova-system-skns-arcade-hardware-architecture-sh2-28636mhz-altair-deneb-rle-sprites-ymz280b-596hz-aug-2026-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Seta 1st- & 2nd-Generation Arcade Hardware (`X1-001A`, `X1-010`, `TMP68301`, `57.4449 Hz` & Oct–Dec 2026 MiSTer FPGA)](./seta-1st-and-2nd-gen-arcade-hardware-x1-001a-x1-010-tmp68301-x1-020-574449hz-oct-dec-2026-mister-fpga-cores-and-roc-arcade-lessons-2026.md)
- [Toaplan Version 1 & Version 2 (`GP9001` VDP, `68000`, `V25`, Raizing/CAVE Lineage)](./toaplan-version-1-and-version-2-arcade-hardware-architecture-gp9001-vdp-68000-v25-ym2151-raizing-cave-lineage-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Data East DECO32 (`DECO156`, `57.7 Hz` & Jul–Nov 2026 MiSTer FPGA DDR3 Sprite Split)](./data-east-deco32-arcade-hardware-architecture-deco156-encrypted-arm-708mhz-de99-ace-alpha-blender-577hz-jul-nov-2026-mister-fpga-ddr3-sprite-split-and-roc-arcade-lessons-2026.md)
- [MiSTer FPGA vs. Software Emulation — Arcade Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

---

## 7. Primary Citations

1. `ppriest` — [`Arcade-Pandora_MiSTer` (Toaplan _Snow Bros._ & SemiCom Kaneko `Pandora` MiSTer FPGA core, Dec 13, 2026)](https://github.com/ppriest/Arcade-Pandora_MiSTer)
2. `alphanu1` — [`kaneko16-mister` (Kaneko 16-bit `VIEW2` + `VU-002`/`KC-002` MiSTer FPGA core, Aug 2026)](https://github.com/alphanu1/kaneko16-mister)
3. `Frazilpop` — [`Great-1000-Miles-Rally-Pocket` `THIRD-PARTY.md` (`GPL-3.0-or-later` provenance)](https://github.com/Frazilpop/Great-1000-Miles-Rally-Pocket/blob/main/THIRD-PARTY.md) & [`World-Rally-Pocket` (Dec 16, 2026)](https://github.com/Frazilpop/World-Rally-Pocket)
4. MAME Project — [`src/mame/kaneko/kaneko16.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/kaneko/kaneko16.cpp) & [Luca's MAME Drivers (`kaneko16.cpp` / `kaneko_spr.cpp` / `kaneko_tmap.cpp`)](https://www.lucaelia.com/mame.php/drivers)
