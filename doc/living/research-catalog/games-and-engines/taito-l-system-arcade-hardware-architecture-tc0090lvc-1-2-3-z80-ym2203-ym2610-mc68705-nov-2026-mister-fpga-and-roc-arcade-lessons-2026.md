# Taito L System Arcade Hardware Architecture (`TC0090LVC`, 1/2/3-CPU Z80 Scaling, `YM2203`/`YM2610`, `MC68705`, Nov 2026 MiSTer FPGA Core) and ROC Arcade Lessons

- **Category**: Games & Engines (`games-and-engines`, Research Library Lane 1)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane1-b210-v1`
- **Refs**: `#28437`, `#20785`

---

## Executive Summary

The **Taito L System** (1988–1993) was Taito's cost-engineered 8-bit modular arcade platform built around a single custom System-on-Chip, the **`TC0090LVC`**—which fused a **6.66528 MHz Z80-compatible CPU core**, memory banking, VRAM, palette logic, and **four line renderers** into one ASIC driving a `320x224` display ([mame/src/mame/taito/taito_l.cpp](https://github.com/mamedev/mame/blob/master/src/mame/taito/taito_l.cpp), [Taito L System](https://ultimatepopculture.fandom.com/wiki/Taito_L_System)). Rather than redesigning video silicon per game genre, Taito scaled the same `TC0090LVC` across **monoprocessor** puzzle boards (`Plotting`/`Flipull`, `Puzznic`, `Palamedes`, `Cachat`/`Tube-It`, `American Horseshoes`), **dual-processor** action boards (`Kuri Kinton`, `Evil Stone`), and **triple-processor** shooters/wrestlers (`Fighting Hawk`, `Champion Wrestler`, `Raimais`).

