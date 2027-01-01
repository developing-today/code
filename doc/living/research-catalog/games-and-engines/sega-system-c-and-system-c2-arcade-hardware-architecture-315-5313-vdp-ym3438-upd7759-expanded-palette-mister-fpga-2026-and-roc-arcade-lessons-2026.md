# Sega System C & System C-2 Arcade Hardware Architecture (`315-5313` VDP, `YM3438`, `uPD7759`, Expanded Palette, `Mezzow/Arcade-SystemC2_MiSTer` 2026 & ROC Arcade Lessons)

- **Catalog lane**: Games & Engines (Lane 1 — ROC Arcade Catalog `#28437`)
- **Batch**: `research-library-lane1-b207-v1`
- **Status**: `r2` deep-dive reference (verified against MAME `src/mame/sega/segac2.cpp`, `Mezzow/Arcade-SystemC2_MiSTer` `20260906` release, and Nicole Express hardware analysis as of December 2026)
- **Scope**: **Sega System C (System 14) & System C-2 (1989–1996)** — Mega Drive-derived arcade boards (`68000` without Z80, `315-5313` VDP with external expanded palette RAM, `YM3438` CMOS FM + internal PSG, `NEC uPD7759` ADPCM on C-2), powering _Columns_, _Puyo Puyo_, _Thunder Force AC_, _Tant-R_, _Ichidant-R_, _Bloxeed_, _Borench_, and _Print Club_ — contrasted against [Sega System 16 / 16A / 16B](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md) and [Sega System 18 & System 24](./sega-system-18-and-system-24-arcade-hardware-architecture-320x224-5723hz-jts18-496x384-25khz-5752hz-floppy-fd1094-and-roc-arcade-lessons-2026.md) for **ROC Arcade (`#28437`)**.

---

## 1. Executive Summary & Architectural Verdict

**Sega System C** (internally _System 14_) and its upgraded sibling **System C-2** were Sega's ultra-cost-effective, Mega Drive/Genesis-derived arcade boards spanning ~57 games from 1989 through the mid-1990s (_Columns_, _Columns II_, _Bloxeed_, _Puyo Puyo_, _Thunder Force AC_, _Tant-R_, _Ichidant-R_, _Borench_, _SegaSonic Popcorn Shop_, and _Print Club_) ([`Mezzow/Arcade-SystemC2_MiSTer`](https://github.com/Mezzow/Arcade-SystemC2_MiSTer); [MAME `segac2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/sega/segac2.cpp)). Rather than building a full multi-chip arcade board like System 16 or System 18, Sega took the Mega Drive's **`315-5313` VDP** and **Motorola 68000**, **dropped the Z80 sound CPU**, bumped the 68000 clock, swapped the YM2612 for the cleaner CMOS **`YM3438`**, replaced the VDP's tiny 9-bit internal CRAM with **external expanded palette RAM**, and on **System C-2** added an **`NEC uPD7759` ADPCM** voice playback chip with banked ROM ([Nicole Express, Feb 2022](https://nicole.express/2022/system-system-c-system-c-c-system.html)).

