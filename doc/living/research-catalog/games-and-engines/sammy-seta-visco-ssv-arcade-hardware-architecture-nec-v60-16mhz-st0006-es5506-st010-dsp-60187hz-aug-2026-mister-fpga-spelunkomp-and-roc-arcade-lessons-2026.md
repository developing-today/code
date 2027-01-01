# Sammy / Seta / Visco (SSV) Arcade Hardware Architecture (1993–2001): NEC V60 `16 MHz`, `ST-0006`, Ensoniq `ES5506`, `ST010` DSP, `60.187 Hz` Timing, Aug 2026 MiSTer FPGA Core & ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `research-library-lane1-b217-v1`
- **Status**: `r2` deep-dive research article (strictly additive; `Refs #20785`, `Refs #28437`)
- **Date**: 2026-12-31
- **Repository Baseline**: `developing-today/code` (`origin/main` @ `a602d04c6791ed748c8b2d388eafc60d07fa7a28`)

## Executive Summary

**System SSV** (1993–2001) was a modular two-board 32-bit arcade platform co-developed by **Sammy**, **Seta**, and **Visco** (`STA-0001` / `STA-0001B` main board + swappable lower ROM sub-board via four 64-pin connectors). Rather than following the Motorola 68000 / Yamaha FM formula of Seta's earlier boards (see [Seta 1st & 2nd Gen Arcade Hardware](./seta-1st-and-2nd-gen-arcade-hardware-x1-001a-x1-010-tmp68301-x1-020-574449hz-oct-dec-2026-mister-fpga-cores-and-roc-arcade-lessons-2026.md)), SSV paired a **`16.000 MHz` NEC V60** CPU with Seta's **`ST-0006`** 24-bit-palette sprite/tile controller and an **Ensoniq `ES5506` (`OTTOR2`)** 32-voice wavetable sound chip, hosting cult vertical shoot-'em-ups (*Vasara*, *Vasara 2*, *Storm Blade*, *Twin Eagle II*, *Ultra X Weapons*, *Change Air Blade*), *Drift Out '94*, and *Dyna Gear*.

In **July–August 2026**, SSV reached a major preservation milestone when Meathax's **MiSTer FPGA `Arcade-SSV`** core launched with *Dyna Gear* ([GenerationAmiga, Jul 30, 2026](https://www.generationamiga.com/2026/07/30/dyna-gear-is-back-on-mister-fpga-and-its-pure-arcade-chaos/)) and expanded in the August 19, 2026 "Mega Core Drop" across 8+ flagship action/shmup titles ([r/MiSTerFPGA](https://www.reddit.com/r/MiSTerFPGA/comments/1vsnt0t/sammy_seta_visco_ssv_mega_core_drop/), [MiSTer Core Explorer, Dec 30, 2026](https://misteraddons.com/pages/core-explorer)), alongside native static-recompiled ports of *Storm Blade* and *Twin Eagle II* in [`tmcleroy/spelunkomp`](https://github.com/tmcleroy/spelunkomp).

---

## 1. Core Hardware Architecture & Exact Clocks (`STA-0001` / `STA-0001B`)

All primary hardware specifications below are verified directly against MAME's [`src/mame/seta/ssv.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/seta/ssv.cpp) driver and PCB documentation:

