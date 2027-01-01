# Taito F2 System Arcade Hardware Architecture (`68000` 12 MHz, `TC0100SCN`/`TC0200OBJ`/`TC0360PRI`, `YM2610`, `Arcade-TaitoF2_MiSTer`, `spelunkomp` 2026 & ROC Arcade Lessons)

- **Catalog lane**: Games & Engines (Lane 1 — ROC Arcade Catalog `#28437`)
- **Batch**: `research-library-lane1-b208-v1`
- **Status**: `r2` deep-dive reference (verified against MAME `src/mame/taito/taito_f2.cpp`, `MiSTer-devel/Arcade-TaitoF2_MiSTer`, and `tmcleroy/spelunkomp` Dec 26, 2026 static-translation timing study as of December 2026)
- **Scope**: **Taito F2 System (1988–1994)** — modular `68000` (12 MHz) + `Z80` + `YM2610` (OPNB) arcade family with composable Taito custom graphics ASICs (`TC0100SCN`, `TC0200OBJ`, `TC0360PRI`, `TC0260DAR`, optional `TC0280GRD`/`TC0430GRW` ROZ or `TC0480SCP` 4-layer tilemap) powering _Gun Frontier_, _Metal Black_, _Liquid Kids_, _Growl_, _Pulirula_, _Don Doko Don_, and _Drift Out_ — contrasted against [Taito F3 Package System](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md), [Sega System C & System C-2](./sega-system-c-and-system-c2-arcade-hardware-architecture-315-5313-vdp-ym3438-upd7759-expanded-palette-mister-fpga-2026-and-roc-arcade-lessons-2026.md), and [Sega System 32 & Multi 32](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

The **Taito F2 System** (`1988`–`1994`, `320×224 @ 60.06 Hz`) bridged Taito's late-1980s discrete boards and the cartridge-based **Taito F3 Package System**. Rather than a single frozen motherboard, F2 was a **modular ASIC architecture**: a 12 MHz **Motorola 68000** main CPU, a **Zilog Z80** driving a **Yamaha `YM2610` (OPNB)** via Taito's **`TC0140SYT`** sound-comms chip, and a mix-and-match set of Taito custom video chips (`TC0100SCN` tilemaps, `TC0200OBJ` scaling sprites, `TC0360PRI` 3-input priority/blending mixer, `TC0260DAR` palette/DAC, plus optional `TC0280GRD`/`TC0430GRW` rotate-zoom layers or 4-layer `TC0480SCP`) with per-game shuffled memory maps ([MAME `taito_f2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/taito/taito_f2.cpp); [`MiSTer-devel/Arcade-TaitoF2_MiSTer`](https://github.com/MiSTer-devel/Arcade-TaitoF2_MiSTer)).

Its MiSTer FPGA implementation (**`MiSTer-devel/Arcade-TaitoF2_MiSTer`**) became the upstream foundation for subsequent Taito FPGA preservation (including `Arcade-TaitoB_MiSTer`), while a **December 2026 static binary-translation timing audit (`tmcleroy/spelunkomp`)** on _Gun Frontier_ (`1990`) quantified just how tight F2's VBlank sprite-latch timing is: a single ~200-cycle late sprite write near blanking at frame `1,457` causes deterministic run divergence ([`spelunkomp/docs/TAITOF2.md`, Dec 26, 2026](https://github.com/tmcleroy/spelunkomp/blob/main/docs/TAITOF2.md)).

For **ROC Arcade (`#28437`)**:

- **Composable Render-Pipeline Model**: Taito F2's separation of concerns—tilemap generators (`TC0100SCN`/`TC0480SCP`), scaling sprite engine (`TC0200OBJ`), optional affine ROZ plane (`TC0430GRW`), and dedicated priority/blend compositor (`TC0360PRI`)—maps cleanly onto a modular, declarative ROC Arcade GPU compositor.
- **Strict Frame-Boundary Latching for Deterministic Replays**: Avoid racing VBlank mid-frame writes (the exact _Gun Frontier_ `1,457`-frame divergence hazard); ROC Arcade cartridges should commit sprite/tile state atomically at fixed tick boundaries (`60.0 Hz` / `60.06 Hz` logical step).

---

## 2. Core Hardware Architecture & Modular Expansion Chips

| Subsystem              | Chip / Spec                                                         | Role & Per-Board Expansion Variants                                                                               |
| :--------------------- | :------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------- |
| **Main CPU**           | Motorola `68000` @ **12 MHz**                                       | Game logic + sprite/tile RAM updates; memory map shuffled per PCB                                                 |
| **Audio Subsystem**    | Zilog `Z80` + **`YM2610` (OPNB)** + `TC0140SYT`                     | 4-ch FM + 6-ch ADPCM-A + 1-ch ADPCM-B (or 6-ch FM `YM2610B`); `TC0140SYT` handles dual-CPU commands               |
| **Tilemaps**           | **`TC0100SCN`** (`320×224`, 2 scroll + `FG0`)                       | Expandable with a 2nd `TC0100SCN` or upgraded to 4-layer **`TC0480SCP`**                                          |
| **Sprites**            | **`TC0200OBJ`** (`16×16` hardware-scaling)                          | Extended/banked sprite codes on games like _Gun Frontier_ & _Growl_; partial IRQ5/IRQ6 buffering on select titles |
| **Priority & Color**   | **`TC0360PRI`** (3-input mixer + blend) / `TC0110PCR` + `TC0260DAR` | Hardware priority resolution, translucent shadows/blending, and palette DAC                                       |
| **Optional ROZ**       | **`TC0280GRD`** or **`TC0430GRW`**                                  | Hardware rotating/zooming background plane (_Drift Out_, _Cameltry_, _Metal Black_ effects)                       |
| **I/O & Video Timing** | **`TC0510NIO`**; `320×224 @ 60.06 Hz`                               | Controls/DIPs; horizontal or `270°` vertical (_Gun Frontier_) CRT orientation                                     |

---

## 3. Preservation Quirks & Failure Modes (2026 State)

- **Sub-200-Cycle VBlank Sprite-Write Sensitivity**: In _Gun Frontier_, `spelunkomp` (Dec 2026) observed that even with typical per-frame cycle error under 60 cycles, sprites written `< 200` cycles before VBlank on frame `1,457` miss the latch when slightly late, drifting by a full scanline by frame `1,800` ([`spelunkomp/docs/TAITOF2.md`](https://github.com/tmcleroy/spelunkomp/blob/main/docs/TAITOF2.md)).
- **Partial Sprite-Buffer IRQ Quirks**: MAME documents games like `ssi` where `IRQ5` copies only bytes `0` and `8` (code, color, flip, ctrl) of sprite entries while main-loop code updates coordinates/zoom—leaving stale data 1 frame behind if emulated naively ([MAME `taito_f2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/taito/taito_f2.cpp)).
- **Confirmed Real-PCB Hardware Quirks**: MAME notes that _Pulirula_ level-3 door mask sprites are misaligned 1 pixel left even on original PCBs, and shadow flicker behavior remains only partially understood.

---

## 4. Sources & References

1. [GitHub — `mamedev/mame` `src/mame/taito/taito_f2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/taito/taito_f2.cpp) — Verified modular expansion architecture, per-game memory maps, IRQ5/IRQ6 partial sprite-buffer copies, and real-PCB quirks (_Metal Black_, _Gun Frontier_, _Pulirula_, _Growl_, _Drift Out_).
2. [GitHub — `MiSTer-devel/Arcade-TaitoF2_MiSTer`](https://github.com/MiSTer-devel/Arcade-TaitoF2_MiSTer) — Verified 12 MHz 68000, Z80 + `YM2610`, `TC0100SCN`, `TC0200OBJ`, `TC0360PRI`, `TC0260DAR`, `TC0430GRW`, and `TC0140SYT` FPGA implementation.
3. [GitHub — `tmcleroy/spelunkomp` `docs/TAITOF2.md` (Dec 26, 2026)](https://github.com/tmcleroy/spelunkomp/blob/main/docs/TAITOF2.md) — Verified `320×224 @ 60.06 Hz` timing, _Gun Frontier_ `rotate = 270`, `TC0510NIO`, and frame `1,457` sub-200-cycle VBlank sprite-latch sensitivity.

### Related Sibling Catalog References

- [Taito F3 Package System Arcade Hardware (`68EC020`, `TC0630FDP`, `ES5505`/`ES5510` & 2026 MiSTer FPGA)](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System C & System C-2 Arcade Hardware Architecture](./sega-system-c-and-system-c2-arcade-hardware-architecture-315-5313-vdp-ym3438-upd7759-expanded-palette-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Sega System 32 & Multi 32 Arcade Hardware Architecture](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md)