In **2026**, the platform reached a preservation milestone on two fronts: **MAME `0.288`** (May 2026) incorporated Guru's measured `Puzznic` PCB timings and corrected its `MC68705` MCU clock ([MAME v0.288](https://www.emu-france.com/news/133869-multi-mame-v0-288/)), and **November 2026** saw the release of **`decoryah/Arcade-TaitoLSystem_MiSTer`** (GPL-3.0)—a complete Cyclone V MiSTer FPGA core implementing the `TC0090LVC`, all three CPU board families, inter-CPU glue chips (`MB8421`, `PC060HA`, `TC0040IOC`, `TC0510NIO`, `TC0220IOC`), all **13 commercial titles** (aligned to MAME `0.289` romsets), and **4 homebrew titles** including Tardis Remakes' 2026 `Jetpac` for L-System ([Arcade-TaitoLSystem_MiSTer](https://github.com/decoryah/Arcade-TaitoLSystem_MiSTer)).

---

## 1. Architecture & Board-Family Scaling

The L System sits below Taito's 68000-based B System and F2 System in bill-of-materials cost, proving how far a banked Z80-family SoC can stretch when paired with dedicated line-rendering silicon and optional coprocessors.

| Board Family         | CPU Topology                                                                | Inter-CPU / I/O & Protection Glue                                                              | Audio Subsystem                                                  | Representative Titles                                                                                                                               |
| :------------------- | :-------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Monoprocessor**    | `TC0090LVC` (`6.66528 MHz` custom Z80 + video/banking)                      | Optional `MC68705` MCU (`Puzznic` protection/I/O); trackball interface (`American Horseshoes`) | `YM2203` OPN (`3 MHz`: 3 FM + 3 SSG)                             | `Plotting` / `Flipull` (1989), `Puzznic`, `Palamedes`, `Cachat` / `Tube-It` (1993), `American Horseshoes` (1990), `Cuby Bop`, `Play Girls 2` (1993) |
| **Dual Processor**   | `TC0090LVC` (`6.66528 MHz`) + Sound `Z80` (`4 MHz`)                         | `PC060HA` sound comms + Taito IOC (`TC0040IOC` / `TC0220IOC` / `TC0510NIO`)                    | `YM2203` OPN (`3 MHz`)                                           | `Kuri Kinton` (1988), `Evil Stone`                                                                                                                  |
| **Triple Processor** | `TC0090LVC` (`6.66528 MHz`) + Slave `Z80` (`4 MHz`) + Sound `Z80` (`4 MHz`) | `MB8421` dual-port RAM (main↔slave) + `PC060HA` (main↔sound) + Taito IOC                       | `YM2203` OPN (`3 MHz`); **`YM2610` OPNB (`8 MHz`)** on `Raimais` | `Fighting Hawk`, `Champion Wrestler`, `Raimais`                                                                                                     |

_Verification note_: CPU topologies, clock frequencies (`6.66528 MHz`, `4 MHz`, `3 MHz`, `8 MHz`), sound chip assignments (`YM2203` vs. `YM2610`), and board glue chips (`MB8421`, `PC060HA`, `TC0040IOC`, `TC0510NIO`, `TC0220IOC`, `MC68705`) are verified directly from `mame/src/mame/taito/taito_l.cpp` and `decoryah/Arcade-TaitoLSystem_MiSTer` ([taito_l.cpp](https://github.com/mamedev/mame/blob/master/src/mame/taito/taito_l.cpp), [Arcade-TaitoLSystem_MiSTer](https://github.com/decoryah/Arcade-TaitoLSystem_MiSTer)).

---

## 2. `TC0090LVC` Video Pipeline, Emulation Nuances & 2026 MiSTer FPGA Implementation

### 2.1 `TC0090LVC` Integrated SoC

- **Unified CPU + Video ASIC**: Unlike Taito's multi-chip F2 (`TC0100SCN` + `TC0200OBJ` + `TC0360PRI`), the `TC0090LVC` (refactored in MAME `0.221` into `machine/tc009xlvc.cpp`) integrates the Z80 execution core, ROM/RAM banking, VRAM, **four line renderers**, raster generator, and final priority mixer in a single package driving `320x224` output ([MAME 0.221](https://www.reddit.com/r/emulation/comments/gmi2iw/mame_0221/), [Arcade-TaitoLSystem_MiSTer](https://github.com/decoryah/Arcade-TaitoLSystem_MiSTer)).
- **Tilemap dirtying & CPU quantum**: Because the `TC0090LVC` tightly couples bank switching and VRAM visibility, MAME's `taito_l.cpp` historically required explicit `tilemap_mark_all_tiles_dirty()` invalidations and carefully tuned inter-CPU quantum scheduling on multi-Z80 boards to prevent desynchronization between the main `TC0090LVC`, slave `Z80` (`MB8421` dual-port RAM), and sound `Z80` (`PC060HA`).
- **`Puzznic` `MC68705` MCU**: Replaced early simulation hacks in MAME `0.182` (`taito68705interface`) and received corrected MCU clock + measured PCB raster totals from Guru in MAME `0.288` (May 2026), which also anchor the 2026 MiSTer FPGA core's raster timing ([MAME 0.182](https://www.reddit.com/r/emulation/comments/5q0ner/mame_0182_has_been_released/), [MAME v0.288](https://www.emu-france.com/news/133869-multi-mame-v0-288/)).

### 2.2 `decoryah/Arcade-TaitoLSystem_MiSTer` (Nov 2026)

- **Clean-room RTL architecture**: Written from scratch in SystemVerilog (`GPL-3.0`; no MAME source copied) using `tv80` (MIT-style Z80 core) for the `TC0090LVC` CPU half and sub-CPUs, Jotego (`JT`) audio cores (`GPL-3.0`) with MAME-matched FM/SSG/ADPCM gain staging, and `rmonic79`'s CRT Adjust module (`H-Size -12..+10%`, `H-Position -48..+42 px` in 6-pixel steps, `V-Shift -32..+31 lines`, true bypass when Off) ([Arcade-TaitoLSystem_MiSTer](https://github.com/decoryah/Arcade-TaitoLSystem_MiSTer)).
- **Fast DDR3 MRA loading & CI verification**: Uses `address=` attributes in `.mra` files so recent `Main_MiSTer` loads full ROM images straight into DDR3 in moments, backed by Python verification scripts (`tools/make_mra.py` and `tools/mra_verify.py`) that assert every generated MRA reconstructs the exact program and graphics memory regions MAME `0.289` expects.
- **Rotation, inputs & edge cases**: Vertical titles apply `ROT270` counter-clockwise rotation in the MiSTer scaler (automatically hidden when Direct Video is active for native vertical CRTs); `American Horseshoes` exposes a dedicated Trackball Invert OSD option (mouse or joystick as slow ball); location-test title `Cuby Bop` faithfully exhibits its blank service-mode screen just as on real hardware/MAME.
- **2026 Homebrew revival**: Ships 4 `_homebrew/` MRAs (ROMs fetched from authors' pages), including Sokurah / Tardis Remakes' `Jetpac` for L-System (`v1.0`, 2026), demonstrating that a 320x224 Z80-based arcade SoC remains approachable for modern homebrew toolchains.

---

## 3. Cross-Platform, Wasm, Android & ROC Arcade Lessons (`#28437`)

1. **Single Video Core, Tiered Compute Profiles**: Taito's 1/2/3-CPU L System proves that one deterministic `320x224` raster/line-renderer specification can serve both minimalist puzzle cartridges (`Plotting`, `Puzznic`) and heavier multi-entity shooters (`Fighting Hawk`, `Raimais`) without fragmenting the graphics ABI. For **ROC Arcade (`doc/roc-arcade-program/`)**, keeping one fixed virtual video contract while varying tick/audio budgets keeps Wasm, Android, and desktop hosts simple.
2. **Deterministic ROM/Cartridge Manifest Verification (`mra_verify.py`)**: `Arcade-TaitoLSystem_MiSTer`'s automated check comparing MRA-packed regions against MAME's canonical ROM layouts is an exact template for ROC Arcade's CI cartridge-pack verifier—catching offset, interleave, or checksum regressions before release.
3. **Orientation vs. Raw Output & Relative Pointer Axes**: Supporting both `ROT270` logical rotation (desktop/Android/scaled HDMI) and unrotated bypass (portrait tablets or Direct Video CRTs), alongside optional relative trackball/mouse axes (`American Horseshoes`), ensures ROC Arcade's input/display host layer handles vertical shmups and trackball sports cleanly without per-game hacks.
4. **Audio Gain-Stage Calibration**: Matching separate FM, SSG, and ADPCM mix buses against reference recordings (as `Arcade-TaitoLSystem_MiSTer` does for `YM2203`/`YM2610`) prevents synth/SFX clipping across divergent host audio stacks (Android AAudio, WebAudio/Wasm, Linux PipeWire).

---

## 4. Related Catalog Articles (Verified Siblings)

- [Taito B System Arcade Hardware (`TC0180VCU`, `YM2610B`, 1-Frame Sprite Framebuffer Latency, MiSTer FPGA)](./taito-b-system-arcade-hardware-architecture-tc0180vcu-ym2610b-6fm-accumulator-1frame-sprite-framebuffer-latency-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Taito F2 System Arcade Hardware (`68000` 12 MHz, `TC0100SCN`, `TC0200OBJ`, `YM2610`, `spelunkomp` 2026)](./taito-f2-system-arcade-hardware-architecture-68000-12mhz-tc0100scn-tc0200obj-tc0360pri-ym2610-mister-fpga-spelunkomp-2026-and-roc-arcade-lessons-2026.md)
- [Taito F3 Package System Arcade Hardware (`68EC020`, `TC0630FDP`, Ensoniq `ES5505`/`ES5510`)](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System C & System C-2 Arcade Hardware (`315-5313` VDP, `YM3438`, `uPD7759`, MiSTer FPGA 2026)](./sega-system-c-and-system-c2-arcade-hardware-architecture-315-5313-vdp-ym3438-upd7759-expanded-palette-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Konami System GX Arcade Hardware (`68EC020`, `K056832`, `K055555`, `K054338`, `TMS57002`)](./konami-system-gx-arcade-hardware-architecture-68ec020-k056832-k055555-k054338-tms57002-59185hz-oct-2026-mister-fpga-and-roc-arcade-lessons-2026.md)
- [MiSTer PICO-8 Hybrid FPGA Core (2026): `zepto8` ARM HPS, 256x224 CRT, and CI Manifest Guardrails](./mister-pico-8-hybrid-fpga-core-2026-zepto8-arm-hps-native-256x224-crt-ddr3-dcfifo-audio-inp-replay-and-ci-manifest-guardrails-for-roc-arcade-2026.md)
