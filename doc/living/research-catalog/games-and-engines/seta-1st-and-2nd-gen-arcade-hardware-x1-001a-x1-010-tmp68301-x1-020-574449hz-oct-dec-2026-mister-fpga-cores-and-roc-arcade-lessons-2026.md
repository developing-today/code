# Seta 1st- & 2nd-Generation Arcade Hardware (`X1-001A`, `X1-010`, `TMP68301` & `X1-020`) — `57.4449 Hz` Timing, Oct–Dec 2026 MiSTer FPGA Cores, and ROC Arcade Lessons

- **Catalog Lane**: `games-and-engines` (Research Library Lane 1)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`, `Refs #28437` (ROC Arcade Catalog)
- **Primary Targets**: `doc/roc-arcade-program/` (non-60 Hz VRR pacing, sprite-composed tilemaps, wavetable/PCM audio mixers, deterministic hardware-oracle testing, rotary & lightgun input abstraction)

---

## 1. Executive Summary

Between 1987 and 2002, Seta Corporation (in partnership with Allumer) produced two influential 68000-based arcade hardware families—**Seta 1st-Generation** (`seta/seta.cpp` and `seta/downtown.cpp` in MAME: _Twin Eagle_, _Caliber 50_, _DownTown_, _Thundercade_, _Daioh_, _Gundhara_, _Blandia_, _Zombie Raid_) and **Seta 2nd-Generation** (`seta/seta2.cpp`: _Guardians / Denjin Makai II_, _Penguin Brothers_, _Mobile Suit Gundam: EX Revue_, _Wing Shooting Championship_, _Trophy Hunting_). Both families share Seta's distinctive **Allumer `X1-010` 16-voice stereo 8-bit PCM/wavetable sound chip** and unconventional sprite-driven video architectures.

In September–December 2026, Seta hardware experienced a major FPGA preservation milestone on MiSTer DE10-Nano across three newly published cores:

