# Atari ST / STE / Falcon030 (1985–1993) Architecture: Motorola 68000/68030, Shifter, Blitter, YM2149 & MIDI, Hatari 2.6.1, NeoST, MiSTer FPGA, and ROC Arcade Lessons

- **Lane**: Research Library Lane 1 — Games & Engines
- **Program Alignment**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`
- **Tracking Issue**: `Refs #20785`
- **Last Verified**: 2027-01-02
- **Status**: Active research reference (static audit complete; producer-side)

## Executive Summary

The **Atari ST** family (1985–1993) — spanning the original 520ST/1040ST, the enhanced **STE** and Mega STE, the workstation **TT030**, and the multimedia **Falcon030** — occupies a distinctive architectural niche in 16/32-bit game and audio computing. Where the [Commodore 64](./commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026.md) leaned on dedicated sprite/raster chips and the [Sharp X68000](./sharp-x68000-1987-arcade-workstation-architecture-68000-cynthia-ym2151-msm6258-cps1-dev-host-nov-2026-mister-fpga-zuiki-x68000z-and-roc-arcade-lessons-2026.md) paired a 68000 with arcade-grade sprite generators, the base Atari ST paired a clean **8 MHz Motorola 68000** with a lean custom chipset (**GLUE**, **MMU**, **Shifter** planar video), an **MFP 68901** multifunction interrupt/timer controller, a **YM2149** 3-channel PSG, an **IKBD (HD63701)** peripheral microcontroller, and built-in **MIDI** UART ports. Subsequent revisions added a hardware **Blitter**, **STE DMA stereo PCM** with an **LMC1992 Microwire** mixer, hardware pixel scrolling, and eventually the **Falcon030**'s **68030**, **VIDEL** programmable display, and **Motorola DSP56001** coprocessor.

In 2025–2026, preservation and emulation for the ST line matured across three complementary tiers: **Hatari 2.6.0 / 2.6.1** (August 2025) delivered faster cycle-exact 68000/68030 emulation, rewritten Blitter and YM2149 cores, NatFeats/OS-call tracing, and true-clock Falcon DSP synchronization; **NeoST** (December 2026) brought a modern Moira-based browser emulator covering ST, STE, TT030, and Falcon030; and **MiSTer FPGA `AtariST_MiSTer`** achieved schematic-derived STE GLUE+MMU, FX68K + FX Blitter, decap-derived Shifter, real HD63701 IKBD, and physical MIDI UART I/O. For the **ROC Arcade Catalog (`#28437`)**, the ST lineage demonstrates how deterministic interrupt timing, explicit DMA/blitter capabilities, clean OS-trap boundaries (`BIOS`/`XBIOS`/`GEMDOS` + `EmuTOS`), and first-class serial/MIDI I/O scale a single software contract across multiple hardware tiers.

## Hardware Architecture Across the ST Lineage

