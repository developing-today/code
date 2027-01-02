# Atari Jaguar (1993–2026): Tom & Jerry 64-Bit Object Processor/Blitter Architecture, 68000 Bus Contention, BigPEmu, MiSTer FPGA Dual-RAM Core, JagStudio, and ROC Arcade Lessons

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`#28437`, `Refs #20785`)
- **Snapshot Date**: 2027-01-02 (covering 1993 hardware architecture through 2025–2026 BigPEmu, MiSTer FPGA, and JagStudio updates)
- **Primary Subjects**: Atari Jaguar (1993, Tom & Jerry custom chipset + Motorola 68000), BigPEmu (Rich Whitehouse, 2025–May 2026), MiSTer FPGA Jaguar WIP Core (Kitrinx & GreyRogue, March 2026), Reboot-Games JagStudio (`rmac`/`rln`)

## 1. Executive Summary

The **Atari Jaguar** (1993) is one of console history's most instructive case studies in **asymmetric multiprocessor bus contention**, **scratchpad-bound RISC ergonomics**, and **scanline display-list compositing**. Rather than a single monolithic 64-bit CPU, the Jaguar combined a **64-bit fast-page-mode DRAM bus** (`2 MB` across four 16-bit `80 ns` DRAMs) with two custom `26.591 MHz` ASICs—**Tom** (32-bit RISC GPU + 64-bit Object Processor + 64-bit Blitter + DRAM controller) and **Jerry** (32-bit RISC DSP + 16-bit stereo DACs + I/O)—plus a **`13.295 MHz` Motorola 68000** intended strictly as a system manager ([Atari Jaguar Wikipedia](https://en.wikipedia.org/wiki/Atari_Jaguar), [Jaguar Technical Reference Manual](https://www.hillsoftware.com/files/atari/jaguar/jag_v8.pdf)).

In practice, shared-bus arbitration bottlenecks and silicon errata (`TOM`/`JERRY` bugs) forced developers to cram performance-critical RISC code into `4 KB` (GPU) and `8 KB` (DSP) local SRAM scratchpads—leading many commercial ports to fall back on the slow `68000` and choke the bus. Thirty years later, two complementary 2025–2026 preservation efforts cracked the Jaguar's notoriously difficult timing: **BigPEmu** (closed-source freeware by Rich Whitehouse, achieving 100% commercial cartridge + Jaguar CD compatibility without dynarec) and the **MiSTer FPGA Jaguar core** by Kitrinx and GreyRogue (reaching effectively cycle-accurate dual-RAM operation by March 2026) ([Rich Whitehouse Projects](https://richwhitehouse.com/index.php?content=inc_projects.php), [BigPEmu Feature Overview](https://www.insertmorecoins.es/en/bigpemu-atari-jaguar-emulator/), [MiSTer Jaguar Core Updates](https://www.montanalinux.org/taxonomy/term/80)).

## 2. Hardware Architecture: Tom, Jerry, and the 64-Bit Bus

| Subsystem                  | Clock / Width              | On-Chip Memory / Specs    | Architectural Role                                                        |
| -------------------------- | -------------------------- | ------------------------- | ------------------------------------------------------------------------- |
| **Tom — GPU**              | `26.591 MHz` (32-bit RISC) | `4 KB` internal SRAM      | Software-defined 3D/transform math, Blitter orchestration                 |
| **Tom — Object Processor** | 64-bit fixed-function      | 64-bit internal registers | Scans linked display lists directly to video output per scanline          |
| **Tom — Blitter**          | 64-bit logic/pixel engine  | 64-bit internal registers | High-speed bit-block transfers, Gouraud shading, Z-buffering              |
| **Jerry — DSP**            | `26.591 MHz` (32-bit RISC) | `8 KB` internal SRAM      | Software-mixed 16-bit stereo audio (wavetable/AM), two DACs, UART/JagLink |
| **Motorola 68000**         | `13.295 MHz` (16-bit bus)  | Shared `2 MB` DRAM        | Boot/control manager; often misused for full game logic                   |