1. **[`ppriest/Arcade-Seta_MiSTer`](https://github.com/ppriest/Arcade-Seta_MiSTer)** (`20260911`–`20261027`, updated Dec 14, 2026): Covers all 20 `seta.cpp` sets, delivers the **first FPGA implementation of the `X1-010` sound chip**, fixes true 180° flip-screen rotation (where MAME diverges by 128 px / 8 lines), and queues tile VRAM writes to vblank with CPU-read stalls so _Blandia_ passes VRAM diagnostics and _Gundhara_ renders without corrupt tiles.
2. **[`ppriest/Arcade-SetaDowntown_MiSTer`](https://github.com/ppriest/Arcade-SetaDowntown_MiSTer)** (`20261027`, split out Oct 27, 2026): Covers the `downtown.cpp` dual-CPU (`68000` + `W65C02`) boards with dedicated rotary-joystick / GRS Super Joystick keystroke support (`39 ms` step rate) for _DownTown_ and authentic PCB-verified sprite timing.
3. **[`decoryah/Arcade-Seta2_MiSTer`](https://github.com/decoryah/Arcade-Seta2_MiSTer)** (`20261020`–`20261021`, built against MAME `0.289`; alongside [`kandowontu2/Arcade-GundamEX_MiSTer`](https://github.com/kandowontu2/Arcade-GundamEX_MiSTer/blob/main/UPSTREAM.md)): Emulates `TMP68301` + `X1-020`/`DX-101` + `X1-010` by compiling **three separate `.rbf` cores from one RTL tree (`seta2`, `seta2grd`, `seta2pen`)—one per board dot clock**—so RetroTINK 4K DV1 Direct Video samples integer-locked pixels, while DDR3 fast-loading (`address="0x30000000"`) streams up to **41 MB** ROMs in ~1 second.

---

## 2. Hardware Architecture & Evolution

| Subsystem                | Seta 1st-Gen (`downtown.cpp`)                                                                                | Seta 1st-Gen (`seta.cpp`)                                                                | Seta 2nd-Gen (`seta2.cpp`)                                                                                |
| :----------------------- | :----------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **Era / Lifespan**       | 1987–1990                                                                                                    | 1988–1995                                                                                | 1994–2002                                                                                                 |
| **Main CPU**             | Motorola `68000`                                                                                             | Motorola `68000`                                                                         | Toshiba `TMP68301` (`68000` core + on-chip timers, native `16.27 MHz`; `32.5304 MHz` / `50.0000 MHz` osc) |
| **Sub / Sound CPU**      | `W65C02` sub-CPU                                                                                             | Board-dependent (`65C02` / `68000`-driven)                                               | Integrated `TMP68301` timers drive music tempo                                                            |
| **Video Chipset**        | `X1-001A`/`X1-002A` sprites + `X1-012` tilemaps + `X1-007` sync                                              | `X1-001A`/`X1-002A` sprites ("floating tilemap" via sprites) + `X1-007` sync             | `X1-020` / `DX-101` unified sprite/tile/raster video chip                                                 |
| **Audio Chip**           | Seta/Allumer `X1-010` (or FM/ADPCM on earliest sets)                                                         | Seta/Allumer `X1-010` (16-voice stereo 8-bit PCM/wavetable)                              | Seta/Allumer `X1-010` (16-voice stereo 8-bit PCM/wavetable)                                               |
| **Video Timing (PCB)**   | `8 MHz` dot clock (`16 MHz / 2`), `512` dots/line, `272` lines → `15.6250 kHz` HSync, **`57.4449 Hz`** VSync | `57.4449 Hz` calculated (_Daioh_ PCB measured **`57.42 Hz`**)                            | Per-board dot clocks (requires 3 separate DV1-locked MiSTer `.rbf` builds)                                |
| **Input / NVRAM**        | `X1-004` I/O, rotary sticks (_DownTown_)                                                                     | `X1-004` I/O, `X1-005`/`X1-009` NVRAM, lightgun (_Zombie Raid_), 6-btn (_Daioh_ US)      | Serial EEPROM (`eepromser`), lightguns (_Wing Shooting_, _Trophy Hunting_), Mahjong panel                 |
| **Representative Games** | _Twin Eagle_, _Caliber 50_, _DownTown_, _Thundercade_                                                        | _Daioh_, _Gundhara_, _Blandia_, _Zombie Raid_, _Mobile Suit Gundam_, _Quiz Kokology 1–2_ | _Guardians (Denjin Makai II)_, _Penguin Brothers_, _Gundam EX Revue_, _Mahjong Yonshimai_                 |

_Sources: [ppriest/Arcade-Seta_MiSTer](https://github.com/ppriest/Arcade-Seta_MiSTer), [ppriest/Arcade-SetaDowntown_MiSTer](https://github.com/ppriest/Arcade-SetaDowntown_MiSTer), [decoryah/Arcade-Seta2_MiSTer](https://github.com/decoryah/Arcade-Seta2_MiSTer), [MAME `seta2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/seta/seta2.cpp), [Luca's MAME Drivers](https://www.lucaelia.com/mame.php/drivers), [vgmrips Seta X1-010](https://vgmrips.net/wiki/Seta_X1-010)._

---

## 3. Subsystem Deep Dives & Design Trade-Offs

### 3.1 `X1-001A` / `X1-002A` Sprite-Composed "Floating Tilemaps"

Unlike contemporaries that dedicated separate silicon to 2–4 scrolling tilemap planes plus an OAM sprite generator, Seta 1st-Gen's `X1-001A` + `X1-002A` chipset builds large scrolling layers and "floating tilemaps" directly out of sprite primitives (supplemented by `X1-012` tilemaps on `downtown.cpp` boards).

- **Trade-off**: Eliminating rigid tilemap hardware let game programmers construct arbitrarily layered parallax and rotating/scrolling playfields out of a single graphics pipeline, at the cost of tight vblank sprite-list copy budgets.
- **Authentic PCB failure mode (_Thundercade_)**: _Thundercade_'s vblank handler copies only half its sprite list to sprite RAM each frame while rebuilding the list between copies, causing sprite RAM to hold two generations simultaneously and visibly flicker in attract mode on real PCBs—verified by `ppriest` against PCB recordings and preserved faithfully rather than "patched out" ([Arcade-SetaDowntown_MiSTer](https://github.com/ppriest/Arcade-SetaDowntown_MiSTer)).

### 3.2 Seta / Allumer `X1-010` 16-Voice Wavetable & PCM Synth

Designed by Allumer and manufactured with Seta (post-1990 silicon typically carries Allumer markings), the **`X1-010`** ran across 14 years of arcade boards (1988's _Twin Eagle_ through 2002's _Trophy Hunting - Bear & Moose_) ([vgmrips Seta X1-010](https://vgmrips.net/wiki/Seta_X1-010)):

- **Capabilities**: **16 voices** mixed to **2 stereo channels**, each selectable between **8-bit PCM sample playback** and **wavetable synthesis** (using on-chip RAM waveforms + programmable envelopes). Supported in the VGM logging specification since `v1.71`.
- **Hardware constraints**: 4-bit volume/envelope registers, 8-bit PCM sample frequency register, and 8-bit PCM start/loop/end registers forcing **4,096-byte sample alignment** in ROM.
- **FPGA breakthrough (2026)**: Until `ppriest`'s 2026 Seta cores, no public FPGA implementation of the `X1-010` existed; `ppriest` and `decoryah` verified their Verilog `X1-010` implementations sample-by-sample against MAME's C++ mixer.

### 3.3 `57.4449 Hz` Non-60 Hz Video Timing & Multi-Clock DV1 Discipline

Seta 1st-Gen boards derive all video timing from a `16 MHz` master oscillator divided by 2 (`8 MHz` dot clock), `512` dots per scanline (`15.6250 kHz` HSync), and `272` lines per frame → **`57.4449 Hz`** VSync—confirmed directly on _Caliber 50_ PCB hardware (`X1-007` pins 22–23, measured by Guru) and matching _Daioh_'s `57.42 Hz` PCB measurement.

- On fixed `60.0 Hz` LCDs without Variable Refresh Rate (VRR), `57.4449 Hz` drops ~`2.55` frames every second unless buffered or sped up by `4.4%` (which shifts `X1-010` pitch unless audio is resampled).
- On Seta 2nd-Gen, different boards run distinct dot clocks. `decoryah/Arcade-Seta2_MiSTer` solves RetroTINK 4K DV1 sampling jitter by compiling three dedicated bitstreams (`seta2`, `seta2grd`, `seta2pen`) where each machine clock is an exact integer multiple of its board's dot clock, and renders each scanline just ahead of the beam with live palette lookups so _Guardians_' raster-interrupt scenes render cleanly ([Arcade-Seta2_MiSTer](https://github.com/decoryah/Arcade-Seta2_MiSTer)).

### 3.4 Decoupled CPU Overclocking (`TMP68301` Turbo)

In `Arcade-Seta2_MiSTer`, optional `68000` Turbo modes (`20.33 MHz` and `22.36 MHz` vs. native `16.27 MHz`) accelerate only CPU execution while keeping the `X1-010` audio clock, `TMP68301` peripheral timers (which pace _Guardians_' music tempo), and video refresh locked to native board rates—eliminating slowdown without breaking audio pitch or music tempo.

---

## 4. Preservation State, Benchmarks & Cross-Platform / Wasm Implications

- **MAME vs. MiSTer FPGA oracle methodology (2026)**: Both `ppriest` and `decoryah` used MAME (`0.287`–`0.289`) as a trace-level simulation oracle (diffing CPU traces, video renders, and `X1-010` mixer output), while overriding MAME where PCB hardware disagrees (e.g., Seta 1st-Gen 180° flip-screen offset and `57.4449 Hz` timing vs. unverified `60 Hz` placeholders in older `seta.cpp` entries).
- **DDR3-to-SDRAM fast loading**: Seta 2nd-Gen ROMs reach **41 MB**; using MiSTer's `address="0x30000000"` MRA attribute copies the entire image into HPS DDR3 in ~1 second before DMAing graphics into SDRAM—a pattern directly applicable to large-asset retro runtimes.
- **Cross-platform / Wasm / Android**:
  - Software emulation via MAME (`seta.cpp`, `seta2.cpp`, `ssv.cpp`) and FinalBurn Neo runs comfortably on ARM64 Android and Wasm/WebAudio, though `57.4449 Hz` pacing requires dynamic audio rate control (like RetroArch's DRC or VRR/FreeSync displays) to avoid periodic scroll hitching.
  - Emulating rotary sticks (_DownTown_) and lightguns (_Zombie Raid_, _Wing Shooting_, _Trophy Hunting_) across gamepads, touchscreens, and mice requires explicit mode switching (`Auto` / `Aim` / `D-pad` + persisted `.nvm` calibration), as pioneered in `ppriest`'s and `decoryah`'s 2026 OSD designs.

---

## 5. Concrete Lessons for ROC Arcade (`#28437`)

1. **First-class non-60 Hz VRR & DRC timing**: Seta's `57.4449 Hz` joins Data East DECO32 (`57.7 Hz`), Capcom CPS3 (`59.599 Hz`), and CAVE CV1000 (`60.018 Hz`) as proof that `doc/roc-arcade-program/` must treat fractional refresh rates as a first-class host contract (VRR presentation + dynamic audio resampling, never hardcoded `16.666 ms` sleeps).
2. **Decoupled simulation vs. audio-timer clocks**: `Arcade-Seta2_MiSTer`'s separation of `68000` execution speed from `TMP68301` music timers and `X1-010` audio clocks is a clean blueprint for ROC Arcade fast-forward / slowdown-mitigation modes that never warp audio pitch or rhythm.
3. **Wavetable + 8-bit PCM voice mixer**: An `X1-010`-inspired 16-voice stereo wavetable/PCM synth (4-bit envelopes, small RAM wavetables, aligned PCM banks) is a compact, deterministic, zero-external-DSP audio backend candidate for Roc fantasy-console cartridges in Wasm and native hosts.
4. **Trace-oracle verification for ROC Arcade runtimes**: `ppriest`'s and `decoryah`'s discipline—diffing CPU traces, framebuffers, and audio mixer outputs against a golden reference while documenting explicit divergences in `MAME_DIVERGENCE.md`—maps directly onto deterministic headless golden-frame/golden-audio CI tests for ROC Arcade cartridges.
5. **Specialized peripheral profiles**: Adopting `ppriest`'s `Auto` / `Aim` / `D-pad` lightgun mapping and discrete rotary-step profiles (`39 ms` keystroke cadence) gives ROC Arcade clean, portable abstractions for lightgun and rotary-stick arcade genres on desktop, handheld, and Android.

---

## 6. Related Catalog Articles

- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)
- [Capcom CPS-3 Arcade Hardware (`59.599 Hz`, Jotego `JTCPS3` MiSTer FPGA 2026)](./capcom-cps3-arcade-hardware-architecture-sh2-simm-suicide-decryption-59599hz-timing-jotego-jtcps3-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [CAVE CV1000 SH-3 Danmaku Hardware (`60.018 Hz`, Blitter Slowdown)](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
- [Data East DECO32 Arcade Hardware (`57.7 Hz`, Jul–Nov 2026 MiSTer FPGA DDR3 Sprite Split)](./data-east-deco32-arcade-hardware-architecture-deco156-encrypted-arm-708mhz-de99-ace-alpha-blender-577hz-jul-nov-2026-mister-fpga-ddr3-sprite-split-and-roc-arcade-lessons-2026.md)
- [Atari Lynx (1989) Architecture — Variable Refresh, Sprite Scaling & MiSTer FPGA](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md)
- [Bandai WonderSwan Color / SwanCrystal (`75 Hz`, Dual Orientation & MiSTer FPGA)](./bandai-wonderswan-color-swancrystal-1999-2002-handheld-architecture-nec-v30mz-aswan-sphinx-dual-orientation-75hz-mister-fpga-ares-wonderful-toolchain-and-roc-arcade-lessons-2026.md)

---

## 7. Primary Citations

1. `ppriest` — [`Arcade-Seta_MiSTer` (`seta.cpp` MiSTer FPGA core, Sep–Dec 2026)](https://github.com/ppriest/Arcade-Seta_MiSTer)
2. `ppriest` — [`Arcade-SetaDowntown_MiSTer` (`downtown.cpp` MiSTer FPGA core, Oct 2026)](https://github.com/ppriest/Arcade-SetaDowntown_MiSTer)
3. `decoryah` — [`Arcade-Seta2_MiSTer` (`seta2.cpp` MiSTer FPGA core, Oct 2026)](https://github.com/decoryah/Arcade-Seta2_MiSTer)
4. `kandowontu2` — [`Arcade-GundamEX_MiSTer` `UPSTREAM.md` (MAME `0.287` `seta2.cpp` / `x1_020_dx_101.cpp` / `tmp68301.cpp`)](https://github.com/kandowontu2/Arcade-GundamEX_MiSTer/blob/main/UPSTREAM.md)
5. MAME Project — [`src/mame/seta/seta2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/seta/seta2.cpp) & [Luca's MAME Drivers (`seta.cpp` / `x1_001.cpp` / `x1_012.cpp`)](https://www.lucaelia.com/mame.php/drivers)
6. VGMRips Wiki — [Seta `X1-010` 16-Voice PCM / Wavetable Sound Chip](https://vgmrips.net/wiki/Seta_X1-010)
