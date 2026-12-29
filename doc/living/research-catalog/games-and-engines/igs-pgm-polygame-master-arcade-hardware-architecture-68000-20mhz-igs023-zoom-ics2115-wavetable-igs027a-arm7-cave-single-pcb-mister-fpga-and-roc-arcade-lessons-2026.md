# IGS PGM (PolyGame Master, 1997–2005) Arcade Hardware Architecture: `MC68HC000` `20 MHz`, `IGS023` `448×224` Non-Square Pixel VDP, `ICS2115` 32-Voice Wavetable, `IGS027A` ARM7 Protection, Cave Single-PCB Lineage, 2026 MiSTer FPGA Cores, and ROC Arcade Lessons

- **Slug**: `igs-pgm-polygame-master-arcade-hardware-architecture-68000-20mhz-igs023-zoom-ics2115-wavetable-igs027a-arm7-cave-single-pcb-mister-fpga-and-roc-arcade-lessons-2026`
- **Category**: Games & Engines (Lane 1)
- **Status**: Completed (2026-12-29)
- **Last Researched**: 2026-12-29
- **Next Refresh**: 2027-06-29
- **Refs**: `#20785`, `#28437`
- **Related Catalog Articles**:
  - [Cave CV1000 SH-3 Danmaku Arcade Hardware & `60.018 Hz` Timing (2026)](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md)
  - [Neo Geo MVS/AES & Capcom CPS-1 / CPS-2 Arcade Hardware Architecture (2026)](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)
  - [Taito F3 Package System Arcade Hardware & MiSTer FPGA (2026)](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
  - [Irem M72 & M92 Arcade Hardware Architecture (`55.017 Hz` vs. `60.012 Hz`, 2026)](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)
  - [Furnace Tracker 0.6.8–0.7 Multi-System Arcade Sound Chips & VGM Pipeline (2026)](./furnace-tracker-068-to-07-2025-2026-multi-system-arcade-sound-chips-vgm-and-command-stream-audio-pipeline-2026.md)
  - [SameBoy 1.0–1.0.5 BESS Portable Save States & Band-Limited Audio (2026)](./sameboy-10-to-105-2025-2026-bess-portable-savestates-lib-c-abi-band-limited-audio-and-expat-license-boundary-vs-mgba-and-mesence-for-roc-arcade-2026.md)

## 1. Executive Summary

Released in 1997 by Taiwanese developer **International Games System (IGS)**, the **PolyGame Master (PGM)** was engineered as a Neo Geo MVS spiritual successor: a cartridge-based, multi-bus, sprite-heavy `MC68000` arcade platform pairing a `20 MHz` `MC68HC000` main CPU, a `Z80` (`8.468 MHz`) audio controller, the **WaveFront `ICS2115`** 32-voice wavetable synthesizer, and IGS's custom **`IGS023`** video processor ([PGMTech](https://github.com/laoo/PGMTech), [wickerwaka/Arcade-IGSPGM_MiSTer](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer)). Beyond IGS's flagship beat-'em-ups and fighters (_Knights of Valour_ series, _Oriental Legend_, _Martial Masters_, _Demon Front_, _The Gladiator_), the PGM platform became famous in shmup history when **Cave** licensed the architecture for single-PCB releases of _DoDonPachi DaiOuJou_, _Ketsui: Kizuna Jigoku Tachi_, and _ESPGaluda_ (2003) before moving to SH-3 [CV1000](./cave-cv1000-sh3-danmaku-arcade-hardware-ep1c12-fpga-blitter-cpu-slowdown-60018hz-timing-nand-bad-blocks-and-roc-arcade-lessons-2026.md) ([PolyGame Master overview](https://grokipedia.com/page/PolyGame_Master)).

In **2026**, PGM preservation hit a major milestone with **two MiSTer FPGA cores** reaching public release in June 2026—Martin Donlon's (`wickerwaka`) **GPL-2.0** core moving into the official `MiSTer-devel` organization with **universal save states** ([wickerwaka/Arcade-IGSPGM_MiSTer](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer)), alongside `eziochiu` / `terminator2k2`'s **GPL-3.0** clean-room `IGS027A`/`ICS2115` core supporting 32 game sets on a **single 128 MB SDRAM** stick ([terminator2k2/PGM-MiSTer](https://github.com/terminator2k2/PGM-MiSTer)). For **ROC Arcade (`#28437`)**, PGM teaches crucial lessons about **non-square pixel aspect ratios (`448×224` on `4:3`)**, **VRAM bus-contention synchronization**, **unified battery-backed NVRAM snapshots**, and **universal deterministic save states**.

---

## 2. Hardware Architecture & Memory Model

### 2.1 Core Motherboard Specifications

| Subsystem                               | Verified Hardware Specification                             | Architectural Notes                                                                                                                                                   |
| --------------------------------------- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Main CPU**                            | Motorola `MC68HC000` @ **`20 MHz`**                         | Nearly 2x the clock of Neo Geo MVS (`12 MHz`) and CPS-1 (`10–12 MHz`).                                                                                                |
| **Main RAM / NVRAM**                    | **`128 KB`** battery-backed work RAM                        | Stores live game state, bookkeeping, per-game Cave settings, and high scores.                                                                                         |
| **BIOS & RTC**                          | `128 KB` 68000 BIOS ROM + `V3021` battery-backed RTC        | BIOS displays clock at startup; MiSTer syncs RTC to host system time.                                                                                                 |
| **Video (`IGS023`)**                    | Custom VDP, **`448×224`** (`10 MHz` pixel clock, `4:3` DAR) | 3 layers: background tilemap (`$280` B/tile in `T ROM`), `64×32` text layer (`$904000–$905FFF`), and zoom-capable sprite engine + row-scroll RAM (`$907000–$9077FF`). |
| **Sound CPU**                           | Zilog `Z80` @ **`8.468 MHz`**                               | Host 68000 commands arrive on `/NMI`; `ICS2115` interrupts fire on `/INT` (`$0038`).                                                                                  |
| **Sound Chip**                          | **WaveFront `ICS2115`** (32-voice wavetable PCM)            | Same hardware lineage as Gravis Ultrasound (`GF1`); plays samples from mask `M ROM` with per-voice volume envelope + stereo pan via 4 Z80 I/O ports (DMA unused).     |
| **Cartridge Co-Processor / Protection** | `IGS025` logic or **`IGS027A` (`ARM7TDMI` @ `20 MHz`)**     | Later games offload significant game-update logic to the cartridge ARM7 (not just key checks).                                                                        |

_(Primary references: [laoo/PGMTech](https://github.com/laoo/PGMTech), [mamedev/mame `igs/pgm.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/igs/pgm.cpp), [wickerwaka/Arcade-IGSPGM_MiSTer](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer), [PGM Wikipedia](<https://fr.wikipedia.org/wiki/PGM_(syst%C3%A8me_d%27arcade)>))._

### 2.2 `IGS023` Video Pipeline & Unpaused VRAM Access Quirk

Unlike Neo Geo (which draws everything—including backgrounds—out of vertical sprite strips; see [Neo Geo MVS](./neo-geo-mvs-aes-and-capcom-cps1-cps2-arcade-hardware-architecture-2026.md)), `IGS023` combines a dedicated scrolling background tilemap (with per-row scroll RAM at `$907000–$9077FF`), a fixed `8 KB` (`64×32`) character/text layer (`$904000–$905FFF`), and a high-throughput sprite/zoom engine ([PGMTech](https://github.com/laoo/PGMTech)):

- **Scanline Timing**: During **HBlank**, `IGS023` fetches the entire character/text layer row for the upcoming scanline; during the **visible scanline**, it fetches background tilemap data on demand.
- **No Wait-State Arbitration**: `IGS023` does **not** stall video scanning when the `MC68HC000` accesses VRAM. While this grants fast CPU writes, writing to VRAM outside blanking windows causes `IGS023` to latch whatever address the CPU is currently driving, producing visible mid-frame glitches unless game code strictly respects blanking windows.

### 2.3 Non-Square `448×224` Pixel Aspect Ratio (`2:1` Logical -> `4:3` Physical)

At `448×224` (`10 MHz` pixel clock) stretched onto a standard `4:3` arcade CRT, PGM pixels are noticeably narrow (`~0.67:1` pixel aspect ratio—almost `2:1` logical width-to-height). On consumer CRTs, the signal often appears horizontally squashed, prompting `wickerwaka`'s MiSTer core to ship a dedicated analog `H-Scale` adjustment ([wickerwaka/Arcade-IGSPGM_MiSTer](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer)). On modern LCDs/Wasm/Android, rendering PGM `1:1` square pixels severely distorts circle hitboxes and character proportions unless aspect-corrected to `4:3` (or `3:4` TATE for Cave shmups).

### 2.4 `IGS027A` ARM7 Protection & Ongoing 2026 Preservation Gaps

PGM's anti-piracy architecture evolved across four distinct `IGS027A` ARM7 variants (Type 1, Type 2, Type 3, and LPC; [terminator2k2/PGM-MiSTer](https://github.com/terminator2k2/PGM-MiSTer)). Because the `IGS027A` contains an internal mask ROM that executes gameplay subroutines and swaps encrypted data with the `MC68HC000`, MAME's `igs/pgm.cpp` requires both accurate ARM7 Thumb-mode emulation and CPU resynchronization hooks ([Twin Galaxies MAME log](https://twingalaxies.com/records/voting-performances/195661)). As of **September–December 2026**, MAME's [MNW Wiki](https://wiki.mamedev.org/index.php/MNW) still flags ~12 PGM sets (`dmnfrntpcb`, `kovlsjb`, `kovshp`, `oldsplus`, `pgm3in1`, `puzlstar`, `svgtw`, etc.) awaiting internal `IGS027A` ROM dumps, with active decapping/dumping ongoing ([The Guru's ROM Dump News, Dec 15, 2026](https://gurudumps.otenko.com/)).

---

## 3. 2026 Preservation State: MAME & Dual MiSTer FPGA Cores

| Implementation                                                                                   | License | Memory / Hardware                                        | 2026 Status & Verified Highlights                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------ | ------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **MAME (`igs/pgm.cpp`)**                                                                         | GPLv2+  | Software (cross-platform)                                | Reference emulator for `IGS023`, `ICS2115`, `IGS025`, and `IGS027A`; ~12 sets still need internal `IGS027A` ROMs ([MNW Sep 2026](https://wiki.mamedev.org/index.php/MNW)).                                                                                                                                              |
| **[`wickerwaka/Arcade-IGSPGM_MiSTer`](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer)**      | GPL-2.0 | Single SDRAM (MiSTer)                                    | Moved to official `MiSTer-devel` org (Jun 2026); **universal save states for all games**, `H-Scale` analog CRT control, `128 KB` NVRAM + RTC sync, `Game Bub` ARM7TDMI, `GUS GF1` decap-informed `ICS2115`. Beta gaps: _Knights of Valour_ / _Plus_ / _KoV2 Plus_ still WIP in archived tree.                           |
| **[`terminator2k2/PGM-MiSTer`](https://github.com/terminator2k2/PGM-MiSTer)** (orig. `eziochiu`) | GPL-3.0 | Single 128 MB SDRAM (upgraded from Dual SDRAM, Jun 2026) | Supports **32 game sets** including _Knights of Valour_ (`PGM.rbf` + `PGM-KOVGSYX.rbf`); clean-room VHDL for all 4 `IGS027A` ARM types + rewritten `ICS2115`; region DIP switching via MiSTer OSD ([r/MiSTerFPGA Jun 2026](https://www.reddit.com/r/MiSTerFPGA/comments/1tupsmu/new_arcade_core_pgm_polygame_master/)). |

---

## 4. Failure Modes & Hardware/Emulation Traps

1. **Dual-CPU (`68000` <-> `ARM7`) Desynchronization**: Because the cartridge `IGS027A` ARM7 shares mailbox/protection state with the `20 MHz` `68000`, coarse CPU timeslicing causes hangs or silent state corruption; MAME explicitly forces CPU resyncs across the main/protection boundary ([MAME update history](https://www.pcinhk.com/discuz/archiver/tid-42-page-3.html)).
2. **SDRAM Bandwidth Bottlenecks on FPGA**: PGM's multi-bus cartridge architecture (separate program, tile `T ROM`, sprite, and `M ROM` sound buses) initially forced `eziochiu`'s core to require Dual-SDRAM before memory-controller optimization fit all 32 sets into a single 128 MB SDRAM stick ([r/MiSTerFPGA Jun 2026](https://www.reddit.com/r/MiSTerFPGA/comments/1tupsmu/new_arcade_core_pgm_polygame_master/)).
3. **`ICS2115` Envelope & Pitch Accuracy**: `ICS2115` lacks public factory datasheets, requiring reverse-engineering from MAME and Gravis Ultrasound `GF1` decaps; subtle envelope/interpolation bugs remain a recurring divergence point between cores.
4. **Non-Square Pixel Distortion**: Rendering `448×224` at `1:1` PAR stretches vertical shmups into `1:2` slivers on modern screens; hosts must apply explicit Display Aspect Ratio (`4:3` / `3:4`) scaling with sharp-bilinear or integer-vertical + fractional-horizontal shaders.

---

## 5. Cross-Platform, Wasm & Android Implications

- **Display Aspect Ratio (`DAR`) vs. Pixel Aspect Ratio (`PAR`) Separation**: In Wasm (WebGPU/Canvas) and Android (Vulkan/SDL3), arcade hosts must decouple **logical framebuffer dimensions** (`448×224`) from **physical presentation aspect ratio** (`4:3` / `3:4`) so high-DPI non-square pixel layouts remain crisp without blurring scanlines.
- **Deterministic Save States as a Debugging & QA Superpower**: Martin Donlon (`wickerwaka`) explicitly noted that universal save states made chasing down PGM hardware bugs dramatically faster—and his save-state architecture was even reused by other MiSTer cores. In Wasm/Android ROC Arcade hosts, serializing pure cartridge state + NVRAM (`128 KB` scale) into portable snapshots enables instant bug-repro attachments and rewind/netplay.

---

## 6. Concrete Relevance to `developing-today/code` (ROC Arcade Catalog `#28437`)

1. **Explicit `PAR` / `DAR` Metadata in ROC Arcade Cartridge Manifests**: Support both square-pixel (`320×240`) and anamorphic/non-square-pixel (`448×224` -> `4:3` DAR) logical resolutions in `doc/roc-arcade-program/` cartridge manifests, with sharp-axis shader presets on Wasm and Android.
2. **Double-Buffered Command Lists Instead of Unarbitrated VRAM**: Unlike `IGS023`'s unpaused VRAM contention (which causes mid-scanline tearing if touched outside HBlank/VBlank), ROC Arcade cartridges should emit pure immutable frame draw-lists per tick, eliminating bus-race artifacts by construction.
3. **Unified `128 KB` Battery-Backed NVRAM + Portable Save-State Contract**: Mirror PGM's clean `128 KB` NVRAM model (bookkeeping, per-game settings, high scores) alongside `wickerwaka`-style universal save states so every ROC Arcade cartridge gets deterministic bug-repro dumps and instant pause/resume on mobile and web.

---

## 7. Verified Facts vs. Open Questions

- **Verified Facts**: `MC68HC000` (`20 MHz`), `Z80` (`8.468 MHz`), `ICS2115` 32-voice wavetable (`M ROM`, 4 I/O ports, unused DMA, `GF1` lineage), `IGS023` (`448×224`, `10 MHz` pixel clock, 3 layers, unpaused VRAM access quirk), `128 KB` battery-backed NVRAM + `V3021` RTC, `IGS027A` ARM7 protection (`Type 1/2/3/LPC`), Cave's single-PCB PGM lineage, MAME's Sept 2026 `MNW` dump list, and the June 2026 `wickerwaka` (GPL-2.0, `MiSTer-devel`) and `terminator2k2`/`eziochiu` (GPL-3.0, 32 sets, Single SDRAM) MiSTer FPGA cores are verified from primary sources.
- **Open Questions**: Exact cycle-level `IGS023` sprite-bandwidth drop-out limits per scanline under heavy Cave bullet patterns and full `IGS027A` internal ROM preservation for the remaining ~12 un-dumped MAME `MNW` sets remain open community reverse-engineering efforts.

---

## 8. Primary References

1. Technical hardware documentation — [`laoo/PGMTech`](https://github.com/laoo/PGMTech) and MAME driver [`mamedev/mame` `src/mame/igs/pgm.cpp`](https://github.com/mamedev/mame/blob/master/src/mame/igs/pgm.cpp).
2. 2026 MiSTer FPGA cores — [`wickerwaka/Arcade-IGSPGM_MiSTer`](https://github.com/wickerwaka/Arcade-IGSPGM_MiSTer) (GPL-2.0, June 2026 `MiSTer-devel` migration), [`terminator2k2/PGM-MiSTer`](https://github.com/terminator2k2/PGM-MiSTer) (GPL-3.0, 32 sets, Single SDRAM), and [r/MiSTerFPGA June 2026 discussion](https://www.reddit.com/r/MiSTerFPGA/comments/1tupsmu/new_arcade_core_pgm_polygame_master/).
3. Preservation & dumping status — [MAME MNW Wiki (`igs/pgm`, Sep 2026)](https://wiki.mamedev.org/index.php/MNW), [The Guru's ROM Dump News (Dec 15, 2026)](https://gurudumps.otenko.com/), and [PGM Wikipedia](<https://fr.wikipedia.org/wiki/PGM_(syst%C3%A8me_d%27arcade)>).
