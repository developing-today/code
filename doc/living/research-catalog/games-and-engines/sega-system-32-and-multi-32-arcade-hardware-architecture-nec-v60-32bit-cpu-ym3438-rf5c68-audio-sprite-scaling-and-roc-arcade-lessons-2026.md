# Sega System 32 & System Multi 32 Arcade Hardware Architecture (`1990`–`1994`): NEC V60/V70 32-Bit CPU, `315-5386` Sprite Scaling, `YM3438` + `RF5C68` / `MultiPCM` Audio, `2026` MiSTer FPGA & `OutRunners` Decomp, and ROC Arcade Catalog (`#28437`) Lessons

- **Category**: `games-and-engines`
- **Lane**: `research-library-lane1` (`research-library-lane1-b169-v1`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Sega System 16 / 16A / 16B Arcade Hardware & Jotego `jts16` FPGA](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
  - [Sega Model 2, Model 3 & NAOMI 3D Arcade Hardware](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
  - [Sega Model / NAOMI Cabinet Linking & Multiscreen Contracts Starter](./sega-model-naomi-cabinet-linking-and-multiscreen-contracts-for-roc-arcade-starter.md)
  - [Namco System 1 Arcade Hardware & Mirror-Flip Geometry](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md)
  - [Capcom CPS-3 Arcade Hardware & `59.599 Hz` Timing](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
  - [Taito F3 Package System Arcade Hardware & MiSTer FPGA](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
  - [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)

## 1. Executive Summary

Introduced in 1990 with _Rad Mobile_, **Sega System 32** was Sega's flagship 32-bit 2D/pseudo-3D "Super Scaler" pinnacle—bridging the 16-bit Motorola 68000 System 16/18/24 era and the polygon-3D Model 1/2 era—powering iconic arcade releases including _Golden Axe: The Revenge of Death Adder_, _Spider-Man: The Video Game_, _Arabian Fight_, _SegaSonic the Hedgehog_, _Alien3: The Gun_, _Burning Rival_, _Dark Edge_, _Holosseum_, and _Air Rescue_ ([MAME `segas32.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/sega/segas32.cpp), [`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)). Its dual-screen sibling, **Sega System Multi 32**, upgraded the main CPU to a `20 MHz` NEC V70 and drove twin `416×224` CRTs for _OutRunners_ (1992) and head-to-head cabinets ([Arcade Database `orunners`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=orunners)).

Late 2026 produced two major preservation milestones for System 32 / Multi 32:

1. **MiSTer FPGA Recreation (`MiSTer-devel/Arcade-SegaSystem32_MiSTer`, Nov–Dec 2026)**: A chip-by-chip SystemVerilog FPGA core featuring a **from-scratch microcoded NEC V60 CPU**, double-buffered `315-5386` sprite engine in DE10-Nano DDR3, `315-5387` tilemaps, `315-5388` mixer (including the post-MAME `0.288` `mamedev/mame#16038` _Golden Axe 2_ cave-torch lighting model), and 18+ playable games ([`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)).
2. **Full Frame-Verified `OutRunners` C Decompilation (Oct 31, 2026)**: A complete decompilation of _OutRunners_'s V70 assembly (762 named C functions + Z80 sound driver) running natively on a lightweight Multi 32 board model with LAN multiplayer—verified **pixel-for-pixel across both screens and sample-for-sample in audio** against MAME across 16 scripted scenarios (`16,103` executed addresses), using bring-your-own-ROM byte-identical asset extraction ([r/decomps `OutRunners` Decomp](https://www.reddit.com/r/decomps/comments/1xjtaxm/outrunners_1992_arcade_sega_system_multi_32_full/)).

## 2. Hardware Architecture & Subsystem Breakdown

| Subsystem               | Sega System 32 (`1990`)                                                                                                                                              | Sega System Multi 32 (`1992`)                                                                     |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------ |
| **Main CPU**            | **NEC V60** (`μPD70616`) @ `16.10795 MHz` (32-bit internal, 16-bit external bus, 16-byte prefetch queue)                                                             | **NEC V70** @ `20 MHz` (identical core to V60 with full 32-bit external data bus)                 |
| **Sound CPU**           | Zilog Z80 @ `8.053975 MHz`                                                                                                                                           | Zilog Z80 @ `8.053975 MHz`                                                                        |
| **Audio Synthesis**     | `2×` Yamaha **YM3438** (CMOS YM2612, 12 FM ch) @ `8.053975 MHz` + **Ricoh RF5C68** (8-ch PCM) @ `12.5 MHz`                                                           | Yamaha **YM3438** @ `8.053975 MHz` + **Sega MultiPCM** @ `8.053975 MHz`                           |
| **Video ASICs**         | `315-5385` sys ctrl/timer, `315-5387` tilemaps (4 scroll + 1 text + 1 bitmap), `315-5386` double-buffered scaling sprites, `315-5388` mixer/palette                  | Dual-screen video pipeline (`2×` `416×224` CRTs for _OutRunners_, _Air Rescue_)                   |
| **Active Timing Modes** | **320-px**: `320×224` (`400×262` @ `6.25 MHz` = **`59.64 Hz`**); **416-px**: `416×224` (`512×262` @ `8.053975 MHz` = **`60.04 Hz`**)                                 | Dual `416×224` @ `60 Hz` (`15 kHz` CRT; `320×224` / `416` / `496` wide rendering in _OutRunners_) |
| **I/O & Protection**    | `315-5296` I/O + `i8255` (4P); per-game MCUs (e.g., NEC V20 `10 MHz` / V25 on _Golden Axe 2_), `uPD4701A` trackballs (_SegaSonic_), OKI `MSM6253` A/D (_Rad Mobile_) | Cabinet-to-cabinet link & dual player controls (paddle/wheel + 5 buttons on _OutRunners_)         |

_Primary references_: [`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer), [HFSPlay System 32 Specs](https://db.hfsplay.fr/systems/74072-sega-system-32?lang=en), [Arcade Database `orunners`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=orunners), [Arcade Database `ga2`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=ga2), [Arcade Database `arescue`](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=arescue), [Twin Galaxies MAME `segas32.cpp` history](https://twingalaxies.com/records/voting-performances/193115-mame-golden-axe-the-revenge-of-death-adder-world-points-single-player-only-799-salim-farhat).

### 2.1 NEC V60/V70 Timing & Emulation Divergence

NEC never published a complete cycle-count table for the V60. Consequently, **MAME** historically charged a simplified **flat 8 clocks per instruction**, whereas `Arcade-SegaSystem32_MiSTer` models the documented 16-byte prefetch queue (flushed on every taken branch, refilled 4 bytes at a time) plus published NEC V70 instruction timings mapped onto System 32's 16-bit bus (23 clocks multiply, 43 divide, 17 arithmetic shift, plus `PUSHM`/`POPM`, bit-field, and task-switch penalties) ([`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)). The FPGA core also enforces strict NEC manual edge-case semantics—including `Zero Divide` exceptions, `DIVX`/`DIVUX` overflow preservation, and signed-byte shift/rotate counts—exposing subtle divergences from software emulators.

### 2.2 Double-Buffered `315-5386` Sprite Scaling & Mixer Quirks

Unlike line-buffered 16-bit sprite engines (which drop sprites when per-scanline pixel budgets overflow), System 32's `315-5386` renders arbitrarily scaled sprites into a **double frame buffer** (`s32_sprite*.sv`), trading frame-buffer memory bandwidth for massive pseudo-3D zoom budgets across _Rad Mobile_, _Arabian Fight_, and _Golden Axe 2_. Meanwhile, the `315-5388` mixer combines four scrolling tilemaps, text, bitmap, and sprite layers with indirect palettes and dynamic alpha/window effects—such as _Golden Axe 2_'s flickering circular cave-torch lighting, which remained missing in MAME `0.288` until `mamedev/mame#16038` aligned MAME and the MiSTer core ([`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)).

## 3. Design Trade-Offs & Preservation Failure Modes

1. **Analog Input Slew-Rate Traps (_Rad Mobile_)**: _Rad Mobile_ polls its steering wheel through an OKI `MSM6253` A/D converter and **explicitly discards samples that jump too far from the prior reading** to reject electrical noise. When mapped naively to a modern thumbstick, releasing the stick from full lock snaps to center faster than the threshold, leaving the car stuck turning unless the host applies slew-rate limiting ([`Arcade-SegaSystem32_MiSTer`](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)).
2. **Split Non-Volatile State (EEPROM + Battery-Backed Sound RAM)**: System 32 splits persistent state across two chips—coinage/difficulty in the board EEPROM and bookkeeping/high scores in battery-backed sound RAM (unified into a single `.nvm` file on MiSTer).
3. **Dual Video Clocks Within One Hardware Family**: Switching between 320-pixel (`59.64 Hz`) and 416-pixel (`60.04 Hz`) modes alters both horizontal dot clock (`6.25 MHz` vs. `8.053975 MHz`) and vertical refresh—requiring per-title timing metadata rather than a single "60 Hz" assumption.
4. **Cabinet-Specific Wiring & Mirrored Displays**: US 4-player cabinets (_Golden Axe 2_), 3-player trackballs (_SegaSonic_), lightguns (_Alien3: The Gun_, which has no Start button—trigger fires start), and mirrored monitors (_Holosseum_) require declarative per-game cabinet profiles (encoded in MiSTer `.mra` headers so users never hand-tune DIP/flip toggles).

## 4. Cross-Platform, Wasm & Android Implications

- **Native Decompilation as a Portability Multiplier**: The October 2026 _OutRunners_ C decompilation demonstrates that non-matching, **frame-verified C/Rust re-implementations** backed by a minimal hardware-model shim (memory map + VDP + YM3438/MultiPCM) compile cleanly to desktop, Android NDK, and WebAssembly at native 60+ fps with zero dynamic-recompiler/JIT overhead—whereas software V60/V70 + dual-screen VDP emulation in MAME is heavy on mobile/Wasm budgets.
- **Deterministic Oracle Verification**: Using MAME as a headless frame-by-frame / sample-by-sample oracle across scripted input scenarios (`16` scenarios covering `16,103` code addresses) provides an auditable correctness bar without distributing copyrighted ROMs.

## 5. Concrete Relevance to `developing-today/code` & ROC Arcade Catalog (`#28437`)

1. **Per-Title Timing & Dual-Screen Descriptors in `#28437`**: Extend the ROC Arcade Catalog manifest schema to support both **exact rational refresh rates** (`59.64 Hz` vs. `60.04 Hz`) and **multi-screen topologies** (`screen_count: 1 | 2`, `mirror_flip: bool` for _Holosseum_-style cabinets), avoiding hardcoded single-screen `60.0 Hz` assumptions.
2. **Input Slew-Rate & Peripheral Contracts**: Model analog peripheral constraints (wheel/pedal A/D slew-rate limits, 3-player quadrature trackballs, trigger-to-start lightguns) directly in the Roc host input-mapping contract so thumbstick/touch controllers never trigger hardware noise-rejection lockups.
3. **Frame-Verified Oracle Testing Pattern for `Roc` Arcade Games**: Adopt the _OutRunners_ decomp verification methodology—scripted deterministic input traces asserting exact framebuffer/audio hashes per frame—as a CI regression harness for pure-Roc arcade titles running across native, Wasm, and Android hosts.
4. **Split Persistence Abstraction**: Mirror System 32's clean separation between configuration/DIP settings and high-score/bookkeeping storage inside `id`/`Roc` save-state envelopes so user preferences never collide with leaderboard/replay state.

## 6. Primary Sources & References

- [`MiSTer-devel/Arcade-SegaSystem32_MiSTer` — SystemVerilog FPGA Core & Technical Notes (Nov–Dec 2026)](https://github.com/MiSTer-devel/Arcade-SegaSystem32_MiSTer)
- [MAME `src/mame/sega/segas32.cpp` Driver Source](https://github.com/mamedev/mame/blob/master/src/mame/sega/segas32.cpp)
- [r/decomps — _OutRunners (1992, Sega System Multi 32): Full Decompilation to C, Verified Frame-by-Frame Against MAME_ (Oct 31, 2026)](https://www.reddit.com/r/decomps/comments/1xjtaxm/outrunners_1992_arcade_sega_system_multi_32_full/)
- [Arcade Database — _OutRunners (World)_ (`orunners`, Multi 32 Specs)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=orunners)
- [Arcade Database — _Golden Axe: The Revenge of Death Adder_ (`ga2`)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=ga2)
- [Arcade Database — _Air Rescue_ (`arescue`, Dual-Screen 416×224)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=arescue)
- [Arcade Database — _Alien3: The Gun_ (`alien3`)](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=alien3&back_games=alien3j;&search_id=)
- [HFSPlay — Sega System 32 Hardware Specifications](https://db.hfsplay.fr/systems/74072-sega-system-32?lang=en)
- [Twin Galaxies — MAME `segas32.cpp` / `ga2` Driver Evolution Log](https://twingalaxies.com/records/voting-performances/193115-mame-golden-axe-the-revenge-of-death-adder-world-points-single-player-only-799-salim-farhat)
