# Namco System 2 Arcade Hardware Architecture (1987–1993): Dual MC68000, C102/C169 ROZ Affine Layer, C45 Road, C140 24-Channel PCM, 60.606 Hz Timing, Nov 2026 MiSTer FPGA 5-Bitstream Core & ROC Arcade Lessons

- **Slug**: `namco-system-2-arcade-hardware-architecture-dual-68000-c102-c169-roz-c140-pcm-60606hz-nov-2026-mister-fpga-savestates-mame-decaps-and-roc-arcade-lessons-2026`
- **Lane**: Research Library Lane 1 — Games & Engines (`research-library-lane1-b185-v1`)
- **Status**: `r1` (deep dive — bridges [Namco System 1](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md) and [Namco System 22](./namco-system-22-and-super-system-22-arcade-hardware-architecture-68020-tms32025-evans-sutherland-tr3-c352-599hz-mame-namcos22-and-roc-arcade-lessons-2026.md))
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-06-30`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary Sources**:
  - [MAME `src/mame/namco/namcos2.cpp` Driver (GitHub, Dec 2026 C140 divider fix `62b5923`)](https://github.com/mamedev/mame/blob/master/src/mame/namco/namcos2.cpp)
  - [MAME PR #39211 — Emulate C102 (ROZ) and C146 (Sprite Line Buffer) from Decapping](https://github.com/mamedev/mame/actions/runs/35116231565)
  - [`kuzearcade/Arcade-NamcoSystem2_MiSTer` (v2026-11-17.3, 5-Bitstream MiSTer FPGA Core)](https://github.com/kuzearcade/Arcade-NamcoSystem2_MiSTer)
  - [`kuzearcade/kuzecores` MiSTer FPGA Downloader Database](https://github.com/kuzearcade/kuzecores)
  - [Arcade Database (`adb.arcadeitalia.net`) — Metal Hawk / Namco System 2](https://adb.arcadeitalia.net/dettaglio_mame.php?game_name=metlhawk)
  - [Arcade-History — Assault (1988, Namco System 2)](https://www.arcade-history.com/game/122/assault)

## Executive Summary

Introduced in **1987** with _Final Lap_ and actively produced through **1993** (_Suzuka 8 Hours 2_, _Super World Stadium '93_), **Namco System 2** is Namco's modular 16-bit 2D/pseudo-3D arcade platform linking the 8-bit triple-6809 [Namco System 1](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md) to the polygon-accelerated System 21 and [Namco System 22](./namco-system-22-and-super-system-22-arcade-hardware-architecture-68020-tms32025-evans-sutherland-tr3-c352-599hz-mame-namcos22-and-roc-arcade-lessons-2026.md). Rather than a single monolithic PCB, System 2 pairs a standardized **dual-MC68000 CPU/sound/tilemap motherboard** with interchangeable **custom video daughterboards** (ROZ affine rotation/zoom in _Assault_ and _Metal Hawk_, C45 road generators in _Final Lap_ and _Four Trax_, and late-generation C355 sprite boards in _Steel Gunner_, _Suzuka 8 Hours_, and _Lucky & Wild_).

In **late 2026**, two preservation milestones transformed System 2's engineering reference status:

1. **MAME `namcos2.cpp` Silicon Verification (Late 2026)**: Decapping-driven emulation of the **C102 ROZ** and **C146 sprite line-buffer** ASICs alongside a **December 2026 C140 PCM clock-divider fix** (`62b5923`, correcting the 2nd-stage divider from 384 to 288 where `6 * 384 = 8 * 288`).
2. **Full 61-Set MiSTer FPGA Core (`kuzearcade/Arcade-NamcoSystem2_MiSTer`, Nov 17, 2026 `v2026-11-17.3`)**: A GPL-3.0, MAME-trace-verified Cyclone V FPGA implementation covering all **28 parent games (61 MAME sets)** across **five specialized bitstreams (`STD`, `MH`, `SG`, `SZ`, `LW`)** with **whole-board hardware savestates** (0.1 s save / 0.15 s load) and deterministic cache-stall lockstep across all four CPUs.

## Hardware Architecture & Modular Board Taxonomy

### Common CPU, I/O & Audio Motherboard

| Subsystem                     | Silicon / Specification                                                                                       | Verified Clock & Architectural Notes                                                                                                                                                                                                                                                 |
| :---------------------------- | :------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Master & Slave CPUs**       | `2× Motorola MC68000` (16/32-bit)                                                                             | **`12.288 MHz`** each (derived from `49.152 MHz` master oscillator). Master handles game loop, I/O, and sound dispatch; Slave handles geometry, road/ROZ math, and sprite-list preparation via shared RAM and inter-CPU IRQ registers (`0x1C4xxx`–`0x1D4000` in MAME `namcos2.cpp`). |
| **Sound CPU**                 | `Motorola MC68B09`                                                                                            | **`2.048 MHz`** (in MiSTer/MAME `namcos2.cpp` bus clock; some catalogs quote 3.072 MHz) driving both FM and PCM chips.                                                                                                                                                               |
| **I/O & Analog MCU**          | `Namco C65` (Hitachi HD63705 @ **`2.048 MHz`**) or `Namco C68` (Mitsubishi M37450 740-core @ **`8.192 MHz`**) | Polls digital sticks, twin-stick _Assault_ tank controls, analog steering wheels/pedals (_Final Lap_, _Suzuka 8 Hours_), altitude levers (_Metal Hawk_), and light guns (_Steel Gunner_, _Lucky & Wild_), offloading polling jitter from the 68000s.                                 |
| **FM Synthesis**              | `Yamaha YM2151` (OPM) + `YM3012` stereo DAC                                                                   | `3.57958 MHz` — 8-channel, 4-operator FM synthesis.                                                                                                                                                                                                                                  |
| **Custom PCM Audio**          | `Namco C140` + `LC7880` DAC                                                                                   | **24-channel stereo PCM** (~21.39 kHz / 42.78 kHz internal rate depending on divider stage; Dec 2026 MAME commit `62b5923` fixed the 2nd-stage divider to 288).                                                                                                                      |
| **Cabinet Link (Unemulated)** | `Namco C139` Serial I/F CPU                                                                                   | Multi-cabinet link hardware used by _Final Lap 1–3_, _Four Trax_, and _Suzuka 8 Hours_ for up to 8-player head-to-head play. Currently unemulated in both MAME and MiSTer.                                                                                                           |
| **Video Timing & Palette**    | `288×224` (H) or `224×288` (V) active (`384×264` total)                                                       | **`60.606 Hz`** vertical refresh (matching Namco System 1); **24-bit RGB** color space with 64 KB palette RAM (8,192–16,384 simultaneous colors, up to 32,768 with hardware shadow/highlight).                                                                                       |

### Custom Video Chipset & Five Daughterboard Variants

System 2's motherboard carries the **C123 / C145** tilemap generator (**3 scrolling `512×512`** layers, **1 scrolling `512×256`** layer, and **2 fixed `288×224`** HUD/text layers) plus the **C116** screen waveform generator and **C156** pixel priority combiner. Daughterboards specialize the sprite, affine, and road pipelines:

1. **Standard (`STD`) — C106/C134/C135/C146 Line-Buffered Zooming Sprites + C102 ROZ (or C45 Road)**:
   - Up to **127–128 sprites** on screen (`8×8` to `64×64`, 2,048 in sprite RAM across 16 banks), hardware X/Y zoom, line-buffered by **C146**.
   - **C102 ROZ** provides a full-screen hardware **Rotation/Zoom** affine tilemap layer (_Assault_, _Ordyne_, _Phelios_, _Valkyrie no Densetsu_, _Burning Force_, _Marvel Land_, _Rolling Thunder 2_, _Dragon Saber_) — shipping two years before SNES Mode 7.
   - Racing variants (_Final Lap 1–3_, _Four Trax_, _Dirt Fox_) swap or pair the **C45 Land/Road Generator** + **C107** road line buffer.
2. **Metal Hawk (`MH`) — Standard Sprites + C169 Enhanced ROZ**: Dedicated C169 affine layer supporting _Metal Hawk_'s continuous altitude zoom and 360-degree scrolling terrain.
3. **Steel Gunner (`SG`) — C355 Next-Gen Sprites**: Upgrades the sprite pipeline to Namco's **C355** object chip (later shared with NB-1/System FL) for high-throughput light-gun gallery scaling (_Steel Gunner 1 & 2_).
4. **Suzuka 8 Hours (`SZ`) — C355 Sprites + C45 Road**: Combines C355 sprite scaling with C45 road projection for motorcycle racing (_Suzuka 8 Hours 1 & 2_).
5. **Lucky & Wild (`LW`) — C355 Sprites + C45 Road + C169 ROZ**: The maximal System 2 configuration combining all three specialized video subsystems simultaneously (driving + dual light guns).

## Late-2026 Preservation: MAME Decapping & MiSTer FPGA 5-Bitstream Engineering

### MAME `namcos2.cpp` Silicon Verification (Late 2026)

- **C102 & C146 Decapping (`mamedev/mame` PR #39211)**: Replaces behavioral approximations of the C102 ROZ memory controller and C146 sprite line-buffer steering with logic derived from silicon decapping.
- **C140 PCM Divider Fix (`62b5923`, Dec 2026)**: Corrects the C140 2nd-stage clock divider from `384` to `288` (`6 * 384 = 8 * 288`), tightening sample pitch and DMA timing accuracy across System 2 and System 21.

### MiSTer FPGA (`kuzearcade/Arcade-NamcoSystem2_MiSTer`, `v2026-11-17.3`)

Because Cyclone V (`5CSEBA6U23I7` on DE10-Nano) cannot fit all System 2 video daughterboards simultaneously, the core compiles **five bitstreams** from one SystemVerilog tree, all closing timing at `clk_sys = 49.152 MHz` and `clk_sd = 98.304 MHz`:

| Bitstream         | Daughterboard Mix                                        | Sets |       ALMs       |      M10K BRAM       | DSP | Architecture Trade-Off                                                                  |
| :---------------- | :------------------------------------------------------- | :--: | :--------------: | :------------------: | :-: | :-------------------------------------------------------------------------------------- |
| **`NamcoS2_STD`** | Standard sprites + ROZ; Final Lap / Four Trax + C45 road |  49  |   37,748 (90%)   |   547 / 553 (99%)    | 71  | On-chip work RAMs; C65 + C68 MCUs                                                       |
| **`NamcoS2_MH`**  | Standard sprites + C169 ROZ (_Metal Hawk_)               |  2   |   37,987 (91%)   |   517 / 553 (93%)    | 68  | Dedicated C169 affine matrix path                                                       |
| **`NamcoS2_SG`**  | C355 sprites (_Steel Gunner 1 & 2_)                      |  4   |   38,027 (91%)   |   497 / 553 (90%)    | 73  | C355 object pipeline + light-gun crosshair OSD                                          |
| **`NamcoS2_SZ`**  | C355 + C45 road (_Suzuka 8 Hours 1 & 2_)                 |  4   |   37,817 (90%)   |   491 / 553 (89%)    | 74  | Work RAMs & C139 RAM moved to SDRAM behind small caches; C65 omitted (all sets use C68) |
| **`NamcoS2_LW`**  | C355 + C45 road + C169 ROZ (_Lucky & Wild_)              |  2   | **41,187 (98%)** | **551 / 553 (100%)** | 78  | Peak DE10-Nano utilization; work RAMs in SDRAM; C65 omitted                             |

**Three standout engineering patterns in the MiSTer core**:

1. **Lockstep Cache-Stall Determinism**: A single SDRAM cache miss freezes **all four CPUs** (Master 68000, Slave 68000, 6809, and C65/C68 MCU) simultaneously so SDRAM latency never perturbs inter-CPU timing or triggers race conditions in dual-68000 shared RAM.
2. **Whole-Board Hardware Savestates (~0.1 s save / ~0.15 s load)**: Parks both 68000s and the 6809 at clean instruction boundaries, snapshots every MCU register and all RAMs (including SDRAM-backed work RAM on `SZ`/`LW`), and restarts YM2151 voices from registers while holding video output.
3. **Measured Milestone Gating (`M1`–`M6`)**: Every behavioral claim is verified against a pinned MAME commit (`deps.lock`) via automated video-state diffing (`M1`) and full bus-trace comparison (`M2`) rather than visual eyeballing.

## Failure Modes & Preservation Caveats

- **C139 Serial Cabinet Link Gap**: Neither MAME nor MiSTer emulates the C139 multi-cabinet serial link yet, restricting _Final Lap 1–3_, _Four Trax_, and _Suzuka 8 Hours_ to single-cabinet play.
- **Analog & Twin-Stick Input Mapping Drift**: _Assault_'s dual 4-way tank sticks, _Metal Hawk_'s altitude lever, and _Lucky & Wild_'s simultaneous P1 steering + light-gun aiming require explicit per-game control contracts (otherwise dual-stick/wheel games become unplayable on standard gamepads).
- **Non-Integer `60.606 Hz` Refresh Pacing**: Like Namco System 1, System 2's `60.606 Hz` refresh (~1% faster than 60.000 Hz) causes periodic audio buffer underruns or micro-stutter on fixed-60 Hz displays unless VRR/FreeSync or dynamic rate control is enabled.
- **License Boundary**: `Arcade-NamcoSystem2_MiSTer` is **GPL-3.0** (incorporating `fx68k`, `JT51`, `jt680x`, `jtframe_sdram64`), while MAME `namcos2.cpp` is **BSD-3-Clause** (within MAME's GPL-2.0+ aggregate). ROC Arcade must treat both strictly as architectural and behavioral references, never copying GPL RTL/code into permissively licensed repos.

## Concrete Lessons for ROC Arcade (`#28437`) & `developing-today/code`