Hardware register layouts and subsystem contracts across ST, STE, Mega STE, TT030, and Falcon030 are documented in the [Atari Forum Wiki Hardware Register Listing](https://temlib.org/AtariForumWiki/index.php/Atari_ST/STe/MSTe/TT/F030_Hardware_Register_Listing), [NeoST](https://github.com/habib256/neost), and [MiSTer `AtariST_MiSTer`](https://github.com/MiSTer-devel/AtariST_MiSTer).

| Subsystem          | Atari ST (1985)                                                                   | Atari STE / Mega STE (1989–1991)                                            | Atari Falcon030 (1992–1993)                                |
| :----------------- | :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- | :--------------------------------------------------------- |
| **CPU**            | Motorola 68000 @ 8 MHz                                                            | 68000 @ 8 MHz (16 MHz + cache on Mega STE)                                  | Motorola 68030 @ 16 MHz + DSP56001                         |
| **Memory & Glue**  | GLUE + MMU (up to 4 MB ST-RAM)                                                    | GSTMCU (integrated GLUE+MMU, SIMM RAM)                                      | COMBEL + VIDEL (ST-RAM + expansion)                        |
| **Video**          | Shifter planar: 320x200x16, 640x200x4, 640x400x2 (512-color palette)              | Enhanced Shifter: 4096-color palette, hardware fine scrolling, split-screen | VIDEL programmable modes, 16-bit TrueColor, VGA/RGB output |
| **Graphics Accel** | Software 68000 bitplane loops (optional Blitter on Mega ST)                       | Standard hardware **ST Blitter**                                            | Hardware Blitter + DSP56001 3D/transform offload           |
| **Audio**          | YM2149 3-channel PSG                                                              | YM2149 + 8-bit stereo DMA PCM + LMC1992 Microwire mixer                     | YM2149 + 16-bit 8-channel DMA matrix + DSP56001            |
| **Timers & I/O**   | MFP 68901 (Timers A–D), WD1772 FDC, ACSI DMA, IKBD (HD63701), built-in MIDI ACIAs | Adds STE enhanced joystick/Jagpad ports, VME slot (Mega STE)                | Adds SCSI-II, IDE, LAN/SCC, DSP host port                  |

### Architectural Takeaways for Game Systems

1. **Planar Framebuffers & Raster-Synchronized Tricks**: Because the base ST lacked hardware sprites and fine scrolling, arcade-class titles relied on tight 68000 preshifted bitplane blits and **MFP 68901** Timer A/B scanline interrupts to change palettes mid-frame (Spectrum 512 / raster splits) or open the top/bottom/side overscan borders via cycle-exact **GLUE** wake-state synchronization.
2. **Hardware Blitter vs. CPU Discipline**: Adding the **ST Blitter** on Mega ST and STE accelerated bitplane copies, halftones, and skewing without breaking ST-era software, mirroring how the [MSX2 V9938](./msx-msx2-v9938-openmsx-21-to-22-and-msxgl-15-standardized-slot-abi-vdp-blitter-and-deterministic-replay-for-roc-arcade-2026.md) and [Atari Lynx Suzy](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md) exposed explicit command-driven blitting rather than fixed sprite tables.
3. **Dedicated Peripheral MCU (IKBD) & Built-in MIDI**: Offloading keyboard, mouse, joystick polling, and real-time clock packets to the **HD63701 IKBD** over an ACIA serial link freed the 68000 from bit-banging input, while native **MIDI** UARTs made the ST a foundational sequencing and rhythm-game/audio-sync platform.
4. **Open-Source Clean-Room OS Layer (`EmuTOS`)**: Because TOS exposed documented trap vectors (`BIOS`, `XBIOS`, `GEMDOS`), clean-room **EmuTOS** allows modern emulators and FPGA cores to boot legally and deterministically without proprietary ROM images.

## 2025–2026 Emulation, FPGA, and Homebrew Ecosystem

### Hatari 2.6.0 & 2.6.1 (Cycle-Exact Reference Emulator)

According to [Hatari News](https://www.hatari-emu.org/news.html), the [Hatari SourceForge releases](https://sourceforge.net/projects/hatari/files/hatari/), and the [Hatari overview](<https://en.wikipedia.org/wiki/Hatari_(emulator)>), **Hatari `v2.6.0`** (June 22, 2025) and **`v2.6.1`** (August 15, 2025) anchor desktop ST/STE/TT/Falcon030 preservation using a C + SDL2 WinUAE-derived CPU core paired with bundled **EmuTOS**:

- **CPU & Bus Accuracy**: Improved `68000` IPL, `STOP`, `TRACE`, and IACK cycle timings; separate `68030` data-cache toggle in the SDL GUI (`>=030`); `68040`/`68060` `MOVEM` fixes; and RS232 DCD/CTS MFP + TT SCC `TCCLK` accuracy.
- **Performance & Audio/Blitter Rewrites**: An internal timer rewrite yielded roughly `~10%` overall speedup (`~7%` faster cycle-exact 68000 mode), alongside a rewritten Blitter core and cycle-accurate **YM2149** emulation (`syncsquare` in maxYMiser plus a 250 kHz downsampling filter).
- **Falcon030 DSP & Tooling**: Cycle-accurate **Falcon DSP56001–CPU** interface synchronization allows 16 MHz Falcon demos to execute at true hardware clock; up to `512 MB` TT-RAM is supported in memory snapshots; and built-in **NatFeats**, debugger breakpoints, and `BIOS`/`XBIOS`/`GEMDOS` OS-call tracing make Hatari a strong automated test harness.

### NeoST (December 2026 Browser-Native Multi-Model Emulator)

Released on December 30, 2026, [**NeoST**](https://github.com/habib256/neost) brings a modern browser-capable Atari ST, STE, TT030, and Falcon030 emulator built around the **Moira** 68k CPU core. It models the Shifter, GLUE/MMU, MFP 68901, YM2149, WD1772 FDC + DMA, ACIAs/IKBD, and ACSI storage, demonstrating that deterministic 68k-family arcade and computer targets can run with zero local installation inside web shells.

### MiSTer FPGA `AtariST_MiSTer` (Hardware-Level Verification)

The [**MiSTer `AtariST_MiSTer`**](https://github.com/MiSTer-devel/AtariST_MiSTer) core (ported from MiSTery) provides cycle-accurate hardware verification for ST/STE/Mega STE:

- **Implemented Core**: Schematic-derived STE GLUE+MMU, **FX68K** cycle-accurate CPU core, **FX ST Blitter** (Jorge Cwik), decap-derived Shifter, Mega STE `16 MHz` mode, up to `14 MB` RAM, dual floppy drives + ACSI hard disk, Viking hi-res monochrome, real **HD63701 IKBD** MCU, physical MIDI UART I/O, and Gauntlet 4-joystick / STE controller ports.
- **Documented Gaps**: PAL-only master clock (`32.084 MHz`), simulated LMC1992 Microwire mixer, no Mega STE RAM cache, no hardware RTC, minor MFP edge-case imperfections, and incomplete 21-button Jagpad mapping.

### Homebrew & Cross-Compilation Tooling

Modern ST/STE homebrew development pairs cross-assemblers like [**`vasm`**](https://github.com/topics/vasm) and `vbcc`/GCC `m68k` toolchains with integrated editor workflows such as the [**Atari ST Dev** VS Code extension](https://marketplace.visualstudio.com/items?itemName=dgis.atari-st-dev) (updated October 9, 2026), which streamlines C/C++/68k assembly builds and Hatari debugging loops.

## Architectural Lessons for ROC Arcade (`#28437`)

1. **Tiered Hardware Profiles Over a Single Base ABI**: Just as Atari scaled from ST (68000 + Shifter + YM2149) to STE (Blitter + DMA PCM + fine scroll) to Falcon030 (VIDEL + DSP56001) while keeping TOS/EmuTOS trap compatibility, ROC Arcade hosts should expose capability flags (blitter/batching, stereo PCM streaming, optional DSP/shader effects) rather than forking core game-loop contracts.
2. **Packetized Input & MIDI/Serial Event Streams**: The ST's **IKBD** packet protocol and native **MIDI** UARTs illustrate the value of timestamped, decoupled event streams—allowing ROC Arcade titles to consume controller, keyboard, mouse, and rhythm/MIDI events through one deterministic input queue.
3. **Host-Guest Observability (`NatFeats` & Trap Tracing)**: Hatari's **NatFeats** host bridge and `BIOS`/`XBIOS`/`GEMDOS` call tracing provide a blueprint for ROC Arcade headless CI harnesses: deterministic frame-stepping, snapshot state hashes, and structured host-call logs without mutating guest game logic.
4. **Dual-Tier Emulation + Browser Preview**: Pairing a cycle-exact native reference (Hatari / MiSTer) with a browser-runnable core (NeoST) maps directly to ROC Arcade's goal of native performance plus zero-friction browser catalog previews.

## Related Research Catalog Entries

- [Sharp X68000 (1987) Arcade Workstation Architecture](./sharp-x68000-1987-arcade-workstation-architecture-68000-cynthia-ym2151-msm6258-cps1-dev-host-nov-2026-mister-fpga-zuiki-x68000z-and-roc-arcade-lessons-2026.md)
- [Atari Lynx (1989) Handy Handheld Architecture](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md)
- [Bandai WonderSwan Color & SwanCrystal Architecture](./bandai-wonderswan-color-swancrystal-1999-2002-handheld-architecture-nec-v30mz-aswan-sphinx-dual-orientation-75hz-mister-fpga-ares-wonderful-toolchain-and-roc-arcade-lessons-2026.md)
- [PC Engine / TurboGrafx-16 Architecture & Homebrew Lessons](./pc-engine-turbografx16-huc6280-mmu-vdc-wavetable-psg-and-huc-pceas-homebrew-architecture-lessons-for-roc-arcade-2026.md)
- [MSX / MSX2 V9938, openMSX & MSXgl Architecture Lessons](./msx-msx2-v9938-openmsx-21-to-22-and-msxgl-15-standardized-slot-abi-vdp-blitter-and-deterministic-replay-for-roc-arcade-2026.md)
- [Commodore 64 VIC-II, SID & VICE 3.9–3.10 Architecture Lessons](./commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026.md)

## Sources

- [Atari Forum Wiki — Atari ST/STe/MSTe/TT/F030 Hardware Register Listing](https://temlib.org/AtariForumWiki/index.php/Atari_ST/STe/MSTe/TT/F030_Hardware_Register_Listing)
- [Hatari News (v2.6.0 & v2.6.1 Release Notes)](https://www.hatari-emu.org/news.html)
- [Hatari SourceForge Release Archive](https://sourceforge.net/projects/hatari/files/hatari/)
- [Wikipedia — Hatari (emulator)](<https://en.wikipedia.org/wiki/Hatari_(emulator)>)
- [NeoST — Browser-Capable Atari ST/STE/TT/Falcon Emulator (GitHub)](https://github.com/habib256/neost)
- [MiSTer FPGA — AtariST_MiSTer Core (GitHub)](https://github.com/MiSTer-devel/AtariST_MiSTer)
- [Atari ST Dev — VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=dgis.atari-st-dev)
- [vasm Cross-Assembler Topic (GitHub)](https://github.com/topics/vasm)
