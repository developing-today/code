# PSn00bSDK, PlayStation 1 Homebrew Architecture, and PSX-Derived Arcade Boards (System 573, Namco System 10/11/12, ZN-1/2) for ROC Arcade (2026)

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 1 — Games & Engines (`research-library-lane1`)
**Related Issues:** `#20785`, `#28437`
**Scope:** Open-source PlayStation 1 (PSX) SDK design (`PSn00bSDK`), fixed-point GTE geometry pipelines, unified 1 MB VRAM ordering tables, runtime MIPS dynamic linking, CD-XA interleaved audio streaming, and PlayStation-derived arcade boards (`Konami System 573`, `Namco System 10/11/12`, `Capcom ZN-1/2`) modeled in `ArcadeDuck` — mapped to ROC Arcade's deterministic runtime, asset streaming, and cabinet contracts.

## 1. Executive Summary

Sony's original PlayStation (PSX) architecture occupies a uniquely instructive middle ground between 8-bit/16-bit register-banging consoles and modern shader-driven 3D hardware. Its 33.8688 MHz MIPS I R3000A CPU, integer-only Geometry Transformation Engine (GTE), 1 MB unified VRAM framebuffer/texture canvas, and 24-channel ADPCM Sound Processing Unit (SPU) powered not only the home console but an entire generation of 1995–2004 arcade boards—including **Konami System 573**, **Namco System 10/11/12**, **Capcom ZN-1/ZN-2**, **Taito G-Net/FX-1**, and **Tecmo TPS**.