1. **First-Class 2D Affine ROZ Layer Contract**: System 2 proves that a single hardware-style **affine 2×2 matrix + origin/scroll tilemap layer** (C102/C169 ROZ) unlocks entire genres (_Assault_ tank combat, _Metal Hawk_ altitude zoom, _Burning Force_ pseudo-3D scaling) without a full 3D scene graph. Exposing a deterministic fixed-point affine tilemap pass in the ROC Arcade `wgpu` host gives pure-Roc games high-impact rotation/zoom with minimal host ABI surface.
2. **Per-Game Control-Scheme Manifests**: Borrow `Arcade-NamcoSystem2_MiSTer`'s explicit per-set control declarations (hiding unread buttons and declaring twin-stick, analog-wheel, or light-gun modes in metadata) for `doc/roc-arcade-program/` game manifests so Launchpad/Android/gamepad overlays auto-configure cleanly.
3. **Instruction-Boundary Snapshot Discipline**: The MiSTer core's lockstep CPU-freeze + whole-board savestate architecture mirrors ROC Arcade's pure-state snapshot contract: pausing all simulation actors at deterministic tick boundaries guarantees <150 ms save/load and rollback netplay without desyncs.
4. **Trace-Gated Verification (`M1`–`M6`)**: Adopt MAME-style golden-frame + deterministic bus/event-trace regression gates in ROC Arcade CI so renderer or audio-mixer refactors cannot silently drift timing or pixel output.
5. **Distinction Between Verified Facts & Estimates**: All clock frequencies (`49.152 MHz` sys / `12.288 MHz` 68000s / `2.048 MHz` 6809 & C65 / `8.192 MHz` C68), Cyclone V ALM/M10K utilization figures, 61-set / 5-bitstream counts, savestate timings (`0.1 s` / `0.15 s`), and Dec 2026 MAME C140/C102/C146 changes are **verified from primary repository documentation**; ROC Arcade host-ABI recommendations are **architectural synthesis**.

## Cross-References

- [Namco System 1 Arcade Hardware Architecture](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md)
- [Namco System 22 & Super System 22 Arcade Hardware Architecture](./namco-system-22-and-super-system-22-arcade-hardware-architecture-68020-tms32025-evans-sutherland-tr3-c352-599hz-mame-namcos22-and-roc-arcade-lessons-2026.md)
- [Sega Super Scaler (OutRun, X-Board, Y-Board) Arcade Hardware](./sega-super-scaler-outrun-x-board-y-board-arcade-hardware-dual-triple-68000-road-sprite-asics-segapcm-cannonball-jtoutrun-fpga-and-roc-arcade-lessons-2026.md)
- [Sega System 16 / 16A / 16B Arcade Hardware](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
- [Taito F3 Package System Arcade Hardware](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
- [Konami System GX Arcade Hardware Architecture](./konami-system-gx-arcade-hardware-architecture-68ec020-k056832-k055555-k054338-tms57002-59185hz-oct-2026-mister-fpga-and-roc-arcade-lessons-2026.md)
- [MiSTer FPGA vs. Software Emulation: Arcade Latency & Cycle Accuracy](./mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md)
- [MAME `0.285`–`0.289` & FBNeo / Fightcade 2026](./mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md)