| Subsystem | Component / Specification | Exact Clock / Capacity | Notes & Emulation Quirks |
| :--- | :--- | :--- | :--- |
| **Main CPU** | **NEC V60** (`uPD70615GD-16`, QFP120) | `16.000 MHz` (`48.0000 MHz / 3`) | 32-bit internal architecture with 16-bit external bus; 8-level vectored IRQ controller (`0x230000` vectors, `0x240000` ack, `0x260000` enable) |
| **Sound Synthesizer** | **Ensoniq `ES5506` (`OTTOR2`)** (PLCC68) + NEC `D6376` 16-bit stereo DAC + Toshiba `TA8210` 20W amp | `16.000 MHz` (`48.0000 MHz / 3`) | Up to 4 sample ROM regions (`ensoniq.0`–`3`); shares Ensoniq wavetable lineage with Taito F3's `ES5505` (see [Taito F3 Package System](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)); *Super Real Mahjong P7* adds bank-switching on regions 2 & 3 |
| **Custom Seta ASICs** | `ST-0004` (Video DAC, QFP64), `ST-0005` (Parallel I/O, QFP100), **`ST-0006`** (Video Controller, heatsinked QFP208), `ST-0007` (System Controller, QFP160) | Pixel clock `7.159091 MHz` (`42.954545 MHz / 6`) | `ST-0006` drives 16×8 planar tiles (8bpp, reducible to 6bpp at runtime) and a **`0x8000` (32,768-color) `xRGB_888` 24-bit palette**; **no native sprite zoom** |
| **Video Timing** | `HTOTAL = 454` (`0x1c6`), `VTOTAL = 262` (`0x106`), `VBSTART = 240` (`0xf0`) | **`60.1867 Hz`** (`7,159,090.833 / 118,948`) | Per-game active `visarea` varies (~`336×240` to `352×240`); `ROT270` vertical orientation for shmups; scanline 120 raster IRQ (`pastelis`), scanline 240 vblank IRQ, scanline 0 IRQ1 (`ultrax`/`twineag2` coin-up) |
| **Board Revision Gotcha** | `STA-0001` (1993) vs. `STA-0001B` (1994–2001) | Program Work RAM `256 Kbit×2` (expandable to `1 Mbit×2`), Object RAM `1 Mbit×2`, Palette RAM `256 Kbit×3` (expandable to `1 Mbit×3`) | Older `STA-0001` boards physically accept late ROM sub-boards like *Vasara* / *Vasara 2* but fail to boot into a numeric debug screen |

### Sub-Board Coprocessors & Per-Game Extensions
Because SSV's four 64-pin connectors exposed the V60 bus directly to the lower ROM PCB, developers added specialized coprocessors per title:

- **Seta `ST010` (`NEC uPD96050` DSP/Math MCU, `10 MHz`)**: Used by *Drift Out '94*, *Twin Eagle II*, and *Storm Blade* (`st010.bin` 68 KB program/data ROM) for fixed-point math/3D road and bullet/enemy calculations; requires tight CPU-DSP synchronization (`set_perfect_quantum` in MAME).
- **Seta `ST-0009` + `ST-0020` Zooming Sprite Blitter (`100 MHz` osc) + `ADC0809` Light Gun**: Used exclusively by *Mobile Suit Gundam Final Shooting* (1995) to supply hardware sprite scaling that the base `ST-0006` lacks ([Luca Elia's MAME Notes](https://www.lucaelia.com/mame.php/2005/Blitter-based-IGS-games-part-2)).
- **`NEC V810` (`uPD70732GD-25`, `25 MHz`)**: Sub-CPU for shogi AI in *Joryuu Syougi Kyoushitsu* (1997), bridged via 16-bit/32-bit synchronized latches.
- **Custom I/O Sub-Boards**: *Eagle Shot Golf* adds a `uPD4701A` trackball interface and CPU-decoded RAM sprite tiles; *Pachinko Sexy Reaction 1 & 2* add a `uPD7001` serial ADC dial.

---

## 2. Preservation & 2026 FPGA / Static Recompilation Landscape

| Implementation | Supported Flagship Titles | Key Technical Strengths & Open Gaps |
| :--- | :--- | :--- |
| **MAME (`src/mame/seta/ssv.cpp`)** | Full 26+ game SSV catalog (1993–2001) | Reference documentation & cycle/register map; open gaps include `uPD96050` on-chip NVRAM persistence, `srmp7` sound-chip IRQ kludge, and `MACHINE_IMPERFECT_GRAPHICS` on *Dyna Gear*, *Storm Blade*, *Ultra X Weapons*, and *Pastel Island* raster splits |
| **MiSTer FPGA `Arcade-SSV` (Meathax, Jul–Aug 2026)** | *Vasara*, *Vasara 2*, *Twin Eagle II*, *Change Air Blade*, *Ultra X Weapons*, *Storm Blade*, *Drift Out '94*, *Dyna Gear* (`11` entries in [MiSTer Core Explorer](https://misteraddons.com/pages/core-explorer)) | Native `60.187 Hz` RGB/CRT output & low-latency FPGA execution (see [MiSTer FPGA vs. Software Emulation](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)); rapid post-launch updates addressed DIP switches, CRT flip, *Vasara* bugs, and audio fixes ([r/MiSTerFPGA](https://www.reddit.com/r/MiSTerFPGA/comments/1vt230o/how_do_adjust_the_dipswitchs_on_meathaxs_ssv/)) |
| **Static Recompilation (`tmcleroy/spelunkomp`)** | *Storm Blade*, *Twin Eagle II* (`docs/SSV.md`) | Native recompiled binaries demonstrating that NEC V60 arcade games can be translated to modern hosts with lower frame latency than traditional software emulation |

---

## 3. Concrete Lessons for ROC Arcade (`#28437`)

1. **Exact `60.187 Hz` Shmup Timing & `ROT270` Pacing**: Unlike off-spec `57.44 Hz` Seta 1st/2nd-gen boards or `59.4 Hz` Toaplan V2 boards (see [Toaplan V2 & Raizing `GP9001`](./toaplan-v2-and-raizing-8ing-gp9001-arcade-hardware-architecture-68000-dual-vdp-v25-hd647180-ymz280b-594hz-mister-fpga-k3-and-roc-arcade-lessons-2026.md)), SSV runs at `60.1867 Hz` (`454 × 262` at `7.159 MHz`)—close enough to `60 Hz` that non-VRR displays experience a subtle ~1-frame cadence hiccup every ~5.3 seconds unless ROC Arcade enforces VRR or dynamic audio resampling.
2. **24-Bit (`xRGB_888`) Palette Precision + Variable `6bpp`/`8bpp` Tile Modes**: SSV's `ST-0006` proves mid-90s 2D hardware relied on massive 32,768-entry 24-bit palettes and per-tile bit-depth switching rather than hardware zoom or alpha blending (contrast with [NMK16](./nmk16-arcade-hardware-architecture-68000-nmk004-tlcs90-nmk112-nmk214-215-may-dec-2026-mister-fpga-openfpga-cores-and-roc-arcade-lessons-2026.md) and Taito F3). ROC Arcade's sprite/palette pipeline should keep full 8-bit-per-channel LUTs and support dynamic bpp decoding without hardcoding RGB555 quantization.
3. **Modular Coprocessor Bus Discipline**: SSV's sub-board coprocessor pattern (`ST010` math DSP, `ST-0020` zoom blitter, `V810` AI CPU) mirrors how ROC Arcade's platform boundary should isolate optional deterministic math/audio coprocessor hooks per game cart without bloating the base runtime.

---

## References

- [MAME Driver Source: `src/mame/seta/ssv.cpp` (`mamedev/mame`, GitHub)](https://github.com/mamedev/mame/blob/master/src/mame/seta/ssv.cpp)
- [Luca Elia's MAME Driver Notes (`ssv.cpp`, `ST-0020` Zoom Blitter)](https://www.lucaelia.com/mame.php/2005/Blitter-based-IGS-games-part-2)
- [MiSTer Core Explorer (`Arcade-SSV (11)`, MiSTer Addons, Dec 30, 2026)](https://misteraddons.com/pages/core-explorer)
- [Sammy Seta Visco (SSV) Mega Core Drop on MiSTer FPGA (`r/MiSTerFPGA`, Aug 19, 2026)](https://www.reddit.com/r/MiSTerFPGA/comments/1vsnt0t/sammy_seta_visco_ssv_mega_core_drop/)
- [Meathax SSV Core List (Patreon, Aug 25, 2026)](https://www.patreon.com/Meathax/posts/all-cores-list-167697167)
- [Dyna Gear on MiSTer FPGA (GenerationAmiga, Jul 30, 2026)](https://www.generationamiga.com/2026/07/30/dyna-gear-is-back-on-mister-fpga-and-its-pure-arcade-chaos/)
- [`tmcleroy/spelunkomp` — Native Static-Recompiled Arcade Ports Including SSV *Storm Blade* & *Twin Eagle II* (GitHub)](https://github.com/tmcleroy/spelunkomp)