[`PSn00bSDK`](https://github.com/Lameguy64/PSn00bSDK) (maintained by `Lameguy64` and `spicyjpeg`, latest tagged release `v0.24` with commits continuing into 2025) replaces Sony's proprietary 1990s Psy-Q toolchain with a modern CMake + MIPS GCC 13.1 workflow, tagless GPU primitive batching (`_T` structs), interrupt-driven DMA ordering tables (`DrawOTagIRQ`), a pure-C ISO9660 and CD-XA streaming stack, and an experimental runtime MIPS System V ABI dynamic linker (`dlfcn.h`). At the same time, its upstream README candidly flags a **legal gray area**: portions of `libpsxgte` assembly were lifted as-is from Sony libraries and remain queued for clean-room rewrites. For ROC Arcade (`#28437`), PSn00bSDK and PSX-derived arcade boards offer concrete blueprints for deterministic fixed-point 3D math, zero-allocation packetized rendering, seamless multi-stream music switching, and strict legal hygiene around SDK provenance.

## 2. PlayStation 1 Hardware Baseline & Architectural Constraints

All PSn00bSDK abstractions and PSX-derived arcade boards inherit the core constraints of Sony's 1994 consumer silicon ([PlayStation 1 Hardware Reference](<https://en.namu.wiki/w/PlayStation(1%EC%84%B8%EB%8C%80)>)):

| Subsystem              | Verified Hardware Specification                                                                                                                  | Architectural Implication for Homebrew & Arcade Engines                                                                                                        |
| :--------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CPU & Coprocessors** | Sony/LSI `CW33300` 32-bit MIPS I R3000A @ `33.8688 MHz` (~30 MIPS); integrated GTE (COP2) and MDEC                                               | No hardware FPU; all 3D transforms, lighting, and perspective projection execute in fixed-point integer math on the GTE.                                       |
| **Main RAM**           | `2 MB` EDO DRAM (`1 KB` scratchpad SRAM on-die)                                                                                                  | Tight heap ceiling requires streaming assets from optical/flash media or dynamically loading code overlays.                                                    |
| **GPU & VRAM**         | `53.2 MHz` 32-bit GPU with `1 MB` unified VRAM (`4/8/15/24-bit` color); theoretical peaks ~360k flat, ~180k textured, ~90k Gouraud+lit polys/sec | Framebuffers, CLUTs (palettes), and texture pages share one 2D 1024×512×16-bit coordinate canvas; no hardware Z-buffer or perspective-correct texture mapping. |
| **Audio (SPU)**        | `512 KB` SPU RAM; `24` hardware ADPCM channels at `44.1 kHz`                                                                                     | Sound effects stay resident in SPU RAM while long music tracks stream via CD-DA, CD-XA ADPCM, or ring-buffered `.VAG` chunks.                                  |
| **Optical Media**      | `2x` CD-ROM (`300 KB/s` sustained, `32 KB` buffer)                                                                                               | High seek latency dictates sequential interleaved layouts and asynchronous background reads.                                                                   |

Because the GPU lacks a hardware depth buffer (Z-buffer), games sort polygons on the CPU into a linked list called an **Ordering Table (OT)** indexed by integer depth, then fire a single DMA transfer to feed the GPU asynchronously while the CPU prepares the next frame's packet buffer. Without perspective-correct texturing or sub-pixel vertex precision, naive PSX geometry exhibits affine texture warping and vertex snapping—artifacts that modern emulators mitigate via PGXP (see [DuckStation PGXP & Runahead vs. QuackStation](./duckstation-pgxp-and-runahead-vs-quackstation-foss-packaging-for-roc-arcade-2026.md)).

## 3. PSn00bSDK Architecture & Release Evolution (`v0.19`–`v0.24`)

[`PSn00bSDK`](https://github.com/Lameguy64/PSn00bSDK) (~1.2k GitHub stars, 88 forks) is structured as a CMake-driven cross-compilation SDK pairing **MIPS GCC 13.1** (`--disable-hosted-libstdcxx`, enabling a freestanding C++ STL subset) with companion packaging utilities `mkpsxiso` (`2.03`), `dumpsxiso`, and `elf2x`. Its modular runtime library (`libpsn00b`) maps directly onto PSX hardware blocks ([PSn00bSDK Releases](https://github.com/Lameguy64/PSn00bSDK/releases)):

### 3.1 Core `libpsn00b` Modules

- **`psxgpu` (Display Lists & Tagless Batching):** Covers all PSX GPU primitives across NTSC and PAL timings (including PAL `PutDispEnv()` auto-centering in `v0.24`), a software-driven DMA drawing queue documented in `drawing_queue.md`, and interrupt-driven submission via `DrawOTagIRQ` (`v0.23`). Notably, `v0.23` introduced **tagless `_T` primitives** (`POLY_FT4_T`, `SPRT_T`, etc.) that omit per-primitive DMA headers so multiple quads or sprites can be packed into a single contiguous display-list packet—cutting DMA linked-list traversal overhead on dense 2D/3D scenes.
- **`psxgte` (Fixed-Point Integer Geometry):** Provides inline GTE macros using pure fixed-point integer arithmetic (zero software floating-point emulation), upgraded in `v0.22` to leverage GCC's `__builtin_clz()` for faster normalization and bit-counting.
- **`psxcd` (Async Optical I/O & Interleaved XA Audio):** Rewritten in pure C in `v0.22`, `psxcd` supplies asynchronous sector reads, a built-in ISO9660 parser with no artificial file-count limit, multi-session and region-bypass handling, and CD-DA/XA-ADPCM playback. Using `CdlSetfilter` ([LibPSn00b Reference](http://psx.arthus.net/sdk/PSn00SDK/Docs/LibPSn00b%20Reference.pdf)), developers can interleave up to 8+ ADPCM audio channels on disc and switch tracks on the fly with **zero audio interruption**, enabling adaptive arcade soundtracks without burning main RAM.
- **`psxspu` & Streaming (`spustream` / `cdstream`):** Manages the 24-channel ADPCM SPU. `v0.22` added `spustream` for interleaved `.VAG` audio playback, and `v0.24` added `cdstream` (a main-RAM ring-buffer streaming library feeding the SPU directly from CD reads) alongside `SPU_CH_ADSR_VOL` envelope inspection and a standalone `.SMD` 3D model parser library.
- **`psxpress` (Hardware MDEC Decompression):** Introduced in `v0.19` and extended to bitstream v3 in `v0.23`, exposing the on-die MDEC hardware MJPEG-like decoder with scratchpad-backed lookup tables for full-motion video and compressed high-color title screens.
- **`psxetc` (Runtime MIPS Dynamic Linker):** Ships an experimental **MIPS System V ABI dynamic linker** (`dlfcn.h`) with Global Offset Table (GOT) relocation fixes (`v0.22`) and build-time symbol map introspection. On a `2 MB` RAM target, runtime `.so`-style dynamic loading lets engines swap stage logic, boss AI, or attract-mode modules without rebooting the binary or hand-rolling brittle linker-script overlays.
- **`psxapi` & Host Dev I/O:** Exposes BIOS IRQ/DMA callbacks, `FastEnterCriticalSection`, `PCDRV` host filesystem I/O (`psxsn.h`, added in `v0.23`) for fast emulator/dev-kit iteration, and preliminary **Konami System 573** arcade hardware examples (`examples/io/system573`, added in `v0.19`).

### 3.2 Release Milestone Cadence (`v0.19` to `v0.24`)

| Release     | Date         | Headline Technical Additions ([PSn00bSDK Releases](https://github.com/Lameguy64/PSn00bSDK/releases))                                                                                                   |
| :---------- | :----------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.19`** | Mar 24, 2022 | `psxpress` MDEC library, `examples/io/system573` arcade I/O sample, `psn00bsdk_target_incbin()`, `LICENSE.md` MPL/GPL notices.                                                                         |
| **`v0.22`** | Dec 18, 2022 | Dynamic linker GOT relocation fixes, pure-C `psxcd` rewrite, `spustream` interleaved `.VAG`, GTE `__builtin_clz()`, `-Og`/`-O2` defaults.                                                              |
| **`v0.23`** | May 12, 2023 | GCC 13.1 (`--disable-hosted-libstdcxx`), tagless `_T` GPU primitives, `DrawOTagIRQ`, `PCDRV` (`psxsn.h`), MDEC v3, `elf2x` DuckStation region-autodetection fix, `mkpsxiso 2.03`, `drawing_queue.md`.  |
| **`v0.24`** | Jul 2, 2023  | PAL `PutDispEnv()` auto-centering, multi-line `FntSort()`, standalone `.SMD` model parser, `cdstream` main-RAM ring-buffer SPU streaming, `SPU_CH_ADSR_VOL` (main-branch commits continued into 2025). |

### 3.3 Licensing & Upstream Legal Caveat (Verified Fact)

`PSn00bSDK` distributes its runtime libraries under **MPL-2.0**, while bundling **GPLv2** (`mkpsxiso`) and **GPLv3** (MIPS GCC toolchain) build tools ([PSn00bSDK README](https://github.com/Lameguy64/PSn00bSDK); [LibPSn00b Reference](http://psx.arthus.net/sdk/PSn00SDK/Docs/LibPSn00b%20Reference.pdf)). Crucially, the upstream README's To-do section explicitly discloses that **parts of `libpsxgte` assembly were lifted as-is from Sony's original libraries**, placing `PSn00bSDK` in a **legal gray area** until those GTE routines are rewritten clean-room from scratch. Any commercial or open-source distribution that compiles against `libpsxgte` must treat this as an unresolved IP compliance blocker rather than a clean MIT/MPL dependency.

## 4. PlayStation-Derived Arcade Boards & `ArcadeDuck` (2026)

Throughout the late 1990s and early 2000s, arcade manufacturers adopted Sony's PSX silicon as a cost-effective 3D baseline, then layered custom sound chips, larger RAM/ROM pools, security dongles, and cabinet I/O buses on top. Unlike retail PlayStation emulators, **`ArcadeDuck`** (`v0.6.5` stable released Nov 7, 2026; `v0.7.0-dev` Nov 13, 2026; GPLv3) explicitly models these arcade-specific media interfaces, BIOS revisions, security cassettes, and cabinet peripherals ([GameTechWiki Arcade Emulators](https://emulation.gametechwiki.com/index.php/Arcade_emulators); [ArcadeDuck Supported Systems](https://stilljc.github.io/ArcadeDuck-Site/systems/)):

| Arcade Platform                    | Representative Titles                | Key Hardware Divergences from Retail PS1                                                                                                          |
| :--------------------------------- | :----------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Namco System 10**                | _Taiko no Tatsujin 6_                | ROM/NAND flash + CD-ROM media; arcade-specific BIOS and security encryption.                                                                      |
| **Namco System 11**                | _Tekken 2_                           | PSX core paired with Namco `C76` MCU and `C352` multi-channel PCM arcade sound chip.                                                              |
| **Namco System 12**                | _Tekken Tag Tournament_              | Higher-clocked/expanded PSX architecture + `C352` sound + **JVS** cabinet I/O + Cyber Lead LED display controller.                                |
| **Konami System 573**              | _DDRMAX2_ (1998–2004 Bemani line)    | PSX base + CD-ROM + onboard flash memory + security cassettes + dance-pad/rhythm cabinet I/O (targeted by `PSn00bSDK`'s `examples/io/system573`). |
| **Konami GQ / Twinkle**            | _Crypt Killer_, _beatmania IIDX_     | Specialized optical/HDD storage and custom rhythm/lightgun cabinet I/O boards.                                                                    |
| **Capcom ZN-1 / ZN-2**             | _Street Fighter EX_, _Rival Schools_ | PSX CPU/GPU core with expanded RAM, QSound audio, and JAMMA harness I/O.                                                                          |
| **Taito G-Net / FX-1 & Tecmo TPS** | _RayStorm_, _Dead or Alive_ (TPS)    | Modular PCMCIA flash cartridges (G-Net) or JAMMA/ROM daughterboards replacing consumer optical drives.                                            |

This hardware lineage mirrors how later console-derived arcade systems evolved—such as GameCube-based Triforce hardware (see [Dolphin 2603–2609 Triforce Arcade Mainline](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)) and modern standardized JVS/JAMMA cabinet ecosystems (see [exA-Arcadia and JVS/JAMMA Arcade Hardware Standards](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)).

## 5. Architectural Lessons for ROC Arcade (`#28437`)

Synthesizing `PSn00bSDK` and PSX-derived arcade platforms yields five concrete design lessons for ROC Arcade's runtime and catalog architecture:

1. **Deterministic Fixed-Point Geometry as a First-Class Tier:** Just as `psxgte` achieves deterministic cross-hardware 3D transforms with zero IEEE-754 floating-point drift, ROC Arcade titles targeting rollback netcode or deterministic replay verification benefit from an integer/fixed-point math profile alongside standard float shaders.
2. **Tagless Packet Batching & Explicit Frame Queues:** `PSn00bSDK`'s `_T` tagless primitives and `DrawOTagIRQ` queue model prove that separating CPU-side draw-packet construction from asynchronous GPU submission minimizes per-object overhead and keeps frame pacing predictable—aligning directly with ROC Arcade's [Input-to-Photon Latency Budget](./arcade-input-to-photon-latency-budget-for-roc-arcade.md).
3. **Zero-Gap Interleaved Audio Switching (`CdlSetfilter` Pattern):** Arcade games frequently shift musical intensity between attract mode, stage transitions, and final-lap/boss states. Modeling an interleaved multi-track stream bus (inspired by CD-XA channel filtering and `cdstream` ring buffers) delivers instant adaptive audio without inflating resident RAM budgets.
4. **Dynamic Module Loading Over Monolithic Binaries:** `psxetc`'s MIPS dynamic linker demonstrates the value of cleanly unloading stage-specific code and data in constrained environments—a pattern directly applicable to multi-game ROC Arcade cabinet frontends and plugin-based game cartridges, complementing lessons from 8-bit bank-switching platforms like the [Atari 2600](./atari-2600-6507-tia-racing-the-beam-128-byte-ram-stella-7-emulator-and-dasm-batari-basic-homebrew-lessons-for-roc-arcade-2026.md) and [Commodore 64](./commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026.md).
5. **Strict Clean-Room SDK Provenance Audits:** `PSn00bSDK`'s candid disclosure about lifted Sony assembly in `libpsxgte` is a textbook reminder that an MPL-2.0 `LICENSE.md` does not automatically guarantee clean-room IP hygiene. ROC Arcade's dependency policy must verify upstream provenance notes (not just SPDX headers) before vendoring retro SDKs or reference math routines.

## 6. Related Catalog Entries

- [DuckStation PGXP & Runahead vs. QuackStation FOSS Packaging (2026)](./duckstation-pgxp-and-runahead-vs-quackstation-foss-packaging-for-roc-arcade-2026.md)
- [Atari 2600 6507/TIA, Stella 7, and DASM/batari Basic Homebrew Lessons (2026)](./atari-2600-6507-tia-racing-the-beam-128-byte-ram-stella-7-emulator-and-dasm-batari-basic-homebrew-lessons-for-roc-arcade-2026.md)
- [Commodore 64 VIC-II/SID, VICE 3.9/3.10, and Oscar64/KickAssembler Homebrew Lessons (2026)](./commodore-64-vic-ii-sid-6581-8580-vice-39-310-and-oscar64-kickassembler-homebrew-lessons-for-roc-arcade-2026.md)
- [exA-Arcadia and JVS/JAMMA Arcade Hardware Standards (2025–2026)](./exa-arcadia-and-jvs-jamma-arcade-hardware-standards-2025-2026-1-frame-io-4-slot-cartridges-and-60hz-cabinet-contracts-2026.md)
- [Dolphin 2603–2609 Triforce Arcade Mainline, Android Vulkan, and Buildbot Security (2026)](./dolphin-2603-to-2609-2026-triforce-arcade-mainline-android-vulkan-and-buildbot-security-2026.md)
- [Arcade Input-to-Photon Latency Budget for ROC Arcade](./arcade-input-to-photon-latency-budget-for-roc-arcade.md)

## 7. Primary Sources

- [PSn00bSDK GitHub Repository (`Lameguy64/PSn00bSDK`)](https://github.com/Lameguy64/PSn00bSDK)
- [PSn00bSDK Releases (`v0.19`–`v0.24`)](https://github.com/Lameguy64/PSn00bSDK/releases)
- [LibPSn00b Reference Manual (PDF)](http://psx.arthus.net/sdk/PSn00SDK/Docs/LibPSn00b%20Reference.pdf)
- [PlayStation (1st Generation) Hardware Specifications — NamuWiki](<https://en.namu.wiki/w/PlayStation(1%EC%84%B8%EB%8C%80)>)
- [GameTechWiki — Arcade Emulators (`ArcadeDuck v0.6.5` / `v0.7.0-dev`)](https://emulation.gametechwiki.com/index.php/Arcade_emulators)
- [ArcadeDuck Supported Systems (`Namco System 10/11/12`, `Konami System 573`, `Capcom ZN-1/2`, `Taito G-Net/FX-1`, `Tecmo TPS`)](https://stilljc.github.io/ArcadeDuck-Site/systems/)