In **September 2026**, **`Mezzow/Arcade-SystemC2_MiSTer` (`Release 20260906`)** brought 57 System C/C-2 games to MiSTer FPGA by adapting `Genesis_MiSTer` (`fx68k` + `315-5313` VDP + `jt89`) and driving every board variant (protection tables, PCM bank switching, alternate palette address mapping) from MRA metadata rather than per-game RTL forks ([`Arcade-SystemC2_MiSTer`](https://github.com/Mezzow/Arcade-SystemC2_MiSTer)).

For **ROC Arcade (`#28437`)**:

- **Single-Core, Data-Driven Board Manifests**: Follow `Arcade-SystemC2_MiSTer`'s pattern—keep one shared ROC Arcade host engine and encode per-game quirks (palette layouts, sample banks, protection/dip mappings) in declarative cartridge metadata instead of forking engines.
- **High-Replayability Puzzle Benchmark**: System C/C-2 proves that constrained tile/sprite hardware (`320×224`, expanded color palette, crisp ADPCM voice stings) is the ideal envelope for competitive falling-block & minigame collections (_Columns_, _Puyo Puyo_, _Tant-R_).

---

## 2. Hardware Architecture & System C vs. System C-2 Deltas

| Subsystem                  | Mega Drive / Genesis                             | Sega System C (System 14)                          | Sega System C-2                                                                             |
| :------------------------- | :----------------------------------------------- | :------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| **Main CPU**               | Motorola `68000` (`7.67 MHz`)                    | Faster `68000` (~`8.95 MHz`)                       | Faster `68000` (~`8.95 MHz`)                                                                |
| **Sound CPU**              | Zilog `Z80` (`3.58 MHz`)                         | **None** (`68000` drives audio)                    | **None** (`68000` drives audio)                                                             |
| **Video (`315-5313` VDP)** | `320×224`, 9-bit internal CRAM (64 colors / 512) | `315-5313` VDP + **external expanded palette RAM** | `315-5313` VDP + **external expanded palette RAM** (incl. alt-palette mode on select games) |
| **FM + PSG Audio**         | `YM2612` (Model 1) + `SN76496` PSG               | **`YM3438`** (CMOS OPN2) + VDP `SN76496` PSG       | **`YM3438`** (CMOS OPN2) + VDP `SN76496` PSG                                                |
| **Voice / ADPCM**          | Software DAC on FM ch. 6                         | None                                               | **`NEC uPD7759`** ADPCM (`640 kHz` clock; 1–4 ROM banks)                                    |
| **Notable Titles**         | Console library                                  | _Columns_, _Columns II_, _Bloxeed_                 | _Puyo Puyo_, _Thunder Force AC_, _Tant-R_, _Ichidant-R_, _Borench_, _Print Club_            |

---

## 3. Preservation & Failure Modes (2026 State)

- **Zero Public Schematics or Die Shots**: As `Arcade-SystemC2_MiSTer` explicitly notes, no original service manual, schematic, or die shot for System C/C-2 has been publicly located; **MAME (`segac2.cpp`, `315_5296.cpp`, `315_5313.cpp`, `upd7759.cpp`)** is the sole public hardware authority ([`Arcade-SystemC2_MiSTer`](https://github.com/Mezzow/Arcade-SystemC2_MiSTer)).
- **Borderless VBL Timing Divergences**: Adapting console VDP RTL (`Genesis_MiSTer`) to arcade use exposes borderless-path vertical blank (`VBL`) timing differences compared to `BORDER_EN = 1` console output, requiring frame-by-frame MAME simulation checks across structural branches (no-PCM, no-protection, banked PCM, alternate palette address mapping).
- **Backup RAM & Per-Game Protection Tables**: High-score/NVRAM persistence (`20260906` fix) and per-game protection boolean tables must be cleanly separated from core VDP/CPU logic.

---

## 4. Sources & References

1. [GitHub — `Mezzow/Arcade-SystemC2_MiSTer` (Release `20260906`, Sept 2026)](https://github.com/Mezzow/Arcade-SystemC2_MiSTer) — Verified 57-game MiSTer FPGA core, MAME `0.276` hardware authority citations, borderless VBL fix, MRA-delivered protection tables, and per-game structural verification (_Columns_, _Puyo Puyo_, _Ichidant-R_, _Borench_, _Thunder Force AC_, _Print Club_).
2. [GitHub — `mamedev/mame` `src/mame/sega/segac2.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/sega/segac2.cpp) — Verified Sega System C (System 14) / C-2 driver (`315_5313`, `ymopn`, `upd7759`).
3. [Nicole Express — Genesis from Another World: The Sega System C (Feb 13, 2022)](https://nicole.express/2022/system-system-c-system-c-c-system.html) — Verified System C vs. Mega Drive deltas (no Z80, `YM3438`, expanded palette, faster 68000, System C-2 `uPD7759` ADPCM).

### Related Sibling Catalog References

- [Sega System 16 / 16A / 16B Arcade Hardware Architecture](./sega-system-16-16a-16b-arcade-hardware-68000-ym2151-fd1089-fd1094-suicide-encryption-jotego-jts16-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System 18 & System 24 Arcade Hardware Architecture](./sega-system-18-and-system-24-arcade-hardware-architecture-320x224-5723hz-jts18-496x384-25khz-5752hz-floppy-fd1094-and-roc-arcade-lessons-2026.md)
- [Namco System 1 Arcade Hardware Architecture](./namco-system-1-arcade-hardware-architecture-triple-6809-cus117-mmu-ym2151-cus30-60606hz-mirror-flip-jtshouse-fpga-and-roc-arcade-lessons-2026.md)
- [Namco System 2 Arcade Hardware Architecture](./namco-system-2-arcade-hardware-architecture-dual-68000-c102-c169-roz-c140-pcm-60606hz-nov-2026-mister-fpga-savestates-mame-decaps-and-roc-arcade-lessons-2026.md)
