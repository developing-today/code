# Taito B System Arcade Hardware Architecture (`TC0180VCU`, `YM2610B` 6-FM Accumulator Quirk, 1-Frame Sprite Framebuffer Latency, `Arcade-TaitoB_MiSTer` & ROC Arcade Lessons)

- **Catalog lane**: Games & Engines (Lane 1 — ROC Arcade Catalog `#28437`)
- **Batch**: `research-library-lane1-b209-v1`
- **Status**: `r2` deep-dive reference (verified against `Mezzow/Arcade-TaitoB_MiSTer`, MAME `taito_b.cpp`/`tc0180vcu.cpp`, and FinalBurn Neo `d_taitob.cpp` references as of December 2026)
- **Scope**: **Taito B System (1988–1994)** — `68000` + `Z80` + `TC0180VCU` single-chip video engine (3 tilemaps + 408-sprite double-buffered framebuffer) + `YM2610`/`YM2610B` (or `YM2203` + `M6295`) audio + `93C46` EEPROM + `MB87078` volume control powering 16 games (_Puzzle Bobble_ / _Bust-A-Move_, _Rastan Saga II_, _Violence Fight_, _Master of Weapon_, _Hit the Ice_, _Crime City_, _Silent Dragon_) — contrasted against [Taito F2 System](./taito-f2-system-arcade-hardware-architecture-68000-12mhz-tc0100scn-tc0200obj-tc0360pri-ym2610-mister-fpga-spelunkomp-2026-and-roc-arcade-lessons-2026.md), [Taito F3 Package System](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md), and [Sega System C & System C-2](./sega-system-c-and-system-c2-arcade-hardware-architecture-315-5313-vdp-ym3438-upd7759-expanded-palette-mister-fpga-2026-and-roc-arcade-lessons-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

The **Taito B System** (`1988`–`1994`, 16 games across 18 MAME machine configurations) was Taito's streamlined `68000` + `Z80` sibling to Taito F2. Instead of F2's three-chip video chain (`TC0100SCN` + `TC0200OBJ` + `TC0360PRI`), Taito B consolidated video into a single custom chip—the **`TC0180VCU`**—combining three tilemap layers, a **408-sprite double-buffered framebuffer engine**, and a compositor alongside `YM2610`/`YM2610B` (or `YM2203` + `M6295`) audio, a `93C46` EEPROM, and `MB87078` digital volume control ([`Mezzow/Arcade-TaitoB_MiSTer`](https://github.com/Mezzow/Arcade-TaitoB_MiSTer)). Its best-known hit, _**Puzzle Bobble**_ (_Bust-A-Move_, 1994), became the defining arcade bubble-shooter archetype.

Adapted from `wickerwaka`'s Taito F2 MiSTer core, **`Mezzow/Arcade-TaitoB_MiSTer`** (39 MRAs matching MAME `0.277` ROM sets, pixel-identical to MAME on _Puzzle Bobble_) documents two critical hardware subtleties that directly inform **ROC Arcade (`#28437`)**:

1. **`YM2610` vs. `YM2610B` Channel-Silencing Bug**: Standard `YM2610` uses 2 of its 6 accumulator slots for ADPCM (4 FM channels), whereas `YM2610B` sums all 6 FM channels _and_ both ADPCM streams—omitting `YM2610B` mode silently drops **two of _Puzzle Bobble_'s six FM music channels**.
2. **1-Frame-Behind Double-Buffered Sprite Latency**: Because `TC0180VCU` renders sprites into ping-pong framebuffer pages, hardware sprites trail tilemaps by **one frame** on busy scenes (a latency skew MAME's single-shot VBlank sprite pass hides).

For **ROC Arcade (`#28437`)**:

- **Zero Sprite-vs-Tilemap Frame Skew**: Never allow sprite passes to lag background tilemaps by a frame—commit all layers from the same simulation snapshot so projectile/aiming games (_Puzzle Bobble_ archetypes) have rock-solid visual-to-hitbox alignment.
- **Audio-Variant Capability Flags**: Model FM/ADPCM channel counts explicitly in cartridge sound-chip descriptors so minor hardware revisions (`YM2610` vs. `YM2610B`) never silently drop voice tracks.

---

## 2. Taito B System vs. Taito F2 Architectural Comparison

| Subsystem                 | Taito B System (`taito_b.cpp`)                                                                     | Taito F2 System (`taito_f2.cpp`)                                                                       |
| :------------------------ | :------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------- |
| **CPUs**                  | Motorola `68000` + Zilog `Z80`                                                                     | Motorola `68000` (`12 MHz`) + Zilog `Z80`                                                              |
| **Video Engine**          | Single-chip **`TC0180VCU`** (3 tilemaps + **408-sprite double-buffered framebuffer** + compositor) | Modular **`TC0100SCN`** + **`TC0200OBJ`** + **`TC0360PRI`** (+ optional `TC0430GRW` ROZ / `TC0480SCP`) |
| **Audio Variants**        | **`YM2610` / `YM2610B`** (4 vs. 6 FM + ADPCM) _or_ **`YM2203` + `MSM6295`** + `MB87078` volume     | **`YM2610` (OPNB)** + `TC0140SYT` comms                                                                |
| **Persistence / Special** | `93C46` EEPROM; rare CPU-drawn pixel layer (_Hit the Ice_ `hiticej`)                               | Per-game memory maps & DIPs                                                                            |
| **Representative Games**  | _Puzzle Bobble_, _Rastan Saga II_, _Violence Fight_, _Master of Weapon_, _Hit the Ice_             | _Gun Frontier_, _Metal Black_, _Liquid Kids_, _Growl_, _Pulirula_                                      |

---

## 3. Preservation Status & Known Limitations (2026)

- **MAME as Sole Public Hardware Authority**: Like System C/C-2, no original Taito B manual, schematic, or die shot is publicly available; `Arcade-TaitoB_MiSTer` relies on MAME (`taito_b.cpp`, `tc0180vcu.cpp`) cross-checked against FinalBurn Neo (`d_taitob.cpp`) and Guru's PCB measurements ([`Arcade-TaitoB_MiSTer`](https://github.com/Mezzow/Arcade-TaitoB_MiSTer)).
- **Documented FPGA Deltas**: No save states; `hiticej` omitted due to its unique CPU-drawn pixel layer; sprite zoom follows MAME's approximate geometry; `YM2610` audio levels matched within ~10 dB in simulation.

---

## 4. Sources & References

1. [GitHub — `Mezzow/Arcade-TaitoB_MiSTer`](https://github.com/Mezzow/Arcade-TaitoB_MiSTer) — Verified 16-game / 18-board-config Taito B MiSTer core, `TC0180VCU` 408-sprite double-buffered framebuffer 1-frame latency, `YM2610` vs. `YM2610B` 6-FM accumulator fix for _Puzzle Bobble_, `hiticej` CPU pixel layer omission, and MAME `0.277` MRA verification.

### Related Sibling Catalog References

- [Taito F2 System Arcade Hardware Architecture](./taito-f2-system-arcade-hardware-architecture-68000-12mhz-tc0100scn-tc0200obj-tc0360pri-ym2610-mister-fpga-spelunkomp-2026-and-roc-arcade-lessons-2026.md)
- [Taito F3 Package System Arcade Hardware Architecture](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System C & System C-2 Arcade Hardware Architecture](./sega-system-c-and-system-c2-arcade-hardware-architecture-315-5313-vdp-ym3438-upd7759-expanded-palette-mister-fpga-2026-and-roc-arcade-lessons-2026.md)
- [Irem M72 & M92 Arcade Hardware Architecture](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)