_Hardware specifications grounded in [Atari Jaguar Wikipedia](https://en.wikipedia.org/wiki/Atari_Jaguar) and [Jaguar Technical Reference Manual](https://www.hillsoftware.com/files/atari/jaguar/jag_v8.pdf)._

### 2.1 Why the Architecture Was Hard to Program

1. **Five-Master Shared DRAM Contention**: The GPU, DSP, Object Processor, Blitter (source, destination, Z-buffer), and 68000 all contend over one `2 MB` 64-bit DRAM bus ([Jaguar Bus Analysis](https://www.reddit.com/r/AtariJaguar/comments/rg0ito/can_a_lot_be_squeezed_out_of_the_atari_jaguar/)). Because the Object Processor re-reads linked display-list object descriptors every scanline, dense sprite scenes ("bullet hell" object lists) burn disproportionate bus bandwidth on metadata fetches before pixel reads even begin.
2. **Scratchpad-Bound RISC Execution & Silicon Errata**: The _Jaguar Technical Reference Manual_ explicitly catalogs `TOM` and `JERRY` hardware bugs ([Jaguar Technical Reference Manual](https://www.hillsoftware.com/files/atari/jaguar/jag_v8.pdf)). Reliable, full-speed execution on the GPU and DSP required fitting hot loops and overlays inside their `4 KB` and `8 KB` internal SRAM rather than executing directly out of main DRAM.
3. **16-Bit Fallback Trap**: Because the `68000` was familiar to Genesis/Amiga/Atari ST studios, many launch and third-party titles ran primary game loops on the `13.295 MHz` 68000—wasting bus cycles on 16-bit fetches while leaving Tom's 64-bit Blitter underutilized.

## 3. 2025–2026 Emulation, FPGA Preservation & Homebrew Tooling

### 3.1 BigPEmu (Rich Whitehouse, 2025–May 2026)

**BigPEmu** is the first Atari Jaguar emulator to reach **100% compatibility across the entire commercial cartridge and Jaguar CD library** on Windows (`x64`/`ARM64`) and Linux ([Rich Whitehouse Projects](https://richwhitehouse.com/index.php?content=inc_projects.php), [BigPEmu Overview](https://www.insertmorecoins.es/en/bigpemu-atari-jaguar-emulator/), [Time Extension May 2026](https://www.timeextension.com/news/2026/05/the-best-killer-instinct-emulator-ever-is-now-available-to-download)):

- **Deterministic Non-Dynarec Core**: Runs each Jaguar processor deterministically without dynamic recompilation, preserving cycle-sensitive Tom/Jerry interactions while still supporting optional core overclock/underclock and 60 fps scripting patches (e.g., `DOOM`, `Alien vs. Predator`).
- **2025–2026 Ecosystem Additions**: Added `BigPImage` optical containers (chosen as a more efficient alternative to CHD), **JagLink** network multiplayer, **Jaguar VR** stereoscopic rendering, Steam integration, multi-touch Windows ARM64 support, and a full scripting/debugger API (`opdump`, TAS, conditional breakpoints). Rich Whitehouse also leveraged the BigPEmu core for **BigInstinct** (released May 4, 2026, adding 16-frame rollback netplay for Killer Instinct).
- **Licensing Boundary**: BigPEmu is **closed-source freeware**—excellent as a developer oracle and player runtime, but non-embeddable for open-source Wasm/Android cores.

### 3.2 MiSTer FPGA Jaguar Core (Kitrinx & GreyRogue, 2025–2026)

The **MiSTer FPGA Atari Jaguar core** (developed by Kitrinx and GreyRogue) progressed rapidly through **July 2025** (major JagCD boot/loading speedups) and **March 7, 2026** ([MiSTer Jaguar Updates](https://www.montanalinux.org/taxonomy/term/80), [March 2026 Core Video](https://www.youtube.com/watch?v=YlQPjNxG7Aw)):

- **Dual-RAM Cycle Accuracy**: On dual-SDRAM MiSTer setups (including Retro Remake's MiSTer Pi), hardware comparisons show the core operating as an effectively cycle-accurate substitute for real Jaguar hardware, while single-RAM builds remain playable with game saves and CPU turbo mode.

### 3.3 Active Homebrew Toolchain (`JagStudio`, `rmac`, `rln`)

Modern Jaguar homebrew centers on **Reboot-Games' `JagStudio`** paired with the **`rmac`** assembler and **`rln`** linker, enabling C/BASIC/68k/RISC mixed builds without relying on 1990s Atari devkits ([Reboot-Games](http://www.reboot-games.com/)).

## 4. Architectural Lessons for ROC Arcade (`#28437`)

1. **Keep Display-List Metadata Flat & Cache-Friendly**: The Jaguar Object Processor's per-scanline pointer-chasing overhead proves why ROC Arcade's 2D/2.5D compositor should consume **contiguous, flat command buffers** sorted once per frame rather than linked lists re-traversed per scanline.
2. **Never Pair an Ergonomic Slow Core with an Unfriendly Fast Core**: Developers will always default to the easiest programmable CPU (the `68000` trap). In ROC Arcade, the primary Roc cartridge API must expose first-class, safe, ergonomic batch draw/audio primitives so games never fall back to slow per-pixel scalar loops.
3. **Separate Deterministic Core from Enhancement Scripting**: BigPEmu's architecture—a strict, non-dynarec deterministic hardware core paired with an external scripting layer for TAS, netplay, and 60 fps patches—mirrors ROC Arcade's ideal split between a pure deterministic Roc game core and host-side replay/rollback/debug tooling.
4. **Track Open-Source vs. Closed-Source Oracle Boundaries**: Use BigPEmu (`opdump` debugger) as a reference oracle when studying Jaguar display lists, while relying on open FPGA/software cores (MiSTer HDL) for inspectable hardware semantics.

## 5. Related Catalog Entries

- [Atari Lynx (1989) Handy Handheld Architecture: 65SC02, Mikey & Suzy Blitter](./atari-lynx-1989-handy-handheld-architecture-65sc02-mikey-suzy-sprite-scaling-blitter-variable-refresh-mister-fpga-felix-and-roc-arcade-lessons-2026.md)
- [Sharp X68000 (1987) Arcade Workstation Architecture: 68000, Cynthia, YM2151 & MiSTer FPGA](./sharp-x68000-1987-arcade-workstation-architecture-68000-cynthia-ym2151-msm6258-cps1-dev-host-nov-2026-mister-fpga-zuiki-x68000z-and-roc-arcade-lessons-2026.md)
- [Ymir `v0.3`–`v0.4.3` (2025–2026): Sega Saturn Emulator, Hardware VDP & Threaded SCSP](./ymir-v03-to-v043-2025-2026-sega-saturn-emulator-d3d12-hw-vdp-vulkan-threaded-scsp-96pct-compatibility-and-roc-arcade-2026.md)
- [xemu 0.8 & Sega Chihiro Arcade Fork: QEMU LLE, NV2A & JVS Media Board](./xemu-08-and-sega-chihiro-arcade-fork-qemu-lle-nv2a-jvs-media-board-and-roc-arcade-2026.md)
- [Zero-Internal-Lag Input Pipeline & Preemptive Frames for ROC Arcade](./zero-internal-lag-input-pipeline-and-preemptive-frames-for-roc-arcade.md)
- [Bandai WonderSwan Color / SwanCrystal (1999–2002) Handheld Architecture](./bandai-wonderswan-color-swancrystal-1999-2002-handheld-architecture-nec-v30mz-aswan-sphinx-dual-orientation-75hz-mister-fpga-ares-wonderful-toolchain-and-roc-arcade-lessons-2026.md)
